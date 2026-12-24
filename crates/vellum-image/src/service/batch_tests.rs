use std::sync::{Arc, OnceLock};
use std::time::Duration;

use vellum_ai::{DrawAt, Matte};
use vellum_core::app::{AppPaths, AppServices};
use vellum_core::command::CommandRecord;
use vellum_core::jobs::JobSnapshot;
use vellum_gpu::{ColorTransform, ViewHub};
use vellum_media::MediaService;

use super::*;
use crate::service::DisplayFn;

/// answers like a model that calls bright pixels the subject
struct Bright;

impl SubjectFinder for Bright {
    fn find_subject(
        &self,
        draw: DrawAt,
        _: CutoutQuality,
        _: &JobContext,
    ) -> Result<Matte, JobError> {
        let (width, height) = (32, 32);
        let data = draw(width, height)
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| f32::from(u8::from(p[0] > 0.5)))
            .collect();
        Ok(Matte {
            width,
            height,
            data,
        })
    }
}

struct Desk {
    dir: tempfile::TempDir,
    app: AppServices,
    images: ImageService,
}

fn desk() -> Desk {
    let dir = tempfile::tempdir().unwrap();
    let app = AppServices::start(AppPaths {
        config_dir: dir.path().join("config"),
        data_dir: dir.path().join("data"),
    })
    .unwrap();
    let media = MediaService::start(&app, &dir.path().join("cache"));
    let hub = Arc::new(OnceLock::new());
    let _ = hub.set(ViewHub::new(Arc::new(vellum_gpu::Engine::cpu_only())));
    let display: DisplayFn =
        Arc::new(|w| ColorTransform::between(w.space(), vellum_gpu::ColorSpace::SRGB));
    let images = ImageService::start(&app, &media, hub, display);
    images.set_subject_finder(Arc::new(Bright));
    Desk { dir, app, images }
}

impl Desk {
    /// a photo with a white square in the middle, or all black
    fn photo(&self, name: &str, square: bool) -> String {
        let path = self.dir.path().join(name);
        image::RgbImage::from_fn(96, 96, |x, y| {
            let inside = square && (24..72).contains(&x) && (24..72).contains(&y);
            image::Rgb([if inside { 255 } else { 0 }; 3])
        })
        .save(&path)
        .unwrap();
        path.display().to_string()
    }

    fn batch(&self, files: &[String], options: serde_json::Value) -> String {
        let paths: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        let opened = self
            .app
            .open_files(&paths, Some(REMOVE_BACKGROUND_TOOL), "main");
        let id = opened.opened[0].id.clone();
        let set = CommandRecord::new("tool.set_options", serde_json::json!({ "patch": options }));
        self.app.documents.execute(&id, &set).unwrap();
        id
    }

    fn run(&self, id: &str) -> Vec<JobSnapshot> {
        self.images
            .run_batch_cutout(id)
            .unwrap()
            .into_iter()
            .map(|job| self.app.jobs.wait(job, Duration::from_secs(60)).unwrap())
            .collect()
    }
}

fn result(job: &JobSnapshot) -> ToolResult {
    assert_eq!(job.state, JobState::Completed, "{:?}", job.error);
    serde_json::from_value(job.result.clone().unwrap()).unwrap()
}

#[test]
fn every_file_gets_its_own_job_and_result() {
    let d = desk();
    let files = [d.photo("cup.png", true), d.photo("night.png", false)];
    let id = d.batch(&files, serde_json::json!({}));
    let jobs = d.run(&id);
    assert_eq!(jobs.len(), 2);
    assert_eq!(jobs[0].subject.as_deref(), Some(files[0].as_str()));

    let cup = result(&jobs[0]);
    assert!(cup.path.ends_with("cup (cutout).png"), "{}", cup.path);
    let out = image::open(&cup.path).unwrap().to_rgba8();
    assert_eq!(out.get_pixel(48, 48).0[3], 255);
    assert_eq!(out.get_pixel(4, 4).0[3], 0);
    assert!(cup.editable.is_some());

    // one file failing leaves the others be
    assert_eq!(jobs[1].state, JobState::Failed);
    assert!(jobs[1].error.as_deref().unwrap().contains("by hand"));

    // running again never writes over the first result
    let again = result(&d.run(&id)[0]);
    assert!(again.path.ends_with("cup (cutout 2).png"), "{}", again.path);
}

#[test]
fn the_background_and_format_options_are_used() {
    let d = desk();
    let files = [d.photo("cup.png", true)];
    let id = d.batch(
        &files,
        serde_json::json!({
            "background": { "type": "color", "color": [1.0, 0.0, 0.0, 1.0] },
            "format": "jpeg",
        }),
    );
    let done = result(&d.run(&id)[0]);
    let out = image::open(&done.path).unwrap().to_rgb8();
    assert!(done.path.ends_with(".jpg"));
    let corner = out.get_pixel(4, 4).0;
    assert!(corner[0] > 240 && corner[1] < 20, "{corner:?}");
    assert!(out.get_pixel(48, 48).0[1] > 240);
}

#[test]
fn a_missing_background_picture_is_refused_before_anything_runs() {
    let d = desk();
    let files = [d.photo("cup.png", true)];
    let id = d.batch(
        &files,
        serde_json::json!({ "background": { "type": "picture", "path": "" } }),
    );
    assert!(d.images.run_batch_cutout(&id).unwrap_err().contains("Pick"));
}

#[test]
fn a_result_opens_with_its_mask_and_saving_writes_it_again() {
    let d = desk();
    let files = [d.photo("cup.png", true)];
    let id = d.batch(&files, serde_json::json!({}));
    let jobs = d.run(&id);
    let done = result(&jobs[0]);

    let info = d.images.open_batch_result(jobs[0].id, "main").unwrap();
    assert_eq!(info.title, "cup cutout");
    let has_cutout = d
        .images
        .read(&info.id, |doc| {
            doc.layers[0]
                .mask
                .as_ref()
                .is_some_and(|m| m.cutout.is_some())
        })
        .unwrap();
    assert!(has_cutout, "the mask can still be refined");
    // asking again shows the same tab
    let again = d.images.open_batch_result(jobs[0].id, "main").unwrap();
    assert_eq!(again.id, info.id);

    // throw the whole mask away and save: the result shows everything again
    let off = CommandRecord::new(
        "image.mask.remove",
        serde_json::json!({ "id": null, "apply": false }),
    );
    d.images.execute(&info.id, &off).unwrap();
    assert_eq!(d.images.save(&info.id).unwrap(), SaveOutcome::Started);
    let saved = d
        .app
        .jobs
        .list()
        .into_iter()
        .find(|j| j.title.starts_with("Update "))
        .unwrap();
    d.app.jobs.wait(saved.id, Duration::from_secs(60)).unwrap();
    let out = image::open(&done.path).unwrap().to_rgba8();
    assert_eq!(out.get_pixel(4, 4).0[3], 255);
}

#[test]
fn a_fix_is_saved_with_the_batch_settings() {
    let d = desk();
    let files = [d.photo("cup.png", true)];
    let id = d.batch(
        &files,
        serde_json::json!({ "format": "jpeg", "quality": 37 }),
    );
    let jobs = d.run(&id);
    result(&jobs[0]);
    let info = d.images.open_batch_result(jobs[0].id, "main").unwrap();
    let link = d.images.inner.fixes.lock().get(&info.id).cloned().unwrap();
    assert_eq!(link.options.format, ExportFormat::Jpeg);
    assert_eq!(link.options.quality, 37);
}
