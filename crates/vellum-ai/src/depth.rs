//! how far away each part of a picture is, with depth anything v2. the answer is a small
//! map of the whole picture; fitting it to the picture's edges is `vellum-image`'s job.

use ort::value::Tensor;
use vellum_core::JobError;
use vellum_core::jobs::JobContext;

use crate::error::AiError;
use crate::fallback::{Attempt, Tiling};
use crate::registry::{self, Task};
use crate::service::AiService;
use crate::tensor::to_planar;
use crate::vision::{self, DrawAt};

/// the shorter side the model was trained on
const SHORT: u32 = 518;
/// a very wide or tall picture is not looked at larger than this
const LONG: u32 = 1036;
/// the model cuts its input into squares this big, so the sides must divide by it
const PATCH: u32 = 14;

/// how near each part of a picture is, 0 for the farthest and 1 for the nearest. only the
/// order means something: it is not a distance.
#[derive(Debug, Clone, PartialEq)]
pub struct DepthMap {
    pub width: u32,
    pub height: u32,
    /// row by row
    pub data: Vec<f32>,
}

/// something that can tell how far away things are. the app uses [`AiService`]; tests use
/// one that answers without a model.
pub trait DepthFinder: Send + Sync {
    /// the depth of a `size` picture
    fn find_depth(
        &self,
        size: (u32, u32),
        draw: DrawAt,
        ctx: &JobContext,
    ) -> Result<DepthMap, JobError>;

    /// true if the work happens on a graphics card, so the job waits in the right queue
    fn on_gpu(&self) -> bool {
        false
    }
}

/// the size the model is given for a `w` by `h` picture: the same shape, sides that divide
/// by 14
fn input_size((w, h): (u32, u32)) -> (u32, u32) {
    let (short, long) = (w.min(h).max(1) as f32, w.max(h).max(1) as f32);
    let k = (SHORT as f32 / short).min(LONG as f32 / long);
    let side = |v: u32| (((v as f32 * k) / PATCH as f32).round() as u32).max(1) * PATCH;
    (side(w), side(h))
}

/// stretches the model's answer, where bigger is nearer, over 0 to 1
fn normalise(mut data: Vec<f32>) -> Vec<f32> {
    let finite = data.iter().copied().filter(|v| v.is_finite());
    let (low, high) = finite.fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
    let span = high - low;
    for v in &mut data {
        *v = if span > 1e-6 && v.is_finite() {
            (*v - low) / span
        } else {
            0.0
        };
    }
    data
}

impl DepthFinder for AiService {
    fn find_depth(
        &self,
        size: (u32, u32),
        draw: DrawAt,
        ctx: &JobContext,
    ) -> Result<DepthMap, JobError> {
        if !self.runtime().is_loaded() {
            return Err(AiError::RuntimeMissing.into());
        }
        let spec = registry::default_for(Task::Depth)
            .ok_or_else(|| AiError::UnknownModel("depth".into()))?;
        let path = self.wait_for_model(spec.id, ctx)?;
        ctx.checkpoint()?;
        ctx.set_message("Working out the depth");
        let (w, h) = input_size(size);
        let mut pixels = draw(w, h);
        vision::normalise(&mut pixels);
        let planes = to_planar(&pixels, w as usize, h as usize, 3);
        let cancelled = || ctx.is_cancelled();
        let (data, fallback) =
            self.run_with_fallback("Portrait blur", w, h, Tiling::Never, |attempt: &Attempt| {
                let device = attempt.device();
                let mut session = self.runtime().session(&path, device)?;
                let input =
                    Tensor::from_array(([1usize, 3, h as usize, w as usize], planes.clone()))
                        .map_err(|e| AiError::Inference(e.to_string()))?;
                vision::run(
                    &mut session,
                    ort::inputs![input],
                    device,
                    &cancelled,
                    |out| {
                        let (_, data) = out[0]
                            .try_extract_tensor::<f32>()
                            .map_err(|e| AiError::Inference(e.to_string()))?;
                        if data.len() != (w * h) as usize {
                            return Err(AiError::Inference(
                                "the depth model answered with something unexpected".into(),
                            ));
                        }
                        Ok(data.to_vec())
                    },
                )
            })?;
        if let Some(message) = fallback.message {
            ctx.set_message(message);
        }
        Ok(DepthMap {
            width: w,
            height: h,
            data: normalise(data),
        })
    }

    fn on_gpu(&self) -> bool {
        self.runtime().choose(self.provider()).device.is_gpu()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_input_keeps_the_shape_and_divides_by_the_patch() {
        assert_eq!(input_size((4000, 3000)), (686, 518));
        assert_eq!(input_size((518, 518)), (518, 518));
        // a panorama is held to the longest side
        assert_eq!(input_size((8000, 1000)), (1036, 126));
        for size in [(1, 1), (300, 900), (4001, 2999)] {
            let (w, h) = input_size(size);
            assert!(w % PATCH == 0 && h % PATCH == 0 && w > 0 && h > 0);
        }
    }

    #[test]
    fn depth_is_stretched_over_zero_to_one() {
        assert_eq!(normalise(vec![2.0, 4.0, 3.0]), [0.0, 1.0, 0.5]);
        assert_eq!(normalise(vec![5.0, 5.0]), [0.0, 0.0]);
        assert_eq!(normalise(vec![f32::NAN, 1.0, 3.0]), [0.0, 0.0, 1.0]);
    }
}
