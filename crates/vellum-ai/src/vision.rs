//! what the models that look at a whole picture share: how the picture is handed to them,
//! and running them so that a cancel does not have to wait for the end.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ort::session::{RunOptions, Session, SessionInputs, SessionOutputs};
use ort::value::Tensor;

use crate::error::AiError;
use crate::provider::Device;
use crate::tensor::to_planar;

/// draws the picture at a given width and height: straight srgb, interleaved, 0 to 1
pub type DrawAt<'a> = &'a (dyn Fn(u32, u32) -> Vec<f32> + Sync);

/// what these models were trained on: imagenet's average colour and spread
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

/// the width and height a model wants, or `usual` when it takes any size
fn input_size(session: &Session, usual: u32) -> (u32, u32) {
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
            .unwrap_or(usual)
    };
    (side(3), side(2))
}

/// rgb pixels in the colours the models expect
pub(crate) fn normalise(pixels: &mut [f32]) {
    for p in pixels.as_chunks_mut::<3>().0 {
        for c in 0..3 {
            p[c] = (p[c] - MEAN[c]) / STD[c];
        }
    }
}

/// the whole picture, squeezed to the model's input size and in its colours
pub(crate) fn input(session: &Session, draw: DrawAt, usual: u32) -> Result<Tensor<f32>, AiError> {
    let (w, h) = input_size(session, usual);
    let mut pixels = draw(w, h);
    normalise(&mut pixels);
    let planes = to_planar(&pixels, w as usize, h as usize, 3);
    Tensor::from_array(([1usize, 3, h as usize, w as usize], planes))
        .map_err(|e| AiError::Inference(e.to_string()))
}

/// runs a session once and reads its answer. `cancelled` is asked while it runs, so a
/// cancel stops a slow run within a moment.
pub(crate) fn run<'i, 'v: 'i, const N: usize, T>(
    session: &mut Session,
    inputs: impl Into<SessionInputs<'i, 'v, N>>,
    device: Device,
    cancelled: &(dyn Fn() -> bool + Sync),
    read: impl FnOnce(&SessionOutputs) -> Result<T, AiError>,
) -> Result<T, AiError> {
    let fail = |e: ort::Error| AiError::from_ort(device, &e.to_string());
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
            .run_with_options(inputs, &options)
            .map_err(fail)
            .and_then(|outputs| read(&outputs));
        done.store(true, Ordering::Release);
        if cancelled() {
            return Err(AiError::Cancelled);
        }
        result
    })
}

pub fn sigmoid(v: f32) -> f32 {
    1.0 / (1.0 + (-v).exp())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logits_become_shares() {
        assert_eq!(sigmoid(0.0), 0.5);
        assert!(sigmoid(12.0) > 0.999 && sigmoid(-12.0) < 0.001);
    }
}
