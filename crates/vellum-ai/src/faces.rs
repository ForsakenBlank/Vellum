//! finding faces and the points on them: yunet says where each face is, then 2dfan4 looks
//! at one face at a time and places 68 points around its jaw, brows, nose, eyes and mouth.
//! both want the picture handed over their own way, so they ask for the part they need.

use std::path::Path;

use ort::session::{Session, SessionOutputs};
use ort::value::Tensor;
use vellum_core::JobError;
use vellum_core::jobs::JobContext;

use crate::error::AiError;
use crate::fallback::{Attempt, Tiling};
use crate::provider::Device;
use crate::registry::{self, Task};
use crate::service::AiService;
use crate::tensor::to_planar;
use crate::vision;

/// yunet's input, in pixels square
const FINDER_INPUT: u32 = 640;
/// the steps of yunet's three grids
const STRIDES: [u32; 3] = [8, 16, 32];
/// how sure yunet has to be that something is a face
const SURE: f32 = 0.7;
/// two boxes that share more of their area than this are the same face
const SAME_FACE: f32 = 0.3;
/// 2dfan4's input, in pixels square
const POINTS_INPUT: u32 = 256;
/// how long the face's longer side is in that input, which is how it was trained
const FACE_SIZE: f32 = 195.0;
/// 2dfan4 gives positions on a grid this wide
const POINTS_GRID: f32 = 64.0;
/// jaw 17, brows 10, nose 9, eyes 12, mouth 20
pub const LANDMARKS: usize = 68;

/// draws part of the picture, `[x, y, w, h]` in its pixels, at a given width and height:
/// straight srgb, interleaved, 0 to 1. parts off the picture may be any flat colour.
pub type CropAt<'a> = &'a (dyn Fn([f32; 4], u32, u32) -> Vec<f32> + Sync);

/// a face in a picture, in its pixels
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    /// x, y, width, height
    pub rect: [f32; 4],
    pub score: f32,
    /// the 68 points, in the usual order
    pub points: Vec<[f32; 2]>,
}

/// something that can find faces. the app uses [`AiService`]; tests use one that answers
/// without a model.
pub trait FaceFinder: Send + Sync {
    /// the faces in a `size` picture, left to right: the `most` surest ones, since each
    /// takes a while to look at
    fn find_faces(
        &self,
        size: (u32, u32),
        crop: CropAt,
        most: usize,
        ctx: &JobContext,
    ) -> Result<Vec<Face>, JobError>;

    /// true if the work happens on a graphics card, so the job waits in the right queue
    fn on_gpu(&self) -> bool {
        false
    }
}

/// a box yunet found, in its input pixels
#[derive(Debug, Clone, Copy, PartialEq)]
struct Found {
    rect: [f32; 4],
    score: f32,
}

/// one of yunet's grids: a class and an object score and a box for every cell
struct Level<'a> {
    stride: u32,
    class: &'a [f32],
    object: &'a [f32],
    boxes: &'a [f32],
}

fn decode(levels: &[Level]) -> Vec<Found> {
    let mut found = Vec::new();
    for level in levels {
        let cols = (FINDER_INPUT / level.stride) as usize;
        let s = level.stride as f32;
        let cells = level
            .class
            .iter()
            .zip(level.object)
            .zip(level.boxes.as_chunks::<4>().0);
        for (i, ((class, object), b)) in cells.enumerate() {
            let score = (class.clamp(0.0, 1.0) * object.clamp(0.0, 1.0)).sqrt();
            if score < SURE {
                continue;
            }
            let (cx, cy) = (
                ((i % cols) as f32 + b[0]) * s,
                ((i / cols) as f32 + b[1]) * s,
            );
            let (w, h) = (b[2].exp() * s, b[3].exp() * s);
            if w.is_finite() && h.is_finite() {
                found.push(Found {
                    rect: [cx - w / 2.0, cy - h / 2.0, w, h],
                    score,
                });
            }
        }
    }
    found
}

/// the share of both boxes' area that they have in common
fn overlap(a: [f32; 4], b: [f32; 4]) -> f32 {
    let w = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let h = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    let both = w.max(0.0) * h.max(0.0);
    let all = a[2] * a[3] + b[2] * b[3] - both;
    if all > 0.0 { both / all } else { 0.0 }
}

/// the surest box of each face, for the `most` surest faces, left to right
fn thin_out(mut found: Vec<Found>, most: usize) -> Vec<Found> {
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Found> = Vec::new();
    for f in found {
        if kept.len() < most && kept.iter().all(|k| overlap(k.rect, f.rect) < SAME_FACE) {
            kept.push(f);
        }
    }
    kept.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
    kept
}

/// the square around a face that 2dfan4 is given
fn face_square([x, y, w, h]: [f32; 4]) -> [f32; 4] {
    let side = w.max(h).max(1.0) * POINTS_INPUT as f32 / FACE_SIZE;
    [x + (w - side) / 2.0, y + (h - side) / 2.0, side, side]
}

/// 2dfan4's points, x y and a score each on its grid, back in picture pixels
fn place_points(raw: &[f32], square: [f32; 4]) -> Option<Vec<[f32; 2]>> {
    let points: Vec<[f32; 2]> = raw
        .as_chunks::<3>()
        .0
        .iter()
        .take(LANDMARKS)
        .map(|p| {
            [
                square[0] + p[0] / POINTS_GRID * square[2],
                square[1] + p[1] / POINTS_GRID * square[3],
            ]
        })
        .collect();
    (points.len() == LANDMARKS && points.iter().flatten().all(|v| v.is_finite())).then_some(points)
}

fn tensor(data: Vec<f32>, size: u32) -> Result<Tensor<f32>, AiError> {
    let side = size as usize;
    Tensor::from_array(([1usize, 3, side, side], data))
        .map_err(|e| AiError::Inference(e.to_string()))
}

fn read<'o>(outputs: &'o SessionOutputs, name: &str) -> Result<&'o [f32], AiError> {
    outputs
        .get(name)
        .and_then(|v| v.try_extract_tensor::<f32>().ok())
        .map(|(_, data)| data)
        .ok_or_else(|| AiError::Inference(format!("the face model did not answer with {name}")))
}

/// runs yunet over the whole picture and gives the faces' boxes in picture pixels
fn find_boxes(
    session: &mut Session,
    device: Device,
    size: (u32, u32),
    crop: CropAt,
    most: usize,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<Found>, AiError> {
    // the picture goes in the top left of a square, so faces keep their shape
    let side = size.0.max(size.1).max(1) as f32;
    let mut pixels = crop([0.0, 0.0, side, side], FINDER_INPUT, FINDER_INPUT);
    // it was trained on blue, green, red from 0 to 255
    for p in pixels.as_chunks_mut::<3>().0 {
        p.swap(0, 2);
        for v in p {
            *v *= 255.0;
        }
    }
    let n = FINDER_INPUT as usize;
    let input = tensor(to_planar(&pixels, n, n, 3), FINDER_INPUT)?;
    let found = vision::run(session, ort::inputs![input], device, cancelled, |out| {
        let mut levels = Vec::with_capacity(STRIDES.len());
        for stride in STRIDES {
            levels.push(Level {
                stride,
                class: read(out, &format!("cls_{stride}"))?,
                object: read(out, &format!("obj_{stride}"))?,
                boxes: read(out, &format!("bbox_{stride}"))?,
            });
        }
        Ok(thin_out(decode(&levels), most))
    })?;
    let k = side / FINDER_INPUT as f32;
    Ok(found
        .into_iter()
        .map(|f| Found {
            rect: f.rect.map(|v| v * k),
            ..f
        })
        .collect())
}

/// runs 2dfan4 on one face
fn find_points(
    session: &mut Session,
    device: Device,
    face: Found,
    crop: CropAt,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Face, AiError> {
    let square = face_square(face.rect);
    let pixels = crop(square, POINTS_INPUT, POINTS_INPUT);
    let n = POINTS_INPUT as usize;
    let input = tensor(to_planar(&pixels, n, n, 3), POINTS_INPUT)?;
    let points = vision::run(session, ort::inputs![input], device, cancelled, |out| {
        place_points(read(out, "landmarks")?, square)
            .ok_or_else(|| AiError::Inference("the face model answered with too few points".into()))
    })?;
    Ok(Face {
        rect: face.rect,
        score: face.score,
        points,
    })
}

fn model_for(task: Task) -> Result<&'static str, AiError> {
    registry::default_for(task)
        .map(|m| m.id)
        .ok_or_else(|| AiError::UnknownModel(format!("{task:?}")))
}

impl FaceFinder for AiService {
    fn find_faces(
        &self,
        size: (u32, u32),
        crop: CropAt,
        most: usize,
        ctx: &JobContext,
    ) -> Result<Vec<Face>, JobError> {
        if !self.runtime().is_loaded() {
            return Err(AiError::RuntimeMissing.into());
        }
        let finder = self.wait_for_model(model_for(Task::FindFaces)?, ctx)?;
        let pointer = self.wait_for_model(model_for(Task::FaceLandmarks)?, ctx)?;
        ctx.checkpoint()?;
        ctx.set_indeterminate();
        ctx.set_message("Looking for faces");
        let cancelled = || ctx.is_cancelled();
        // yunet is tiny, so sending it to a graphics card would cost more than it saves
        let mut session = self.runtime().session(&finder, Device::Cpu)?;
        let boxes = find_boxes(&mut session, Device::Cpu, size, crop, most, &cancelled)?;
        drop(session);
        if boxes.is_empty() {
            return Ok(Vec::new());
        }
        ctx.set_message("Finding the eyes, nose and mouth");
        let (faces, fallback) = self.run_with_fallback(
            "Find faces",
            POINTS_INPUT,
            POINTS_INPUT,
            Tiling::Never,
            |attempt: &Attempt| {
                let mut session = self.runtime().session(&pointer, attempt.device())?;
                boxes
                    .iter()
                    .map(|&face| {
                        find_points(&mut session, attempt.device(), face, crop, &cancelled)
                    })
                    .collect::<Result<Vec<_>, _>>()
            },
        )?;
        if let Some(message) = fallback.message {
            ctx.set_message(message);
        }
        Ok(faces)
    }

    fn on_gpu(&self) -> bool {
        self.runtime().choose(self.provider()).device.is_gpu()
    }
}

/// runs the two model files directly, for trying them out without the model manager
pub fn find_with(
    runtime: &crate::Runtime,
    finder: &Path,
    pointer: &Path,
    device: Device,
    size: (u32, u32),
    crop: CropAt,
) -> Result<Vec<Face>, AiError> {
    let never = || false;
    let mut session = runtime.session(finder, device)?;
    let boxes = find_boxes(&mut session, device, size, crop, usize::MAX, &never)?;
    let mut session = runtime.session(pointer, device)?;
    boxes
        .into_iter()
        .map(|face| find_points(&mut session, device, face, crop, &never))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yunet_boxes_are_read_off_their_grid() {
        let cols = (FINDER_INPUT / 32) as usize;
        let mut class = vec![0.0; cols * cols];
        let mut boxes = vec![0.0; cols * cols * 4];
        let cell = 3 * cols + 5;
        class[cell] = 0.81;
        // half a cell right and down of the corner, four cells wide and two high
        boxes[cell * 4..cell * 4 + 4].copy_from_slice(&[0.5, 0.5, 4f32.ln(), 2f32.ln()]);
        let object = vec![1.0; cols * cols];
        let found = decode(&[Level {
            stride: 32,
            class: &class,
            object: &object,
            boxes: &boxes,
        }]);
        assert_eq!(found.len(), 1);
        assert!((found[0].score - 0.9).abs() < 1e-5);
        for (got, want) in found[0].rect.iter().zip([112.0, 80.0, 128.0, 64.0]) {
            assert!((got - want).abs() < 1e-3, "{:?}", found[0].rect);
        }
    }

    #[test]
    fn each_face_is_kept_once_left_to_right() {
        let found = |x: f32, score| Found {
            rect: [x, 0.0, 100.0, 100.0],
            score,
        };
        let all = vec![
            found(300.0, 0.8),
            found(10.0, 0.95),
            found(0.0, 0.9),
            found(305.0, 0.75),
            found(600.0, 0.7),
        ];
        assert_eq!(thin_out(all.clone(), 10).len(), 3);
        // when there are too many the surest ones stay
        let kept = thin_out(all, 2);
        let at: Vec<f32> = kept.iter().map(|f| f.rect[0]).collect();
        assert_eq!(at, [10.0, 300.0]);
        assert_eq!(overlap([0.0, 0.0, 2.0, 2.0], [4.0, 4.0, 2.0, 2.0]), 0.0);
        assert!((overlap([0.0, 0.0, 2.0, 2.0], [1.0, 0.0, 2.0, 2.0]) - 1.0 / 3.0).abs() < 1e-6);
    }

    #[test]
    fn points_come_back_to_picture_pixels() {
        let square = face_square([100.0, 50.0, 195.0, 130.0]);
        assert_eq!(square, [69.5, -13.0, 256.0, 256.0]);
        let mut raw = vec![32.0; LANDMARKS * 3];
        raw[0] = 0.0;
        raw[1] = 64.0;
        let points = place_points(&raw, square).unwrap();
        assert_eq!(points[0], [69.5, 243.0]);
        assert_eq!(points[1], [197.5, 115.0], "the middle of the face");
        assert!(place_points(&raw[..30], square).is_none());
    }
}
