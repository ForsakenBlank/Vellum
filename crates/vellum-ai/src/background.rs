//! finding the subject of a picture, for the background remover: birefnet looks at the
//! whole picture shrunk to its input size and answers how much each pixel belongs to the
//! subject. making the edge fit the full size picture is `vellum-image`'s job.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ort::session::{RunOptions, Session};
use ort::value::Tensor;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vellum_core::JobError;
use vellum_core::jobs::JobContext;

use crate::error::AiError;
use crate::fallback::{Attempt, Tiling};
use crate::provider::Device;
use crate::registry::{self, Task};
use crate::service::AiService;
use crate::tensor::to_planar;

/// what the model was trained on: imagenet's average colour and spread
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];
/// the input size, for a model that does not say
const INPUT: u32 = 1024;

/// which background model to use
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CutoutQuality {
    /// the cleanest edges; a big download and slower
    #[default]
    Best,
    /// a quarter of the download and a bit over half the time, with softer hair
    Fast,
}

impl CutoutQuality {
    /// the registry id of the model
    pub fn model(self) -> &'static str {
        registry::MODELS
            .iter()
            .find(|m| {
                m.task == Task::RemoveBackground && m.default_for_task == (self == Self::Best)
            })
            .map_or("birefnet", |m| m.id)
    }
}

/// how much each pixel belongs to the subject, 0 to 1, row by row. it covers the whole
/// picture whatever the picture's shape, so its pixels need not be square.
#[derive(Debug, Clone, PartialEq)]
pub struct Matte {
    pub width: u32,
    pub height: u32,
    pub data: Vec<f32>,
}

/// draws the picture at a given width and height: straight srgb, interleaved, 0 to 1
pub type DrawAt<'a> = &'a (dyn Fn(u32, u32) -> Vec<f32> + Sync);

/// something that can find the subject of a picture. the app uses [`AiService`]; tests
/// use one that answers without a model.
pub trait SubjectFinder: Send + Sync {
    fn find_subject(
        &self,
        draw: DrawAt,
        quality: CutoutQuality,
        ctx: &JobContext,
    ) -> Result<Matte, JobError>;

    /// true if the work happens on a graphics card, so the job waits in the right queue
    fn on_gpu(&self) -> bool {
        false
    }
}

impl SubjectFinder for AiService {
    fn find_subject(
        &self,
        draw: DrawAt,
        quality: CutoutQuality,
        ctx: &JobContext,
    ) -> Result<Matte, JobError> {
        // nobody should wait for a big download and only then hear it cannot run
        if !self.runtime().is_loaded() {
            return Err(AiError::RuntimeMissing.into());
        }
        let model = self.wait_for_model(quality.model(), ctx)?;
        ctx.checkpoint()?;
        ctx.set_indeterminate();
        let (matte, fallback) = self.run_with_fallback(
            "Remove background",
            INPUT,
            INPUT,
            Tiling::Never,
            |attempt: &Attempt| {
                ctx.set_message("Loading the model");
                let mut session = self.runtime().session(&model, attempt.device())?;
                if ctx.is_cancelled() {
                    return Err(AiError::Cancelled);
                }
                ctx.set_message("Finding the subject");
                infer(&mut session, attempt.device(), draw, &|| ctx.is_cancelled())
            },
        )?;
        if let Some(message) = fallback.message {
            ctx.set_message(message);
        }
        Ok(matte)
    }

    fn on_gpu(&self) -> bool {
        self.runtime().choose(self.provider()).device.is_gpu()
    }
}

/// the width and height a model wants, or the usual ones when it takes any size
fn input_size(session: &Session) -> (u32, u32) {
    let shape = session
        .inputs()
        .first()
        .and_then(|i| i.dtype().tensor_shape().map(|s| s.to_vec()))
        .unwrap_or_default();
    let side = |at: usize| {
        shape
            .get(at)
            .and_then(|&v| u32::try_from(v).ok())
            .filter(|&v| v > 0)
            .unwrap_or(INPUT)
    };
    (side(3), side(2))
}

/// runs the model once over the whole picture. `cancelled` is asked while it runs, so a
/// cancel stops a slow run on the processor within a moment.
fn infer(
    session: &mut Session,
    device: Device,
    draw: DrawAt,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Matte, AiError> {
    let fail = |e: ort::Error| AiError::from_ort(device, &e.to_string());
    let (w, h) = input_size(session);
    let mut pixels = draw(w, h);
    for p in pixels.as_chunks_mut::<3>().0 {
        for c in 0..3 {
            p[c] = (p[c] - MEAN[c]) / STD[c];
        }
    }
    let planes = to_planar(&pixels, w as usize, h as usize, 3);
    let input = Tensor::from_array(([1usize, 3, h as usize, w as usize], planes)).map_err(fail)?;
    let options = RunOptions::new().map_err(fail)?;
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Acquire) {
                if cancelled() {
                    let _ = options.terminate();
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let result = session
            .run_with_options(ort::inputs![input], &options)
            .map_err(fail)
            .and_then(|outputs| matte_of(&outputs));
        done.store(true, Ordering::Release);
        if cancelled() {
            return Err(AiError::Cancelled);
        }
        result
    })
}

/// the last output is the finished mask, as logits
fn matte_of(outputs: &ort::session::SessionOutputs) -> Result<Matte, AiError> {
    let bad = || AiError::Inference("the model answered with something that is not a mask".into());
    let last = outputs.len().checked_sub(1).ok_or_else(bad)?;
    let (shape, data) = outputs[last]
        .try_extract_tensor::<f32>()
        .map_err(|e| AiError::Inference(e.to_string()))?;
    let dims: Vec<u32> = shape
        .iter()
        .filter_map(|&v| u32::try_from(v).ok())
        .collect();
    let [.., height, width] = dims[..] else {
        return Err(bad());
    };
    let len = width as usize * height as usize;
    if len == 0 || data.len() < len {
        return Err(bad());
    }
    Ok(Matte {
        width,
        height,
        data: data[..len].iter().map(|v| sigmoid(*v)).collect(),
    })
}

fn sigmoid(v: f32) -> f32 {
    1.0 / (1.0 + (-v).exp())
}

/// runs one model file directly, for tests with a tiny stand in model
pub fn find_with(
    runtime: &crate::Runtime,
    model: &Path,
    device: Device,
    draw: DrawAt,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Matte, AiError> {
    let mut session = runtime.session(model, device)?;
    infer(&mut session, device, draw, cancelled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_quality_names_its_own_model() {
        assert_eq!(CutoutQuality::Best.model(), "birefnet");
        assert_eq!(CutoutQuality::Fast.model(), "birefnet-lite");
    }

    #[test]
    fn logits_become_shares() {
        assert_eq!(sigmoid(0.0), 0.5);
        assert!(sigmoid(12.0) > 0.999 && sigmoid(-12.0) < 0.001);
    }
}
