//! runs a real model through a real onnx runtime library. the library is not part of the
//! repo, so this only runs when `ORT_DYLIB_PATH` names one, eg the `libonnxruntime.so`
//! inside the `onnxruntime` python wheel. without it the tests pass with a note.

use std::path::{Path, PathBuf};

use ort::session::Session;
use ort::value::Tensor;
use vellum_ai::error::AiError;
use vellum_ai::fallback::{self, Attempt, Tiling};
use vellum_ai::provider::{AiProvider, Device};
use vellum_ai::runtime::Runtime;
use vellum_ai::tensor::{to_interleaved, to_planar};
use vellum_ai::tiles::{TilePlan, run_tiled};

fn model() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/double_plus_one.onnx")
}

fn runtime() -> Option<Runtime> {
    let Some(path) = std::env::var_os("ORT_DYLIB_PATH") else {
        eprintln!("ORT_DYLIB_PATH is not set, so the real runtime tests are skipped");
        return None;
    };
    let rt = Runtime::load(&[PathBuf::from(path)]);
    assert!(rt.is_loaded(), "{:?}", rt.status(AiProvider::Auto).note);
    Some(rt)
}

/// runs the model on an interleaved rgb image
fn infer(session: &mut Session, pixels: &[f32], w: u32, h: u32) -> Result<Vec<f32>, AiError> {
    let (w, h) = (w as usize, h as usize);
    let input = Tensor::from_array(([1usize, 3, h, w], to_planar(pixels, w, h, 3)))
        .map_err(|e| AiError::Inference(e.to_string()))?;
    let outputs = session
        .run(ort::inputs!["input" => input])
        .map_err(|e| AiError::from_ort(Device::Cpu, &e.to_string()))?;
    let (_, data) = outputs["output"]
        .try_extract_tensor::<f32>()
        .map_err(|e| AiError::Inference(e.to_string()))?;
    Ok(to_interleaved(data, w, h, 3))
}

fn image(w: u32, h: u32) -> Vec<f32> {
    (0..w * h * 3).map(|i| (i % 97) as f32 / 97.0).collect()
}

#[test]
fn runs_whole_and_tiled_with_the_same_result() {
    let Some(rt) = runtime() else { return };
    let status = rt.status(AiProvider::Auto);
    assert!(status.version.is_some());
    assert!(status.devices.contains(&Device::Cpu));

    let (w, h) = (75u32, 41u32);
    let pixels = image(w, h);
    let mut session = rt.session(&model(), Device::Cpu).unwrap();
    let whole = infer(&mut session, &pixels, w, h).unwrap();
    assert!(
        whole
            .iter()
            .zip(&pixels)
            .all(|(o, i)| (o - (i * 2.0 + 1.0)).abs() < 1e-6)
    );

    let plan = TilePlan::new(w, h, 32, 8).unwrap();
    let tiled = run_tiled(
        &plan,
        &pixels,
        3,
        3,
        1,
        |tile, data| infer(&mut session, &data, tile.width, tile.height),
        |_, _| true,
    )
    .unwrap();
    let worst = tiled
        .iter()
        .zip(&whole)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(worst < 1e-5, "tiles differ by {worst}");
}

#[test]
fn a_card_that_cannot_start_falls_back_to_the_processor() {
    let Some(rt) = runtime() else { return };
    // the python wheel is a cpu build, so cuda cannot start there
    if rt.devices().contains(&Device::Cuda) {
        eprintln!("this build offers cuda, so the fallback is not exercised");
        return;
    }
    let (w, h) = (40u32, 30u32);
    let pixels = image(w, h);
    let attempts = fallback::plan(Device::Cuda, w, h, Tiling::Never);
    let (out, fb) = fallback::run(&attempts, |attempt: &Attempt| {
        let mut session = rt.session(&model(), attempt.device())?;
        infer(&mut session, &pixels, w, h)
    })
    .unwrap();
    assert_eq!(
        fb.used,
        Attempt::Whole {
            device: Device::Cpu
        }
    );
    assert_eq!(fb.broken, Some(Device::Cuda));
    assert!(
        fb.message
            .unwrap_or_default()
            .contains("could not run this model")
    );
    assert_eq!(out.len(), pixels.len());
}

/// a tiny model with birefnet's input, output and normalisation that calls bright pixels
/// the subject
#[test]
fn finds_the_subject_through_a_real_session() {
    let Some(rt) = runtime() else { return };
    let model = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/bright_is_subject.onnx");
    let draw = |w: u32, h: u32| -> Vec<f32> {
        assert_eq!((w, h), (64, 64), "the model says what size it wants");
        (0..w * h)
            .flat_map(|i| [if i % w < 20 { 1.0f32 } else { 0.0 }; 3])
            .collect()
    };
    let matte =
        vellum_ai::background::find_with(&rt, &model, Device::Cpu, &draw, &|| false).unwrap();
    assert_eq!((matte.width, matte.height), (64, 64));
    assert!(matte.data[5] > 0.99, "{}", matte.data[5]);
    assert!(matte.data[40] < 0.01, "{}", matte.data[40]);

    let stopped = vellum_ai::background::find_with(&rt, &model, Device::Cpu, &draw, &|| true);
    assert_eq!(stopped.err(), Some(AiError::Cancelled));
}
