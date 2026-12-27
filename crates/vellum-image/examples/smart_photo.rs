//! runs colourise, portrait blur, sky replacement and reading text on a photo with the
//! real models, saves what they make and prints how long each took. models download on
//! first use into the data folder. set `ORT_DYLIB_PATH` to an onnxruntime library.
//!
//! `cargo run --release -p vellum-image --example smart_photo -- <data folder>
//! <output folder> <photo> <tool>...`, where a tool is one of `colour`, `bold`,
//! `portrait`, `depth`, `sky:<sky picture>`, `read` or `latin`

#![allow(clippy::print_stdout)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use vellum_ai::{AiService, Colouriser, CutoutQuality, OcrLanguage};
use vellum_core::app::{AppPaths, AppServices};
use vellum_core::command::CommandRecord;
use vellum_core::jobs::{JobId, JobSnapshot};
use vellum_gpu::{ColorTransform, ViewHub};
use vellum_image::ai_select::AiTarget;
use vellum_image::document::ImageDocument;
use vellum_image::export::{ExportFormat, ExportOptions};
use vellum_image::repair::Repair;
use vellum_image::service::{DisplayFn, ImageService};
use vellum_media::MediaService;

struct Run {
    app: AppServices,
    images: ImageService,
    ai: AiService,
    out: PathBuf,
    id: String,
}

impl Run {
    fn wait(&self, job: JobId) -> Result<JobSnapshot, String> {
        let done = self
            .app
            .jobs
            .wait(job, Duration::from_secs(3 * 3600))
            .ok_or("the job did not finish")?;
        match done.error {
            Some(err) => Err(err),
            None => Ok(done),
        }
    }

    /// downloading is not part of the time
    fn fetch(&self, models: &[&str]) -> Result<(), String> {
        for model in models {
            if let vellum_ai::ModelReady::Downloading(job) =
                self.ai.ensure(model).map_err(|e| e.to_string())?
            {
                self.wait(job)?;
            }
        }
        Ok(())
    }

    fn save(&self, name: &str) -> Result<(), String> {
        let options = ExportOptions {
            format: ExportFormat::Jpeg,
            quality: 92,
            ..Default::default()
        };
        let start = Instant::now();
        let path = self.out.join(format!("{name}.jpg"));
        self.wait(self.images.export(&self.id, &path, options)?)?;
        println!("{name}: saved in {:.1} s", start.elapsed().as_secs_f32());
        Ok(())
    }

    fn undo(&self, steps: usize) -> Result<(), String> {
        for _ in 0..steps {
            self.app
                .documents
                .undo(&self.id)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn tool(&self, tool: &str) -> Result<(), String> {
        let (name, arg) = tool.split_once(':').unwrap_or((tool, ""));
        match name {
            "colour" | "bold" => {
                let which = if name == "bold" {
                    Colouriser::Bold
                } else {
                    Colouriser::Natural
                };
                self.fetch(&[which.model()])?;
                let start = Instant::now();
                self.wait(self.images.repair(&self.id, Repair::Colourise { which })?)?;
                println!("{name}: {:.1} s", start.elapsed().as_secs_f32());
                self.save(name)?;
                self.undo(1)
            }
            "portrait" => {
                self.fetch(&["depth-anything-v2-small"])?;
                let start = Instant::now();
                self.wait(self.images.portrait_blur(&self.id, None)?)?;
                println!("{name}: {:.1} s", start.elapsed().as_secs_f32());
                self.save(name)?;
                self.undo(1)
            }
            "depth" => {
                self.fetch(&["depth-anything-v2-small"])?;
                self.wait(self.images.portrait_blur(&self.id, None)?)?;
                let layer = self
                    .app
                    .documents
                    .read::<ImageDocument, _>(&self.id, |d| d.active)
                    .map_err(|e| e.to_string())?;
                let show = serde_json::json!({
                    "id": layer, "filter": 1, "params": { "view": { "type": "bool", "value": true } }
                });
                self.images
                    .execute(
                        &self.id,
                        &CommandRecord::new("image.smart.filter.set", show),
                    )
                    .map_err(|e| e.to_string())?;
                self.save(name)?;
                self.undo(2)
            }
            "sky" => {
                self.fetch(&["sam2.1-tiny"])?;
                let start = Instant::now();
                self.wait(
                    self.images
                        .select_ai(&self.id, AiTarget::Sky, CutoutQuality::Best)?,
                )?;
                println!("find the sky: {:.1} s", start.elapsed().as_secs_f32());
                let start = Instant::now();
                self.wait(self.images.replace_sky(&self.id, Path::new(arg))?)?;
                println!("replace it: {:.1} s", start.elapsed().as_secs_f32());
                self.save(name)?;
                self.undo(2)
            }
            "read" | "latin" => {
                let language = if name == "latin" {
                    OcrLanguage::Latin
                } else {
                    OcrLanguage::English
                };
                self.fetch(&["ppocr-v5-detect", language.model()])?;
                let start = Instant::now();
                let done = self.wait(self.images.read_text(&self.id, language)?)?;
                println!("{name}: {:.1} s", start.elapsed().as_secs_f32());
                let text = done
                    .result
                    .as_ref()
                    .and_then(|r| r.get("text"))
                    .and_then(|t| t.as_str())
                    .unwrap_or_default();
                println!("{text}");
                Ok(())
            }
            other => Err(format!("no tool is called {other}")),
        }
    }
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
    let engine = Arc::new(vellum_gpu::Engine::cpu_only());
    let hub = Arc::new(OnceLock::new());
    let _ = hub.set(ViewHub::new(engine));
    let display: DisplayFn =
        Arc::new(|w| ColorTransform::between(w.space(), vellum_gpu::ColorSpace::SRGB));
    let images = ImageService::start(&app, &media, hub, display);
    let ai = AiService::start(&app);
    println!("running on {:?}", ai.status().active);
    images.set_object_picker(Arc::new(ai.clone()));
    images.set_photo_repair(Arc::new(ai.clone()));
    images.set_depth_finder(Arc::new(ai.clone()));
    images.set_text_reader(Arc::new(ai.clone()));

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

    let run = Run {
        app,
        images,
        ai,
        out,
        id,
    };
    for tool in tools {
        if let Err(err) = run.tool(tool) {
            println!("{tool}: {err}");
        }
    }
    Ok(())
}
