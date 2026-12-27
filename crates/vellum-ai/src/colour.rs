//! colour for black and white photos. ddcolor and deoldify look at a small grey copy of
//! the picture and say what colour each part should be; keeping the photo's own lightness
//! and detail is `vellum-image`'s job.

use std::path::Path;

use ort::session::Session;
use ort::value::Tensor;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vellum_core::JobError;
use vellum_core::jobs::JobContext;

use crate::error::AiError;
use crate::fallback::{Attempt, Tiling};
use crate::lab;
use crate::provider::Device;
use crate::registry;
use crate::service::AiService;
use crate::tensor::to_planar;
use crate::vision::{self, DrawAt};

/// which colouriser to use
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Colouriser {
    /// ddcolor: the most natural colours
    #[default]
    Natural,
    /// deoldify: stronger colours and a quarter of the download
    Bold,
}

impl Colouriser {
    /// the registry id of the model
    pub fn model(self) -> &'static str {
        match self {
            Self::Natural => "ddcolor",
            Self::Bold => "deoldify-artistic",
        }
    }

    /// the side of the square the model works on
    fn side(self) -> u32 {
        match self {
            Self::Natural => 512,
            Self::Bold => 256,
        }
    }
}

/// the colour a model picked for each part of a picture, as lab's a and b
#[derive(Debug, Clone, PartialEq)]
pub struct Chroma {
    pub width: u32,
    pub height: u32,
    /// row by row
    pub ab: Vec<[f32; 2]>,
}

/// each pixel with its colour taken out, keeping how light it looks
fn greyed(pixels: &mut [f32]) {
    for p in pixels.as_chunks_mut::<3>().0 {
        let [l, ..] = lab::from_srgb(*p);
        *p = lab::to_srgb([l, 0.0, 0.0]);
    }
}

/// ddcolor answers with two planes of a and b
fn from_planes(data: &[f32], n: usize) -> Vec<[f32; 2]> {
    (0..n).map(|i| [data[i], data[n + i]]).collect()
}

/// deoldify answers with a colour picture, 0 to 255, of which only the colour is kept
fn from_picture(data: &[f32], n: usize) -> Vec<[f32; 2]> {
    (0..n)
        .map(|i| {
            let rgb = [0, 1, 2].map(|c| (data[c * n + i] / 255.0).clamp(0.0, 1.0));
            let [_, a, b] = lab::from_srgb(rgb);
            [a, b]
        })
        .collect()
}

fn run(
    session: &mut Session,
    device: Device,
    which: Colouriser,
    grey: &[f32],
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<[f32; 2]>, AiError> {
    let side = which.side() as usize;
    let mut planes = to_planar(grey, side, side, 3);
    if which == Colouriser::Bold {
        planes.iter_mut().for_each(|v| *v *= 255.0);
    }
    let input = Tensor::from_array(([1usize, 3, side, side], planes))
        .map_err(|e| AiError::Inference(e.to_string()))?;
    vision::run(session, ort::inputs![input], device, cancelled, |out| {
        let (_, data) = out[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| AiError::Inference(e.to_string()))?;
        let n = side * side;
        match which {
            Colouriser::Natural if data.len() == 2 * n => Ok(from_planes(data, n)),
            Colouriser::Bold if data.len() == 3 * n => Ok(from_picture(data, n)),
            _ => Err(AiError::Inference(
                "the colouriser answered with something unexpected".into(),
            )),
        }
    })
}

/// runs one colouriser file directly, for trying it out without the model manager
pub fn colour_with(
    runtime: &crate::Runtime,
    model: &Path,
    device: Device,
    which: Colouriser,
    draw: DrawAt,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Chroma, AiError> {
    let side = which.side();
    let mut grey = draw(side, side);
    greyed(&mut grey);
    let mut session = runtime.session(model, device)?;
    let ab = run(&mut session, device, which, &grey, cancelled)?;
    Ok(Chroma {
        width: side,
        height: side,
        ab,
    })
}

impl AiService {
    /// the colours of a picture, drawn for the model by `draw`
    pub(crate) fn chroma(
        &self,
        which: Colouriser,
        draw: DrawAt,
        ctx: &JobContext,
    ) -> Result<Chroma, JobError> {
        if !self.runtime().is_loaded() {
            return Err(AiError::RuntimeMissing.into());
        }
        let spec = registry::find(which.model())
            .ok_or_else(|| AiError::UnknownModel(which.model().into()))?;
        let path = self.wait_for_model(spec.id, ctx)?;
        ctx.checkpoint()?;
        ctx.set_message("Choosing colours");
        let side = which.side();
        let mut grey = draw(side, side);
        greyed(&mut grey);
        let cancelled = || ctx.is_cancelled();
        let (ab, fallback) = self.run_with_fallback(
            "Colourise",
            side,
            side,
            Tiling::Never,
            |attempt: &Attempt| {
                let device = attempt.device();
                let mut session = self.runtime().session(&path, device)?;
                run(&mut session, device, which, &grey, &cancelled)
            },
        )?;
        if let Some(message) = fallback.message {
            ctx.set_message(message);
        }
        Ok(Chroma {
            width: side,
            height: side,
            ab,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_choice_has_a_model_in_the_registry() {
        for which in [Colouriser::Natural, Colouriser::Bold] {
            assert!(registry::find(which.model()).is_some());
        }
    }

    #[test]
    fn greying_keeps_the_lightness() {
        let mut px = [1.0, 0.0, 0.0, 0.2, 0.6, 0.9];
        let before: Vec<f32> = px
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| lab::from_srgb(*p)[0])
            .collect();
        greyed(&mut px);
        for (p, l) in px.as_chunks::<3>().0.iter().zip(before) {
            assert!((p[0] - p[1]).abs() < 0.002 && (p[1] - p[2]).abs() < 0.002);
            assert!((lab::from_srgb(*p)[0] - l).abs() < 0.2);
        }
    }

    #[test]
    fn both_kinds_of_answer_become_a_and_b() {
        assert_eq!(
            from_planes(&[1.0, 2.0, 3.0, 4.0], 2),
            [[1.0, 3.0], [2.0, 4.0]]
        );
        // two pixels, red and grey, as planes of 0 to 255
        let ab = from_picture(&[255.0, 128.0, 0.0, 128.0, 0.0, 128.0], 2);
        assert!(ab[0][0] > 70.0 && ab[0][1] > 60.0);
        assert!(ab[1][0].abs() < 0.1 && ab[1][1].abs() < 0.1);
    }
}
