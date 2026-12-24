//! finds the faces in a photo with the real models, draws the 68 points, then saves the
//! photo with each face aware liquify slider pushed. models download on first use into the
//! data folder. set `ORT_DYLIB_PATH` to an onnxruntime library.
//!
//! `cargo run --release -p vellum-image --example face_liquify -- <data folder>
//! <output folder> <photo>`

#![allow(clippy::print_stdout)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use vellum_ai::AiService;
use vellum_ai::{CropAt, Face, FaceFinder};
use vellum_core::app::{AppPaths, AppServices};
use vellum_core::jobs::{JobContext, JobError};
use vellum_gpu::{ColorTransform, ViewHub};
use vellum_image::document::ImageDocument;
use vellum_image::face::FaceShape;
use vellum_image::service::{DisplayFn, ImageService};
use vellum_media::MediaService;

/// the real finder, keeping what it found so the points can be drawn
struct Kept {
    ai: AiService,
    faces: std::sync::Mutex<Vec<Face>>,
}

impl FaceFinder for Kept {
    fn find_faces(
        &self,
        size: (u32, u32),
        crop: CropAt,
        most: usize,
        ctx: &JobContext,
    ) -> Result<Vec<Face>, JobError> {
        let faces = self.ai.find_faces(size, crop, most, ctx)?;
        if let Ok(mut kept) = self.faces.lock() {
            kept.clone_from(&faces);
        }
        Ok(faces)
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [data, out, photo] = args.as_slice() else {
        return Err("give a data folder, an output folder and a photo".into());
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
    let kept = Arc::new(Kept {
        ai: AiService::start(&app),
        faces: std::sync::Mutex::default(),
    });
    images.set_face_finder(kept.clone());

    let opened = app.open_files(&[PathBuf::from(photo)], None, "main");
    let id = opened
        .opened
        .first()
        .ok_or("the photo did not open")?
        .id
        .clone();
    while app
        .documents
        .read::<ImageDocument, _>(&id, |d| d.loading.is_some())
        .map_err(|e| e.to_string())?
    {
        std::thread::sleep(Duration::from_millis(20));
    }
    images.open_view(&id)?;

    let save = |name: &str| -> Result<(), String> {
        let job = images.export(&id, &out.join(name), Default::default())?;
        app.jobs
            .wait(job, Duration::from_secs(60))
            .map(|_| ())
            .ok_or("export".into())
    };
    images.warp_begin(&id, None, None)?;
    let start = Instant::now();
    let job = images.find_faces(&id)?;
    let done = app
        .jobs
        .wait(job, Duration::from_secs(900))
        .ok_or("the job did not finish")?;
    if let Some(err) = done.error {
        return Err(err);
    }
    let faces = kept.faces.lock().map_err(|e| e.to_string())?.clone();
    println!(
        "{} faces in {:.1} s",
        faces.len(),
        start.elapsed().as_secs_f32()
    );
    images.warp_end(&id, false, "")?;

    let mut img = image::open(photo).map_err(|e| e.to_string())?.to_rgb8();
    for face in &faces {
        println!("score {:.2}, box {:?}", face.score, face.rect);
        for (i, p) in face.points.iter().enumerate() {
            let colour = if i < 17 { [255, 255, 0] } else { [0, 255, 0] };
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (x, y) = (p[0] as i64 + dx, p[1] as i64 + dy);
                if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
                    img.put_pixel(x as u32, y as u32, image::Rgb(colour));
                }
            }
        }
    }
    img.save(out.join("points.png"))
        .map_err(|e| e.to_string())?;

    let full = |set: fn(&mut FaceShape)| {
        let mut shape = FaceShape::default();
        set(&mut shape);
        shape
    };
    let shapes: [(&str, FaceShape); 5] = [
        ("eyes", full(|s| s.eye_size = 1.0)),
        ("nose", full(|s| s.nose_width = -1.0)),
        ("smile", full(|s| s.smile = 1.0)),
        ("narrow", full(|s| (s.face_width, s.jaw) = (-1.0, -1.0))),
        ("chin", full(|s| (s.chin, s.forehead) = (1.0, 1.0))),
    ];
    for (name, shape) in shapes {
        images.warp_begin(&id, None, None)?;
        let job = images.find_faces(&id)?;
        app.jobs.wait(job, Duration::from_secs(900)).ok_or("find")?;
        images.face_shape(&id, &vec![shape; faces.len()])?;
        images.warp_end(&id, true, "Liquify")?;
        save(&format!("{name}.png"))?;
        app.documents.undo(&id).map_err(|e| e.to_string())?;
    }
    Ok(())
}
