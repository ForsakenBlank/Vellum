//! the models that repair photos: lama fills in a hole, real-esrgan makes a picture bigger
//! (and, shrunk back, cleaner), and gfpgan redraws a face. they only see small windows or
//! tiles; choosing those and putting the answers into the picture is `vellum-image`'s job.

use std::path::{Path, PathBuf};

use ort::session::Session;
use ort::value::Tensor;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vellum_core::JobError;
use vellum_core::jobs::JobContext;

use crate::colour::{Chroma, Colouriser};
use crate::error::AiError;
use crate::fallback::{Attempt, Tiling};
use crate::provider::Device;
use crate::registry::{self, Task};
use crate::service::AiService;
use crate::tensor::{to_interleaved, to_planar};
use crate::tiles::{self, Rows, Tile, TilePlan};
use crate::vision::{self, DrawAt};

/// the side of the square lama and gfpgan work on, in pixels
pub const WINDOW: u32 = 512;

/// real-esrgan's answer is always this many times bigger
const GROWS: u32 = 4;
/// tiles this size keep the big model under two gigabytes and are the quickest per pixel
/// on a processor
const TILE: u32 = 256;
const SMALLEST_TILE: u32 = 64;
/// how far tiles reach into each other. what the models draw settles within about this
/// many pixels of a tile's edge, and the fade gives the edge itself next to no weight.
const OVERLAP: u32 = 24;

/// which upscaling model to use
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum UpscaleModel {
    /// the most detail; made for graphics cards, very slow on a processor
    Best,
    /// over ten times quicker, with softer textures
    #[default]
    Fast,
}

impl UpscaleModel {
    /// the registry id of the model
    pub fn model(self) -> &'static str {
        registry::MODELS
            .iter()
            .find(|m| m.task == Task::Upscale && m.default_for_task == (self == Self::Best))
            .map_or("real-esrgan-x4plus", |m| m.id)
    }
}

/// a picture to make bigger, and where the answer goes
pub struct Enlarge<'a> {
    pub width: u32,
    pub height: u32,
    /// how many times bigger the answer is: 1, 2 or 4. at 1 only the cleaning up is left.
    pub by: u32,
    /// the pixels of one tile, straight srgb, interleaved, 0 to 1. none when there is
    /// nothing in it to see, which leaves it black.
    pub cut: &'a (dyn Fn(&Tile) -> Option<Vec<f32>> + Sync),
    /// gets the finished rows, `width * by` pixels wide, from the top down. they start over
    /// from the top if the model ran out of memory and tries again in smaller tiles.
    pub rows: Rows<'a>,
}

/// fills holes in a picture, one window at a time
pub trait HoleFiller {
    /// a [`WINDOW`] square picture, straight srgb, interleaved, 0 to 1, and a mask that is 1
    /// where there is something to fill. gives the picture back with the hole filled.
    fn fill(&mut self, picture: &[f32], hole: &[f32]) -> Result<Vec<f32>, JobError>;
}

/// redraws faces, one at a time
pub trait FaceRestorer {
    /// a [`WINDOW`] square picture of one upright face, lined up with [`FACE_POINTS`],
    /// straight srgb, interleaved, 0 to 1
    fn restore(&mut self, face: &[f32]) -> Result<Vec<f32>, JobError>;
}

/// where the middle of the left and right eye, the tip of the nose and the corners of the
/// mouth are in the faces gfpgan was trained on, as seen in the picture
pub const FACE_POINTS: [[f32; 2]; 5] = [
    [192.981_38, 239.947_08],
    [318.902_77, 240.193_6],
    [256.634_16, 314.019_35],
    [201.261_17, 371.410_43],
    [313.089_05, 371.151_18],
];

/// something that can repair photos. the app uses [`AiService`]; tests use one that answers
/// without a model.
pub trait PhotoRepair: Send + Sync {
    /// gets the hole filling model ready
    fn hole_filler<'a>(&'a self, ctx: &'a JobContext)
    -> Result<Box<dyn HoleFiller + 'a>, JobError>;

    /// gets the face model ready
    fn face_restorer<'a>(
        &'a self,
        ctx: &'a JobContext,
    ) -> Result<Box<dyn FaceRestorer + 'a>, JobError>;

    /// makes a picture bigger, tile by tile. the job's progress goes from `progress[0]` to
    /// `progress[1]`.
    fn enlarge(
        &self,
        model: UpscaleModel,
        picture: Enlarge,
        progress: [f32; 2],
        ctx: &JobContext,
    ) -> Result<(), JobError>;

    /// the colours of a black and white picture, which `draw` hands to the model
    fn colourise(
        &self,
        which: Colouriser,
        draw: DrawAt,
        ctx: &JobContext,
    ) -> Result<Chroma, JobError>;

    /// true if the work happens on a graphics card, so the job waits in the right queue
    fn on_gpu(&self) -> bool {
        false
    }
}

/// a model kept open for several runs in one job. a graphics card that runs out of memory
/// or cannot run it is left for the processor once, not at every run.
struct Kept<'a> {
    ai: &'a AiService,
    ctx: &'a JobContext,
    /// what the notification about a fallback is called
    tool: &'static str,
    model: PathBuf,
    open: Option<(Device, Session)>,
}

impl<'a> Kept<'a> {
    fn new(
        ai: &'a AiService,
        ctx: &'a JobContext,
        tool: &'static str,
        task: Task,
    ) -> Result<Self, JobError> {
        // nobody should wait for a big download and only then hear it cannot run
        if !ai.runtime().is_loaded() {
            return Err(AiError::RuntimeMissing.into());
        }
        let spec = registry::default_for(task)
            .ok_or_else(|| AiError::UnknownModel(format!("{task:?}")))?;
        let model = ai.wait_for_model(spec.id, ctx)?;
        ctx.checkpoint()?;
        Ok(Self {
            ai,
            ctx,
            tool,
            model,
            open: None,
        })
    }

    fn run<T>(
        &mut self,
        mut work: impl FnMut(&mut Session, Device) -> Result<T, AiError>,
    ) -> Result<T, JobError> {
        self.ctx.checkpoint()?;
        if let Some((device, session)) = &mut self.open {
            match work(session, *device) {
                Err(AiError::OutOfMemory(_) | AiError::Inference(_)) if device.is_gpu() => {
                    self.open = None;
                }
                other => return other.map_err(JobError::from),
            }
        }
        let open = &mut self.open;
        let (value, fallback) = self.ai.run_with_fallback(
            self.tool,
            WINDOW,
            WINDOW,
            Tiling::Never,
            |attempt: &Attempt| {
                let device = attempt.device();
                let mut session = self.ai.runtime().session(&self.model, device)?;
                let value = work(&mut session, device)?;
                *open = Some((device, session));
                Ok(value)
            },
        )?;
        if let Some(message) = fallback.message {
            self.ctx.set_message(message);
        }
        Ok(value)
    }
}

fn bad(what: &str) -> AiError {
    AiError::Inference(format!(
        "the {what} model answered with something unexpected"
    ))
}

fn tensor(planes: Vec<f32>, channels: usize, w: u32, h: u32) -> Result<Tensor<f32>, AiError> {
    Tensor::from_array(([1usize, channels, h as usize, w as usize], planes))
        .map_err(|e| AiError::Inference(e.to_string()))
}

/// the picture a model answered with, `w` by `h`, interleaved
fn picture_of(
    outputs: &ort::session::SessionOutputs,
    w: u32,
    h: u32,
    what: &str,
) -> Result<Vec<f32>, AiError> {
    if outputs.len() == 0 {
        return Err(bad(what));
    }
    let (_, data) = outputs[0]
        .try_extract_tensor::<f32>()
        .map_err(|e| AiError::Inference(e.to_string()))?;
    let (w, h) = (w as usize, h as usize);
    if data.len() != w * h * 3 {
        return Err(bad(what));
    }
    Ok(to_interleaved(data, w, h, 3))
}

type Cancelled<'a> = &'a (dyn Fn() -> bool + Sync);

fn fill(
    session: &mut Session,
    device: Device,
    picture: &[f32],
    hole: &[f32],
    cancelled: Cancelled,
) -> Result<Vec<f32>, AiError> {
    let n = WINDOW as usize;
    let image = tensor(to_planar(picture, n, n, 3), 3, WINDOW, WINDOW)?;
    let mask = tensor(hole.to_vec(), 1, WINDOW, WINDOW)?;
    let inputs = ort::inputs!["image" => image, "mask" => mask];
    let mut out = vision::run(session, inputs, device, cancelled, |o| {
        picture_of(o, WINDOW, WINDOW, "object remover")
    })?;
    // it takes 0 to 1 but answers with 0 to 255
    out.iter_mut()
        .for_each(|v| *v = (*v / 255.0).clamp(0.0, 1.0));
    Ok(out)
}

fn restore(
    session: &mut Session,
    device: Device,
    face: &[f32],
    cancelled: Cancelled,
) -> Result<Vec<f32>, AiError> {
    let n = WINDOW as usize;
    let mut planes = to_planar(face, n, n, 3);
    // from -1 to 1 on both sides
    planes.iter_mut().for_each(|v| *v = *v * 2.0 - 1.0);
    let input = tensor(planes, 3, WINDOW, WINDOW)?;
    let mut out = vision::run(session, ort::inputs![input], device, cancelled, |o| {
        picture_of(o, WINDOW, WINDOW, "face restore")
    })?;
    out.iter_mut()
        .for_each(|v| *v = (*v * 0.5 + 0.5).clamp(0.0, 1.0));
    Ok(out)
}

/// `side` by `side` pixels averaged into one, `side` times smaller each way
fn shrink(pixels: &[f32], w: u32, h: u32, side: u32) -> Vec<f32> {
    if side == 1 {
        return pixels.to_vec();
    }
    let (w, side) = (w as usize, side as usize);
    let (nw, nh) = (w / side, h as usize / side);
    let mut out = vec![0.0; nw * nh * 3];
    for (y, row) in pixels.chunks_exact(w * 3).enumerate().take(nh * side) {
        let dst = &mut out[y / side * nw * 3..][..nw * 3];
        for (x, px) in row.as_chunks::<3>().0.iter().enumerate().take(nw * side) {
            for c in 0..3 {
                dst[x / side * 3 + c] += px[c];
            }
        }
    }
    let share = 1.0 / (side * side) as f32;
    out.iter_mut().for_each(|v| *v *= share);
    out
}

/// one tile through real-esrgan, `by` times its size
fn enlarge_tile(
    session: &mut Session,
    device: Device,
    tile: &Tile,
    pixels: &[f32],
    by: u32,
    cancelled: Cancelled,
) -> Result<Vec<f32>, AiError> {
    let (w, h) = (tile.width, tile.height);
    let input = tensor(to_planar(pixels, w as usize, h as usize, 3), 3, w, h)?;
    let mut out = vision::run(session, ort::inputs![input], device, cancelled, |o| {
        picture_of(o, w * GROWS, h * GROWS, "upscale")
    })?;
    out.iter_mut().for_each(|v| *v = v.clamp(0.0, 1.0));
    Ok(shrink(&out, w * GROWS, h * GROWS, GROWS / by))
}

/// runs a whole picture through an open real-esrgan session in tiles of `tile` pixels
fn enlarge_all(
    session: &mut Session,
    device: Device,
    tile: u32,
    picture: &mut Enlarge,
    keep_going: impl FnMut(usize, usize) -> bool,
    cancelled: Cancelled,
) -> Result<(), AiError> {
    if ![1, 2, 4].contains(&picture.by) {
        return Err(AiError::Inference(format!(
            "pictures cannot be made {} times bigger",
            picture.by
        )));
    }
    let overlap = OVERLAP.min(tile / 4);
    let plan = TilePlan::new(picture.width, picture.height, tile, overlap)?;
    let (by, cut) = (picture.by, picture.cut);
    tiles::run_rows(
        &plan,
        3,
        by,
        |t| {
            let Some(pixels) = cut(t) else {
                return Ok(None);
            };
            enlarge_tile(session, device, t, &pixels, by, cancelled).map(Some)
        },
        keep_going,
        &mut *picture.rows,
    )
}

/// runs one real-esrgan file directly, for trying it out without the model manager
pub fn enlarge_with(
    runtime: &crate::Runtime,
    model: &Path,
    device: Device,
    tile: u32,
    mut picture: Enlarge,
    cancelled: Cancelled,
) -> Result<(), AiError> {
    let mut session = runtime.session(model, device)?;
    let go = |_, _| !cancelled();
    enlarge_all(&mut session, device, tile, &mut picture, go, cancelled)
}

/// the object remover's model, which goes back to rest when the job is done with it
struct Filler<'a>(Kept<'a>);

impl Drop for Filler<'_> {
    fn drop(&mut self) {
        if let Some(open) = self.0.open.take() {
            self.0.ai.rest_filler(open);
        }
    }
}

impl HoleFiller for Filler<'_> {
    fn fill(&mut self, picture: &[f32], hole: &[f32]) -> Result<Vec<f32>, JobError> {
        let ctx = self.0.ctx;
        self.0
            .run(|session, device| fill(session, device, picture, hole, &|| ctx.is_cancelled()))
    }
}

impl FaceRestorer for Kept<'_> {
    fn restore(&mut self, face: &[f32]) -> Result<Vec<f32>, JobError> {
        let ctx = self.ctx;
        self.run(|session, device| restore(session, device, face, &|| ctx.is_cancelled()))
    }
}

impl PhotoRepair for AiService {
    fn hole_filler<'a>(
        &'a self,
        ctx: &'a JobContext,
    ) -> Result<Box<dyn HoleFiller + 'a>, JobError> {
        let mut kept = Kept::new(self, ctx, "Remove object", Task::RemoveObject)?;
        kept.open = self.take_filler();
        Ok(Box::new(Filler(kept)))
    }

    fn face_restorer<'a>(
        &'a self,
        ctx: &'a JobContext,
    ) -> Result<Box<dyn FaceRestorer + 'a>, JobError> {
        let kept = Kept::new(self, ctx, "Restore faces", Task::RestoreFace)?;
        Ok(Box::new(kept))
    }

    fn enlarge(
        &self,
        model: UpscaleModel,
        mut picture: Enlarge,
        [from, to]: [f32; 2],
        ctx: &JobContext,
    ) -> Result<(), JobError> {
        if !self.runtime().is_loaded() {
            return Err(AiError::RuntimeMissing.into());
        }
        let tool = if picture.by == 1 {
            "Reduce noise"
        } else {
            "Upscale"
        };
        let path = self.wait_for_model(model.model(), ctx)?;
        ctx.checkpoint()?;
        ctx.set_progress(from);
        ctx.set_message("Loading the model");
        let cancelled = || ctx.is_cancelled();
        let tiling = Tiling::Always {
            start: TILE,
            align: 32,
            min: SMALLEST_TILE,
        };
        let (width, height) = (picture.width, picture.height);
        let ((), fallback) =
            self.run_with_fallback(tool, width, height, tiling, |attempt: &Attempt| {
                let device = attempt.device();
                let tile = attempt.tile().unwrap_or(TILE);
                let mut session = self.runtime().session(&path, device)?;
                let go = |done: usize, all: usize| {
                    ctx.set_progress(from + (to - from) * done as f32 / all.max(1) as f32);
                    ctx.set_message(format!("Part {} of {all}", (done + 1).min(all)));
                    // this also holds the work while the job is paused
                    ctx.checkpoint().is_ok()
                };
                enlarge_all(&mut session, device, tile, &mut picture, go, &cancelled)
            })?;
        if let Some(message) = fallback.message {
            ctx.set_message(message);
        }
        Ok(())
    }

    fn colourise(
        &self,
        which: Colouriser,
        draw: DrawAt,
        ctx: &JobContext,
    ) -> Result<Chroma, JobError> {
        self.chroma(which, draw, ctx)
    }

    fn on_gpu(&self) -> bool {
        self.runtime().choose(self.provider()).device.is_gpu()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_choice_names_its_own_model() {
        assert_eq!(UpscaleModel::Best.model(), "real-esrgan-x4plus");
        assert_eq!(UpscaleModel::Fast.model(), "real-esrgan-general");
    }

    #[test]
    fn shrinking_averages_blocks() {
        // four by two pixels, each channel its own number
        let px: Vec<f32> = (0..8).flat_map(|i| [i as f32, 10.0, -(i as f32)]).collect();
        let half = shrink(&px, 4, 2, 2);
        assert_eq!(half, [2.5, 10.0, -2.5, 4.5, 10.0, -4.5]);
        assert_eq!(shrink(&px, 4, 2, 1), px);
    }

    #[test]
    fn tiles_overlap_by_less_than_half_at_every_size() {
        let mut tile = Some(TILE);
        while let Some(t) = tile {
            assert!(TilePlan::new(1000, 1000, t, OVERLAP.min(t / 4)).is_ok());
            tile = tiles::smaller_tile(t, 32, SMALLEST_TILE);
        }
    }
}
