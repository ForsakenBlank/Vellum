//! runs the photo repair tools on a photo with the real models, saves what they make and
//! prints how long each took. models download on first use into the data folder. set
//! `ORT_DYLIB_PATH` to an onnxruntime library.
//!
//! `cargo run --release -p vellum-image --example repair_photo -- <data folder>
//! <output folder> <photo> <tool>...`, where a tool is one of `faces`, `noise`,
//! `upscale2`, `upscale4`, `best2`, `best4`, or `remove:size:x,y:x,y...` for a brush
//! stroke through those points

#![allow(clippy::print_stdout)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use vellum_ai::{AiService, UpscaleModel};
use vellum_core::app::{AppPaths, AppServices};
use vellum_gpu::{ColorTransform, ViewHub};
use vellum_image::document::ImageDocument;
use vellum_image::export::{ExportFormat, ExportOptions};
use vellum_image::removal::RemoveMark;
use vellum_image::repair::Repair;
use vellum_image::service::{DisplayFn, ImageService};
use vellum_media::MediaService;

fn mark(tool: &str) -> Option<RemoveMark> {
    let mut parts = tool.strip_prefix("remove:")?.split(':');
    let size = parts.next()?.parse().ok()?;
    let points = parts
        .map(|p| {
            let (x, y) = p.split_once(',')?;
            Some([x.parse().ok()?, y.parse().ok()?])
        })
        .collect::<Option<Vec<_>>>()?;
    Some(RemoveMark { points, size })
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [data, out, photo, tools @ ..] = args.as_slice() else {
        return Err("give a data folder, an output folder, a photo and tools".into());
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
    println!("running on {:?}", ai.status().active);
    images.set_face_finder(Arc::new(ai.clone()));
    images.set_photo_repair(Arc::new(ai.clone()));

    let opened = app.open_files(&[PathBuf::from(photo)], None, "main");
    let id = opened
        .opened
        .first()
        .ok_or("the photo did not open")?
        .id
        .clone();
    let read = || {
        app.documents
            .read::<ImageDocument, _>(&id, |d| (d.loading.is_some(), d.width, d.height))
            .map_err(|e| e.to_string())
    };
    while read()?.0 {
        std::thread::sleep(Duration::from_millis(20));
    }
    let (_, w, h) = read()?;
    println!("{w} by {h}");

    for tool in tools {
        let wanted: &[&str] = match tool.as_str() {
            "faces" => &["yunet", "2dfan4", "gfpgan-1.4"],
            "noise" | "upscale2" | "upscale4" => &["real-esrgan-general"],
            "best2" | "best4" => &["real-esrgan-x4plus"],
            _ => &["lama"],
        };
        // the download is not part of the time
        for model in wanted {
            if let vellum_ai::ModelReady::Downloading(job) =
                ai.ensure(model).map_err(|e| e.to_string())?
            {
                app.jobs.wait(job, Duration::from_secs(900));
            }
        }
        let start = Instant::now();
        let job = match tool.as_str() {
            "faces" => images.repair(&id, Repair::RestoreFaces)?,
            "noise" => images.repair(&id, Repair::ReduceNoise)?,
            "upscale2" => images.upscale(&id, 2, UpscaleModel::Fast)?,
            "upscale4" => images.upscale(&id, 4, UpscaleModel::Fast)?,
            "best2" => images.upscale(&id, 2, UpscaleModel::Best)?,
            "best4" => images.upscale(&id, 4, UpscaleModel::Best)?,
            other => {
                let mark = mark(other).ok_or_else(|| format!("no tool is called {other}"))?;
                images.repair(&id, Repair::RemoveObject { marks: vec![mark] })?
            }
        };
        let done = app
            .jobs
            .wait(job, Duration::from_secs(3 * 3600))
            .ok_or("the job did not finish")?;
        let took = start.elapsed().as_secs_f32();
        if let Some(err) = done.error {
            println!("{tool}: {err}");
            continue;
        }
        println!("{tool}: {took:.1} s");
        let name = tool.split(':').next().unwrap_or(tool);
        let options = ExportOptions {
            format: ExportFormat::Jpeg,
            quality: 95,
            ..Default::default()
        };
        let job = images.export(&id, &out.join(format!("{name}.jpg")), options)?;
        app.jobs.wait(job, Duration::from_secs(900));
        app.documents.undo(&id).map_err(|e| e.to_string())?;
    }
    Ok(())
}
