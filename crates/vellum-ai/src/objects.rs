//! picking objects by pointing at them, with segment anything 2.1.
//!
//! the model comes in two halves. the encoder looks at the whole picture once, which takes
//! seconds on a processor, and leaves an [`Embedding`]. the decoder turns that and a few
//! clicks into a mask in well under a tenth of a second, so it can answer while the pointer
//! moves. fitting the mask to the full size picture is `vellum-image`'s job.

use std::path::Path;
use std::sync::Arc;

use ort::session::{Session, SessionOutputs};
use ort::value::Tensor;
use vellum_core::JobError;
use vellum_core::jobs::JobContext;

use crate::error::AiError;
use crate::fallback::{Attempt, Tiling};
use crate::provider::Device;
use crate::registry::{self, ModelSpec, Task};
use crate::service::AiService;
use crate::vision::{self, DrawAt};

/// the encoder's input is this many pixels square, and clicks are given in those pixels
const INPUT: u32 = 1024;
/// the half that answers clicks
pub(crate) const DECODER: &str = "prompt_encoder_mask_decoder.onnx";
/// the decoder is small, and the embedding is in main memory. sending 17 MB of it to a
/// graphics card for every move of the pointer would eat what the card saves.
pub(crate) const DECODER_DEVICE: Device = Device::Cpu;

/// the registry entry of the model that answers clicks
pub(crate) fn model() -> &'static ModelSpec {
    registry::MODELS
        .iter()
        .find(|m| m.task == Task::ClickSelect && m.default_for_task)
        .unwrap_or(&registry::MODELS[0])
}

/// a point on the picture that belongs to the object, or does not
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Click {
    /// how far across and down the picture, 0 to 1
    pub at: [f32; 2],
    /// true if the object is here, false if it must stay clear of this point
    pub keep: bool,
}

impl Click {
    pub fn keep(at: [f32; 2]) -> Self {
        Self { at, keep: true }
    }

    fn on_picture(&self) -> bool {
        self.at.iter().all(|v| (0.0..1.0).contains(v))
    }
}

/// clicks in the form the decoder takes them
#[derive(Debug, Clone, PartialEq)]
struct Prompt {
    /// x and y of each point, in the encoder's input pixels
    points: Vec<f32>,
    /// 1 on the object, 0 off it
    labels: Vec<i64>,
}

impl Prompt {
    /// none when no click on the picture says where the object is
    fn new(clicks: &[Click]) -> Option<Self> {
        let used = || clicks.iter().filter(|c| c.on_picture());
        used().any(|c| c.keep).then(|| Self {
            points: used()
                .flat_map(|c| c.at)
                .map(|v| v * INPUT as f32)
                .collect(),
            labels: used().map(|c| i64::from(c.keep)).collect(),
        })
    }
}

/// the object at some clicks. it covers the whole picture whatever the picture's shape, so
/// its pixels need not be square.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectMask {
    pub width: u32,
    pub height: u32,
    /// row by row, above 0 on the object. the further from 0, the surer the model is.
    pub logits: Vec<f32>,
    /// how good the model thinks this mask is, 0 to 1
    pub score: f32,
}

impl ObjectMask {
    fn cell(&self, at: [f32; 2]) -> usize {
        let on = |v: f32, n: u32| ((v * n as f32) as usize).min(n as usize - 1);
        on(at[1], self.height) * self.width as usize + on(at[0], self.width)
    }

    /// true if every click is on the side of the edge it asked for
    fn agrees(&self, clicks: &[Click]) -> bool {
        clicks
            .iter()
            .filter(|c| c.on_picture())
            .all(|c| (self.logits[self.cell(c.at)] > 0.0) == c.keep)
    }
}

/// something that can look at a picture and then pick objects in it. the app uses
/// [`AiService`]; tests use one that answers without a model.
pub trait ObjectPicker: Send + Sync {
    /// the slow part, once per picture
    fn look(&self, draw: DrawAt, ctx: &JobContext) -> Result<Arc<dyn LookedAt>, JobError>;

    /// true if looking happens on a graphics card, so the job waits in the right queue
    fn on_gpu(&self) -> bool {
        false
    }
}

/// a picture that was looked at, ready to answer clicks quickly
pub trait LookedAt: Send + Sync {
    /// the object at the clicks, or none if there is nothing there
    fn pick(&self, clicks: &[Click]) -> Result<Option<ObjectMask>, AiError>;
}

/// what the encoder made of a picture, about 17 MB
pub struct Embedding {
    parts: [Tensor<f32>; 3],
}

impl Embedding {
    /// runs the encoder over a whole picture
    pub fn make(
        encoder: &mut Session,
        device: Device,
        draw: DrawAt,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<Self, AiError> {
        let input = vision::input(encoder, draw, INPUT)?;
        vision::run(encoder, ort::inputs![input], device, cancelled, |outputs| {
            let part = |i: usize| {
                let (shape, data) = floats(outputs, &format!("image_embeddings.{i}"))?;
                Tensor::from_array((shape, data.to_vec()))
                    .map_err(|e| AiError::Inference(e.to_string()))
            };
            Ok(Self {
                parts: [part(0)?, part(1)?, part(2)?],
            })
        })
    }

    /// asks the decoder for the object at some clicks
    pub fn pick(
        &self,
        decoder: &mut Session,
        clicks: &[Click],
    ) -> Result<Option<ObjectMask>, AiError> {
        let Some(prompt) = Prompt::new(clicks) else {
            return Ok(None);
        };
        let fail = |e: ort::Error| AiError::from_ort(DECODER_DEVICE, &e.to_string());
        let n = prompt.labels.len();
        let points = Tensor::from_array(([1usize, 1, n, 2], prompt.points)).map_err(fail)?;
        let labels = Tensor::from_array(([1usize, 1, n], prompt.labels)).map_err(fail)?;
        // the model can also take boxes; none are given
        let boxes = Tensor::from_array(([1usize, 0, 4], Vec::<f32>::new())).map_err(fail)?;
        let [a, b, c] = &self.parts;
        let outputs = decoder
            .run(ort::inputs![
                "input_points" => points,
                "input_labels" => labels,
                "input_boxes" => boxes,
                "image_embeddings.0" => a,
                "image_embeddings.1" => b,
                "image_embeddings.2" => c,
            ])
            .map_err(fail)?;
        let (_, there) = floats(&outputs, "object_score_logits")?;
        if there.first().is_none_or(|v| *v <= 0.0) {
            return Ok(None);
        }
        let mask = best(answers(&outputs)?, clicks);
        Ok(mask.map(|m| tidy(m, clicks)))
    }
}

type Floats<'a> = (Vec<usize>, &'a [f32]);

fn floats<'a>(outputs: &'a SessionOutputs, name: &str) -> Result<Floats<'a>, AiError> {
    let value = outputs
        .get(name)
        .ok_or_else(|| AiError::Inference(format!("the model gave no {name}")))?;
    let (shape, data) = value
        .try_extract_tensor::<f32>()
        .map_err(|e| AiError::Inference(e.to_string()))?;
    let dims = shape
        .iter()
        .filter_map(|&v| usize::try_from(v).ok())
        .collect();
    Ok((dims, data))
}

/// one click can mean a part, a thing or a group of things, so the model answers with a
/// mask for each and says how good it thinks they are
fn answers(outputs: &SessionOutputs) -> Result<Vec<ObjectMask>, AiError> {
    let bad = || AiError::Inference("the model answered with something that is not a mask".into());
    let (_, scores) = floats(outputs, "iou_scores")?;
    let (shape, data) = floats(outputs, "pred_masks")?;
    let [.., height, width] = shape[..] else {
        return Err(bad());
    };
    let len = width * height;
    if len == 0 || data.len() < len * scores.len() {
        return Err(bad());
    }
    let side = |v: usize| u32::try_from(v).map_err(|_| bad());
    let (width, height) = (side(width)?, side(height)?);
    Ok(scores
        .iter()
        .zip(data.chunks_exact(len))
        .map(|(score, logits)| ObjectMask {
            width,
            height,
            logits: logits.to_vec(),
            score: *score,
        })
        .collect())
}

/// the best mask among those that respect every click, or none if none of them do
fn best(masks: Vec<ObjectMask>, clicks: &[Click]) -> Option<ObjectMask> {
    masks
        .into_iter()
        .filter(|m| m.agrees(clicks))
        .max_by(|a, b| a.score.total_cmp(&b.score))
}

/// islands and holes smaller than this share of the object are noise
const SPECK: f32 = 0.02;

/// takes specks off the mask and fills pinholes in it. pieces a click asked for stay,
/// however small.
fn tidy(mut mask: ObjectMask, clicks: &[Click]) -> ObjectMask {
    let area = mask.logits.iter().filter(|v| **v > 0.0).count();
    let speck = (area as f32 * SPECK) as usize;
    let asked: Vec<usize> = clicks
        .iter()
        .filter(|c| c.on_picture())
        .map(|c| mask.cell(c.at))
        .collect();
    // specks first: the pinholes of a speck go with it, and must not be filled after
    flip_small(&mut mask, true, speck, &asked);
    flip_small(&mut mask, false, speck, &asked);
    mask
}

/// moves every piece of up to `most` cells, inside the object or outside it, to the other
/// side of the edge
fn flip_small(mask: &mut ObjectMask, inside: bool, most: usize, asked: &[usize]) {
    let (w, h) = (mask.width as usize, mask.height as usize);
    let mut seen: Vec<bool> = mask.logits.iter().map(|v| (*v > 0.0) != inside).collect();
    let mut piece = Vec::new();
    for start in 0..seen.len() {
        if seen[start] {
            continue;
        }
        piece.clear();
        piece.push(start);
        seen[start] = true;
        let mut next = 0;
        while let Some(&at) = piece.get(next) {
            next += 1;
            let (x, y) = (at % w, at / w);
            let around = [
                (x > 0).then(|| at - 1),
                (x + 1 < w).then(|| at + 1),
                (y > 0).then(|| at - w),
                (y + 1 < h).then(|| at + w),
            ];
            for n in around.into_iter().flatten() {
                if !seen[n] {
                    seen[n] = true;
                    piece.push(n);
                }
            }
        }
        if piece.len() <= most && !piece.iter().any(|at| asked.contains(at)) {
            for &at in &piece {
                // the same distance on the other side, and never right on the edge
                let v = mask.logits[at].abs().max(1.0);
                mask.logits[at] = if inside { -v } else { v };
            }
        }
    }
}

struct Seen {
    ai: AiService,
    embedding: Embedding,
}

impl LookedAt for Seen {
    fn pick(&self, clicks: &[Click]) -> Result<Option<ObjectMask>, AiError> {
        self.ai
            .with_decoder(|decoder| self.embedding.pick(decoder, clicks))
    }
}

impl ObjectPicker for AiService {
    fn look(&self, draw: DrawAt, ctx: &JobContext) -> Result<Arc<dyn LookedAt>, JobError> {
        // nobody should wait for a big download and only then hear it cannot run
        if !self.runtime().is_loaded() {
            return Err(AiError::RuntimeMissing.into());
        }
        let encoder = self.wait_for_model(model().id, ctx)?;
        ctx.checkpoint()?;
        ctx.set_indeterminate();
        ctx.set_message("Looking at the picture");
        let (embedding, fallback) = self.run_with_fallback(
            "Click to select",
            INPUT,
            INPUT,
            Tiling::Never,
            |attempt: &Attempt| self.encode(&encoder, attempt.device(), draw, ctx),
        )?;
        if let Some(message) = fallback.message {
            ctx.set_message(message);
        }
        let seen = Seen {
            ai: self.clone(),
            embedding,
        };
        // opening the decoder and its first run are the slowest, so get them over with
        // here rather than on the first move of the pointer
        seen.pick(&[Click::keep([0.5, 0.5])])?;
        Ok(Arc::new(seen))
    }

    fn on_gpu(&self) -> bool {
        self.runtime().choose(self.provider()).device.is_gpu()
    }
}

impl AiService {
    /// the encoder is only open while it is needed, since it is the big half
    fn encode(
        &self,
        encoder: &Path,
        device: Device,
        draw: DrawAt,
        ctx: &JobContext,
    ) -> Result<Embedding, AiError> {
        let mut session = self.runtime().session(encoder, device)?;
        if ctx.is_cancelled() {
            return Err(AiError::Cancelled);
        }
        Embedding::make(&mut session, device, draw, &|| ctx.is_cancelled())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn away(at: [f32; 2]) -> Click {
        Click { at, keep: false }
    }

    /// a mask of `#` and `.`
    fn mask(rows: &[&str], score: f32) -> ObjectMask {
        ObjectMask {
            width: rows[0].len() as u32,
            height: rows.len() as u32,
            logits: rows
                .iter()
                .flat_map(|r| r.bytes())
                .map(|b| if b == b'#' { 5.0 } else { -5.0 })
                .collect(),
            score,
        }
    }

    fn drawn(m: &ObjectMask) -> Vec<String> {
        m.logits
            .chunks(m.width as usize)
            .map(|r| r.iter().map(|v| if *v > 0.0 { '#' } else { '.' }).collect())
            .collect()
    }

    #[test]
    fn the_decoder_is_one_of_the_models_files() {
        assert_eq!(model().id, "sam2.1-tiny");
        assert!(model().files.iter().any(|f| f.name == DECODER));
    }

    #[test]
    fn clicks_become_points_in_the_models_pixels() {
        let prompt = Prompt::new(&[Click::keep([0.5, 0.25]), away([0.0, 0.75])]).unwrap();
        assert_eq!(prompt.points, [512.0, 256.0, 0.0, 768.0]);
        assert_eq!(prompt.labels, [1, 0]);
    }

    #[test]
    fn clicks_off_the_picture_are_left_out() {
        let prompt = Prompt::new(&[
            Click::keep([-0.1, 0.5]),
            Click::keep([0.5, 0.5]),
            away([0.5, 1.0]),
            away([f32::NAN, 0.5]),
        ])
        .unwrap();
        assert_eq!(prompt.points, [512.0, 512.0]);
        assert_eq!(prompt.labels, [1]);
    }

    #[test]
    fn nothing_is_asked_without_a_click_on_an_object() {
        assert_eq!(Prompt::new(&[]), None);
        assert_eq!(Prompt::new(&[away([0.5, 0.5])]), None);
        assert_eq!(Prompt::new(&[Click::keep([2.0, 0.5])]), None);
    }

    #[test]
    fn the_best_mask_is_the_surest_that_respects_the_clicks() {
        let part = || mask(&["#...", "...."], 0.6);
        let whole = || mask(&["##..", "##.."], 0.8);
        let other = || mask(&["...#", "...#"], 0.95);
        let here = [Click::keep([0.1, 0.1])];
        let all = || vec![part(), whole(), other()];
        assert_eq!(best(all(), &here).unwrap().score, 0.8);
        // a click that must stay clear rules the bigger one out
        let clear = [here[0], away([0.3, 0.9])];
        assert_eq!(best(all(), &clear).unwrap().score, 0.6);
        assert_eq!(best(vec![other()], &here), None);
    }

    #[test]
    fn specks_go_and_pinholes_fill() {
        let mut rows = vec![".".repeat(20); 20];
        for r in &mut rows[2..18] {
            *r = format!("..{}..", "#".repeat(16));
        }
        rows[8].replace_range(8..9, ".");
        rows[0].replace_range(0..1, "#");
        let noisy = mask(&rows.iter().map(String::as_str).collect::<Vec<_>>(), 1.0);
        let clean = drawn(&tidy(noisy.clone(), &[Click::keep([0.5, 0.5])]));
        assert_eq!(&clean[8][8..9], "#");
        assert_eq!(&clean[0][0..1], ".");
        assert_eq!(clean[3], rows[3]);
        // a speck with a pinhole of its own goes whole
        let mut ring = noisy.clone();
        for (x, y) in [(0, 19), (1, 18), (0, 17)] {
            ring.logits[y * 20 + x] = 5.0;
        }
        assert_eq!(drawn(&tidy(ring, &[Click::keep([0.5, 0.5])])), clean);
        // the same speck stays when it is what was clicked
        let kept = drawn(&tidy(noisy, &[Click::keep([0.01, 0.01])]));
        assert_eq!(&kept[0][0..1], "#");
    }
}
