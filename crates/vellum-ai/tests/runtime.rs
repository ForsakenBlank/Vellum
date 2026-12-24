//! runs a real model through a real onnx runtime library. the library is not part of the
//! repo, so this only runs when `ORT_DYLIB_PATH` names one, eg the `libonnxruntime.so`
//! inside the `onnxruntime` python wheel. without it the tests pass with a note.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ort::session::Session;
use ort::value::Tensor;
use vellum_ai::download::HttpFetcher;
use vellum_ai::error::AiError;
use vellum_ai::fallback::{self, Attempt, Tiling};
use vellum_ai::objects::{Click, Embedding, LookedAt, ObjectPicker};
use vellum_ai::provider::{AiProvider, Device};
use vellum_ai::registry;
use vellum_ai::repair::{Enlarge, FACE_POINTS, PhotoRepair, WINDOW, enlarge_with};
use vellum_ai::runtime::Runtime;
use vellum_ai::service::AiService;
use vellum_ai::store::ModelStore;
use vellum_ai::tensor::{to_interleaved, to_planar};
use vellum_ai::tiles::{TilePlan, run_tiled};
use vellum_core::events::EventBus;
use vellum_core::jobs::{JobContext, JobLimits, JobQueue, JobSpec, JobState};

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

/// the real segment anything model, about 155 MB: set `VELLUM_SAM2_DIR` to a folder with
/// its four files, such as `{data}/ai/models/sam2.1-tiny`, to run the tests that need it
fn sam() -> Option<PathBuf> {
    let dir = std::env::var_os("VELLUM_SAM2_DIR").map(PathBuf::from);
    if dir.is_none() {
        eprintln!("VELLUM_SAM2_DIR is not set, so the real click to select tests are skipped");
    }
    dir
}

#[test]
fn picks_the_object_under_a_click() {
    let (Some(rt), Some(dir)) = (runtime(), sam()) else {
        return;
    };
    // a red disc on the left and a blue box on the right, on grey
    let on_disc = |x: f32, y: f32| (x - 0.3).hypot(y - 0.5) < 0.15;
    let on_box = |x: f32, y: f32| (0.6..0.85).contains(&x) && (0.3..0.7).contains(&y);
    let draw = |w: u32, h: u32| -> Vec<f32> {
        (0..w * h)
            .flat_map(|i| {
                let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
                if on_disc(x, y) {
                    [0.85, 0.15, 0.1]
                } else if on_box(x, y) {
                    [0.1, 0.2, 0.8]
                } else {
                    [0.7, 0.7, 0.68]
                }
            })
            .collect()
    };
    let mut encoder = rt
        .session(&dir.join("vision_encoder.onnx"), Device::Cpu)
        .unwrap();
    let stopped = Embedding::make(&mut encoder, Device::Cpu, &draw, &|| true);
    assert_eq!(stopped.err(), Some(AiError::Cancelled));
    let seen = Embedding::make(&mut encoder, Device::Cpu, &draw, &|| false).unwrap();
    let mut decoder = rt
        .session(&dir.join("prompt_encoder_mask_decoder.onnx"), Device::Cpu)
        .unwrap();
    let mut overlap = |at: [f32; 2], inside: &dyn Fn(f32, f32) -> bool| {
        let m = seen
            .pick(&mut decoder, &[Click::keep(at)])
            .unwrap()
            .expect("there is something here");
        let (mut both, mut either) = (0, 0);
        for (i, v) in m.logits.iter().enumerate() {
            let (x, y) = (i as u32 % m.width, i as u32 / m.width);
            let want = inside(
                (x as f32 + 0.5) / m.width as f32,
                (y as f32 + 0.5) / m.height as f32,
            );
            both += u32::from(want && *v > 0.0);
            either += u32::from(want || *v > 0.0);
        }
        both as f32 / either as f32
    };
    let (disc, square) = (overlap([0.3, 0.5], &on_disc), overlap([0.7, 0.5], &on_box));
    assert!(disc > 0.95 && square > 0.95, "disc {disc}, box {square}");
}

/// the same model as the app uses it: installed in a models folder, looked at in a job
#[test]
fn the_service_looks_in_a_job_and_then_answers_clicks() {
    let (Some(rt), Some(dir)) = (runtime(), sam()) else {
        return;
    };
    let draw = |w: u32, h: u32| -> Vec<f32> {
        (0..w * h)
            .flat_map(|i| {
                let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
                [if (x - 0.3).hypot(y - 0.5) < 0.15 {
                    0.9
                } else {
                    0.2
                }; 3]
            })
            .collect()
    };
    let home = tempfile::tempdir().unwrap();
    let store = ModelStore::new(home.path());
    let spec = registry::find("sam2.1-tiny").unwrap();
    std::fs::create_dir_all(store.dir(spec)).unwrap();
    for f in spec.files {
        std::fs::copy(dir.join(f.name), store.file_path(spec, f)).unwrap();
    }
    store.mark_verified(spec).unwrap();
    let bus = EventBus::new();
    let jobs = JobQueue::new(JobLimits::default(), bus.clone());
    let ai = AiService::new(
        rt,
        store,
        Arc::new(HttpFetcher::new()),
        jobs.clone(),
        bus,
        Arc::new(|| AiProvider::Cpu),
        None,
    );
    let seen = Arc::new(OnceLock::new());
    let (picker, out) = (ai.clone(), seen.clone());
    let job = jobs.submit(JobSpec::cpu("Find objects"), move |ctx: &JobContext| {
        let _ = out.set(picker.look(&draw, ctx)?);
        Ok(serde_json::Value::Null)
    });
    let done = jobs.wait(job, Duration::from_secs(60)).unwrap();
    assert_eq!(done.state, JobState::Completed, "{:?}", done.error);
    let seen: &Arc<dyn LookedAt> = seen.get().unwrap();
    let on_disc = [Click::keep([0.3, 0.5])];
    assert!(seen.pick(&on_disc).unwrap().is_some());
    assert_eq!(seen.pick(&[Click::keep([1.5, 0.5])]).unwrap(), None);
    // deleting the model closes it, and says so to whoever still hovers
    ai.delete(spec.id).unwrap();
    assert!(matches!(
        seen.pick(&on_disc),
        Err(AiError::NotInstalled { .. })
    ));
}

/// the real models that repair photos: set `VELLUM_MODELS_DIR` to a models folder, such as
/// `{data}/ai/models`, to run the tests that need them
fn repair_model(id: &str) -> Option<PathBuf> {
    let Some(dir) = std::env::var_os("VELLUM_MODELS_DIR") else {
        eprintln!("VELLUM_MODELS_DIR is not set, so the real photo repair tests are skipped");
        return None;
    };
    let spec = registry::find(id).expect("the model is in the registry");
    let path = PathBuf::from(dir).join(id).join(spec.main_file().name);
    if !path.is_file() {
        eprintln!("{} is not there, so its test is skipped", path.display());
        return None;
    }
    Some(path)
}

#[test]
fn an_upscaled_picture_shows_no_seams() {
    let (Some(rt), Some(model)) = (runtime(), repair_model("real-esrgan-general")) else {
        return;
    };
    // stripes, a disc and some grain, so there is detail everywhere along the seams
    let (w, h) = (220u32, 150u32);
    let picture: Vec<f32> = (0..w * h)
        .flat_map(|i| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let stripes = 0.5 + 0.3 * (x * 0.35 + y * 0.2).sin();
            let disc = if (x - 110.0).hypot(y - 75.0) < 50.0 {
                0.25
            } else {
                0.0
            };
            let grain = ((i.wrapping_mul(2_654_435_761) >> 24) as f32 / 255.0 - 0.5) * 0.06;
            [stripes, stripes * 0.6 + disc, 0.4 + disc].map(|v| (v + grain).clamp(0.0, 1.0))
        })
        .collect();
    let enlarge = |tile: u32, by: u32| {
        let plan = TilePlan::new(w, h, w, 0).unwrap();
        let mut out = Vec::new();
        enlarge_with(
            &rt,
            &model,
            Device::Cpu,
            tile,
            Enlarge {
                width: w,
                height: h,
                by,
                cut: &|t| Some(plan.cut(t, &picture, 3)),
                rows: &mut |_, rows| out.extend_from_slice(rows),
            },
            &|| false,
        )
        .unwrap();
        assert_eq!(out.len(), (w * by * h * by * 3) as usize);
        out
    };
    for by in [1, 2, 4] {
        let whole = enlarge(256, by);
        let tiled = enlarge(96, by);
        let worst = whole
            .iter()
            .zip(&tiled)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        let mean = whole
            .iter()
            .zip(&tiled)
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>()
            / whole.len() as f32;
        eprintln!("{by}x: tiles differ by {mean:.5} on average and {worst:.4} at most");
        assert!(mean < 0.5 / 255.0, "{by}x: off by {mean} on average");
        assert!(worst < 0.05, "{by}x: off by {worst}");
        // still the same picture, only bigger
        let average = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
        assert!((average(&tiled) - average(&picture)).abs() < 0.02);
    }
}

/// the app's own service with one installed model, taken from `VELLUM_MODELS_DIR`
fn service_with(rt: Runtime, id: &str, home: &Path) -> Option<(AiService, JobQueue)> {
    let file = repair_model(id)?;
    let spec = registry::find(id).expect("the model is in the registry");
    let store = ModelStore::new(home);
    std::fs::create_dir_all(store.dir(spec)).expect("a folder for the model");
    std::fs::copy(file, store.file_path(spec, spec.main_file())).expect("a copy of the model");
    store.mark_verified(spec).expect("a marker");
    let bus = EventBus::new();
    let jobs = JobQueue::new(JobLimits::default(), bus.clone());
    let ai = AiService::new(
        rt,
        store,
        Arc::new(HttpFetcher::new()),
        jobs.clone(),
        bus,
        Arc::new(|| AiProvider::Cpu),
        None,
    );
    Some((ai, jobs))
}

#[test]
fn a_hole_is_filled_from_around_it() {
    let Some(rt) = runtime() else { return };
    let home = tempfile::tempdir().unwrap();
    let Some((ai, jobs)) = service_with(rt, "lama", home.path()) else {
        return;
    };
    // a red box on a soft blue slope
    let n = WINDOW as usize;
    let in_box = |i: usize| (200..300).contains(&(i % n)) && (220..280).contains(&(i / n));
    let slope = move |i: usize| [0.1, 0.3, 0.4 + 0.4 * (i % n) as f32 / n as f32];
    let picture: Vec<f32> = (0..n * n)
        .flat_map(|i| if in_box(i) { [0.9, 0.1, 0.1] } else { slope(i) })
        .collect();
    let hole: Vec<f32> = (0..n * n).map(|i| f32::from(u8::from(in_box(i)))).collect();
    // the second time the model is still open from the first
    for _ in 0..2 {
        let (repair, picture, hole) = (ai.clone(), picture.clone(), hole.clone());
        let filled = Arc::new(OnceLock::new());
        let out = filled.clone();
        let job = jobs.submit(JobSpec::cpu("Remove object"), move |ctx: &JobContext| {
            let _ = out.set(repair.hole_filler(ctx)?.fill(&picture, &hole)?);
            Ok(serde_json::Value::Null)
        });
        let done = jobs.wait(job, Duration::from_secs(120)).unwrap();
        assert_eq!(done.state, JobState::Completed, "{:?}", done.error);
        let filled = filled.get().unwrap();
        for (i, px) in filled.as_chunks::<3>().0.iter().enumerate() {
            let most = if in_box(i) { 0.12 } else { 0.01 };
            for (got, want) in px.iter().zip(slope(i)) {
                assert!((got - want).abs() < most, "pixel {i}: {px:?}");
            }
        }
    }
    assert!(ai.delete("lama").is_ok());
}

#[test]
fn a_restored_face_keeps_its_size_and_colours() {
    let Some(rt) = runtime() else { return };
    let home = tempfile::tempdir().unwrap();
    let Some((ai, jobs)) = service_with(rt, "gfpgan-1.4", home.path()) else {
        return;
    };
    // not much of a face, but enough to see that colours go in and come out the same way
    let n = WINDOW as usize;
    let face: Vec<f32> = (0..n * n)
        .flat_map(|i| {
            let (x, y) = ((i % n) as f32, (i / n) as f32);
            let eye = FACE_POINTS[..2]
                .iter()
                .any(|p| (x - p[0]).hypot(y - p[1]) < 18.0);
            let skin = ((x - 256.0) / 170.0).hypot((y - 280.0) / 220.0) < 1.0;
            match (eye, skin) {
                (true, _) => [0.1, 0.1, 0.1],
                (_, true) => [0.85, 0.6, 0.5],
                _ => [0.2, 0.3, 0.6],
            }
        })
        .collect();
    let restored = Arc::new(OnceLock::new());
    let (out, given) = (restored.clone(), face.clone());
    let job = jobs.submit(JobSpec::cpu("Restore faces"), move |ctx: &JobContext| {
        let _ = out.set(ai.face_restorer(ctx)?.restore(&given)?);
        Ok(serde_json::Value::Null)
    });
    let done = jobs.wait(job, Duration::from_secs(120)).unwrap();
    assert_eq!(done.state, JobState::Completed, "{:?}", done.error);
    let restored = restored.get().unwrap();
    assert_eq!(restored.len(), face.len());
    let mean =
        |v: &[f32], c: usize| v.iter().skip(c).step_by(3).sum::<f32>() / (v.len() / 3) as f32;
    for c in 0..3 {
        let (was, is) = (mean(&face, c), mean(restored, c));
        assert!((was - is).abs() < 0.1, "channel {c}: {was} became {is}");
    }
}
