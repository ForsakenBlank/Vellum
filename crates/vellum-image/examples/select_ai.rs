//! runs select subject and select sky on photos with the real models, times them, and
//! writes each selection as a red tint over the photo. models download on first use into
//! the data folder. set `ORT_DYLIB_PATH` to an onnxruntime library.
//!
//! `cargo run --release -p vellum-image --example select_ai -- <data folder>
//! <output folder> <subject|sky> <photo ...>`

#![allow(clippy::print_stdout)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use vellum_ai::{AiService, CutoutQuality};
use vellum_core::app::{AppPaths, AppServices};
use vellum_gpu::{ColorTransform, ViewHub};
use vellum_image::ai_select::AiTarget;
use vellum_image::document::ImageDocument;
use vellum_image::service::{DisplayFn, ImageService};
use vellum_media::MediaService;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [data, out, target, photos @ ..] = args.as_slice() else {
        return Err("give a data folder, an output folder, subject or sky, and photos".into());
    };
    let target = match target.as_str() {
        "subject" => AiTarget::Subject,
        "sky" => AiTarget::Sky,
        other => return Err(format!("{other} is not subject or sky")),
    };
    let out = PathBuf::from(out);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let app = AppServices::start(AppPaths {
        config_dir: Path::new(data).join("config"),
        data_dir: PathBuf::from(data),
    })
    .map_err(|e| e.to_string())?;
    let media = MediaService::start(&app, &Path::new(data).join("cache"));
    let hub = Arc::new(OnceLock::new());
    let _ = hub.set(ViewHub::new(Arc::new(vellum_gpu::Engine::cpu_only())));
    let display: DisplayFn =
        Arc::new(|w| ColorTransform::between(w.space(), vellum_gpu::ColorSpace::SRGB));
    let images = ImageService::start(&app, &media, hub, display);
    let ai = AiService::start(&app);
    images.set_subject_finder(Arc::new(ai.clone()));
    images.set_object_picker(Arc::new(ai));

    for photo in photos {
        let photo = Path::new(photo);
        let info = app.open_files(&[photo.to_path_buf()], None, "main");
        let doc = info.opened.first().ok_or("the photo did not open")?;
        let id = doc.id.clone();
        while app
            .documents
            .read::<ImageDocument, _>(&id, |d| d.loading.is_some())
            .map_err(|e| e.to_string())?
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        let start = Instant::now();
        let job = images.select_ai(&id, target, CutoutQuality::Fast)?;
        let done = app
            .jobs
            .wait(job, Duration::from_secs(1800))
            .ok_or("the job did not finish")?;
        let name = photo.file_stem().unwrap_or_default().to_string_lossy();
        if let Some(err) = done.error {
            println!("{name}: {err}");
            continue;
        }
        let mut img = image::open(photo).map_err(|e| e.to_string())?.to_rgb8();
        let share = app
            .documents
            .read::<ImageDocument, _>(&id, |d| {
                let mut sum = 0.0;
                for (x, y, px) in img.enumerate_pixels_mut() {
                    let a = d.selected(x as i32, y as i32);
                    sum += a;
                    let tint = [255.0, 0.0, 0.0];
                    for k in 0..3 {
                        px[k] = (f32::from(px[k]) * (1.0 - 0.6 * a) + tint[k] * 0.6 * a) as u8;
                    }
                }
                sum / (d.width * d.height) as f32
            })
            .map_err(|e| e.to_string())?;
        println!(
            "{name}: {:.1} s, {:.0}% selected",
            start.elapsed().as_secs_f32(),
            share * 100.0
        );
        let kind = if target == AiTarget::Sky {
            "sky"
        } else {
            "subject"
        };
        img.save(out.join(format!("{name}-{kind}.png")))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
