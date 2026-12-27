use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use vellum_ai::repair::FACE_POINTS;
use vellum_ai::tiles::{TilePlan, run_rows};
use vellum_ai::{AiError, Chroma, Colouriser, CropAt, DrawAt, Face, FaceRestorer, HoleFiller};
use vellum_core::app::{AppPaths, AppServices};
use vellum_core::command::CommandRecord;
use vellum_core::jobs::{JobSnapshot, JobState};
use vellum_export::ToolResult;
use vellum_gpu::{ColorTransform, ViewHub};
use vellum_media::MediaService;

use super::*;
use crate::service::upscale::UPSCALE_TOOL;
use crate::service::{DisplayFn, NewImage};

/// models that need no files: holes become green, faces turn white, and pictures grow by
/// repeating pixels, half as bright when they are only cleaned up
#[derive(Default)]
struct Fake {
    tiles: AtomicUsize,
    /// works until it is cancelled
    hold: AtomicBool,
}

struct Green;

impl HoleFiller for Green {
    fn fill(&mut self, picture: &[f32], hole: &[f32]) -> Result<Vec<f32>, JobError> {
        let px = picture.as_chunks::<3>().0.iter().zip(hole);
        Ok(px
            .flat_map(|(p, m)| if *m > 0.0 { [0.0, 1.0, 0.0] } else { *p })
            .collect())
    }
}

struct Checked;

impl FaceRestorer for Checked {
    fn restore(&mut self, face: &[f32]) -> Result<Vec<f32>, JobError> {
        // fine stripes, which the tone matching leaves alone
        Ok(face
            .iter()
            .enumerate()
            .map(|(i, v)| {
                v + if (i / 3) % 512 / 32 % 2 == 0 {
                    0.2
                } else {
                    -0.2
                }
            })
            .collect())
    }
}

impl PhotoRepair for Fake {
    fn hole_filler<'a>(&'a self, _: &'a JobContext) -> Result<Box<dyn HoleFiller + 'a>, JobError> {
        Ok(Box::new(Green))
    }

    fn face_restorer<'a>(
        &'a self,
        _: &'a JobContext,
    ) -> Result<Box<dyn FaceRestorer + 'a>, JobError> {
        Ok(Box::new(Checked))
    }

    fn colourise(&self, _: Colouriser, draw: DrawAt, _: &JobContext) -> Result<Chroma, JobError> {
        draw(8, 8);
        // everything is a warm orange
        Ok(Chroma {
            width: 1,
            height: 1,
            ab: vec![[30.0, 45.0]],
        })
    }

    fn enlarge(
        &self,
        _: UpscaleModel,
        picture: Enlarge,
        [from, to]: [f32; 2],
        ctx: &JobContext,
    ) -> Result<(), JobError> {
        let plan = TilePlan::new(picture.width, picture.height, 64, 16)?;
        let by = picture.by as usize;
        run_rows(
            &plan,
            3,
            picture.by,
            |t| {
                while self.hold.load(Ordering::SeqCst) {
                    if ctx.is_cancelled() {
                        return Err(AiError::Cancelled);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                let Some(px) = (picture.cut)(t) else {
                    return Ok(None);
                };
                self.tiles.fetch_add(1, Ordering::SeqCst);
                let w = t.width as usize;
                let dim = if by == 1 { 0.5 } else { 1.0 };
                Ok(Some(
                    (0..t.height as usize * by)
                        .flat_map(|y| (0..w * by).map(move |x| (y / by * w + x / by) * 3))
                        .flat_map(|i| [px[i] * dim, px[i + 1] * dim, px[i + 2] * dim])
                        .collect(),
                ))
            },
            |done, all| {
                ctx.set_progress(from + (to - from) * done as f32 / all as f32);
                ctx.checkpoint().is_ok()
            },
            picture.rows,
        )?;
        Ok(())
    }
}

/// a face in the middle of any picture that is not black, half the model's size
struct OneFace;

impl FaceFinder for OneFace {
    fn find_faces(
        &self,
        (w, h): (u32, u32),
        crop: CropAt,
        _: usize,
        _: &JobContext,
    ) -> Result<Vec<Face>, JobError> {
        let seen = crop([0.0, 0.0, w as f32, h as f32], 4, 4);
        if seen.iter().all(|v| *v < 0.1) {
            return Ok(Vec::new());
        }
        let mut points = vec![FACE_POINTS[2]; 68];
        points[36..42].fill(FACE_POINTS[0]);
        points[42..48].fill(FACE_POINTS[1]);
        points[48] = FACE_POINTS[3];
        points[54] = FACE_POINTS[4];
        for p in &mut points {
            *p = [p[0] / 2.0, p[1] / 2.0];
        }
        Ok(vec![Face {
            rect: [50.0, 50.0, 150.0, 170.0],
            score: 0.9,
            points,
        }])
    }
}

struct Desk {
    dir: tempfile::TempDir,
    app: AppServices,
    images: ImageService,
    models: Arc<Fake>,
    id: String,
}

fn desk(color: [f32; 4], depth: Depth) -> Desk {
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
    let models = Arc::new(Fake::default());
    images.set_photo_repair(models.clone());
    images.set_face_finder(Arc::new(OneFace));
    let id = images
        .new_document(
            &NewImage {
                title: None,
                width: 300,
                height: 260,
                depth,
                background: Some(color),
            },
            "main",
        )
        .unwrap()
        .id;
    Desk {
        dir,
        app,
        images,
        models,
        id,
    }
}

impl Desk {
    fn run(&self, kind: &str, params: serde_json::Value) {
        self.images
            .execute(&self.id, &CommandRecord::new(kind, params))
            .unwrap();
    }

    fn select(&self, [x, y, w, h]: [u32; 4]) {
        let shape = serde_json::json!({ "type": "rect", "x": x, "y": y, "w": w, "h": h });
        self.run("image.select.shape", serde_json::json!({ "shape": shape }));
    }

    fn fill(&self, area: [u32; 4], color: [f32; 3]) {
        self.select(area);
        self.run("image.paint.fill", serde_json::json!({ "color": color }));
        self.run("image.select.op", serde_json::json!({ "op": "none" }));
    }

    fn wait(&self, job: JobId) -> JobSnapshot {
        self.app.jobs.wait(job, Duration::from_secs(60)).unwrap()
    }

    fn repair(&self, repair: Repair) -> JobSnapshot {
        self.wait(self.images.repair(&self.id, repair).unwrap())
    }

    fn doc(&self) -> ImageDocument {
        self.images.read(&self.id, ImageDocument::clone).unwrap()
    }

    /// what shows at a pixel
    fn shown(&self, x: i32, y: i32) -> [f32; 4] {
        seen_in(&self.doc(), IRect::new(x, y, 1, 1))
            .unwrap()
            .get(x, y)
    }
}

fn close(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.02)
}

const GREY: [f32; 4] = [0.5, 0.5, 0.5, 1.0];

#[test]
fn painting_over_something_removes_it_on_a_new_layer() {
    for depth in [Depth::U8, Depth::U16, Depth::F32] {
        let d = desk(GREY, depth);
        let before = d.shown(20, 20);
        d.fill([100, 100, 20, 20], [0.9, 0.1, 0.1]);
        let mark = removal::RemoveMark {
            points: vec![[110.0, 105.0], [110.0, 115.0]],
            size: 34.0,
        };
        let done = d.repair(Repair::RemoveObject { marks: vec![mark] });
        assert_eq!(done.state, JobState::Completed, "{:?}", done.error);
        assert!(close(d.shown(110, 110), [0.0, 1.0, 0.0, 1.0]), "{depth:?}");
        assert!(close(d.shown(20, 20), before));
        let doc = d.doc();
        assert_eq!(doc.layers.len(), 2);
        assert_eq!(doc.layers[1].name, "Removed object 1");
        assert_eq!(doc.active, Some(doc.layers[1].id));
        // the photo under it is as it was, and one undo takes the repair away
        assert!(d.app.documents.undo(&d.id).unwrap());
        assert_eq!(d.doc().layers.len(), 1);
        assert!(d.shown(110, 110)[0] > 0.8);
    }
}

#[test]
fn the_selection_says_what_goes_when_nothing_is_painted() {
    let d = desk(GREY, Depth::U8);
    let err = d
        .images
        .repair(&d.id, Repair::RemoveObject { marks: vec![] })
        .unwrap_err();
    assert!(err.contains("select it"), "{err}");
    d.select([200, 30, 40, 40]);
    let done = d.repair(Repair::RemoveObject { marks: vec![] });
    assert_eq!(done.state, JobState::Completed, "{:?}", done.error);
    assert!(close(d.shown(220, 50), [0.0, 1.0, 0.0, 1.0]));
    assert!(close(d.shown(100, 100), GREY));
}

#[test]
fn an_empty_place_has_nothing_to_remove() {
    let d = desk([0.0; 4], Depth::U8);
    d.select([20, 20, 40, 40]);
    let done = d.repair(Repair::RemoveObject { marks: vec![] });
    assert_eq!(done.state, JobState::Failed);
    assert!(done.error.unwrap().contains("nothing there"));
}

#[test]
fn faces_are_redrawn_on_a_new_layer_and_only_there() {
    let d = desk(GREY, Depth::U8);
    let done = d.repair(Repair::RestoreFaces);
    assert_eq!(done.state, JobState::Completed, "{:?}", done.error);
    let doc = d.doc();
    let layer = &doc.layers[1];
    assert_eq!(layer.name, "Restored faces 1");
    let raster = layer.raster().unwrap();
    assert_eq!(raster.get(128, 145, 3), 1.0, "solid on the face");
    assert_eq!(raster.get(5, 5, 3), 0.0);
    // stripes 16 pixels wide where the face is
    let (a, b) = (d.shown(136, 145)[0], d.shown(120, 145)[0]);
    assert!((a - b).abs() > 0.2, "{a} {b}");

    // a selection picks which faces
    d.app.documents.undo(&d.id).unwrap();
    d.select([250, 200, 40, 40]);
    let done = d.repair(Repair::RestoreFaces);
    assert!(done.error.unwrap().contains("selection"));
    let dark = desk([0.0, 0.0, 0.0, 1.0], Depth::U8);
    let done = dark.repair(Repair::RestoreFaces);
    assert!(done.error.unwrap().contains("No face"));
}

#[test]
fn noise_goes_inside_the_selection_only() {
    let d = desk(GREY, Depth::U8);
    d.select([10, 10, 40, 40]);
    let done = d.repair(Repair::ReduceNoise);
    assert_eq!(done.state, JobState::Completed, "{:?}", done.error);
    assert_eq!(d.models.tiles.load(Ordering::SeqCst), 1);
    // the stand in halves what it cleans, and the layer shows most of that
    let c = d.shown(30, 30)[0];
    assert!((c - (0.5 * 0.2 + 0.25 * 0.8)).abs() < 0.02, "{c}");
    assert!(close(d.shown(100, 100), GREY));
}

#[test]
fn upscaling_grows_everything_in_one_step() {
    let d = desk(GREY, Depth::U8);
    d.fill([100, 60, 50, 30], [0.9, 0.1, 0.1]);
    // a second layer that is partly see through, and a mask on it
    d.run("image.layer.add", serde_json::json!({}));
    d.fill([200, 200, 20, 20], [0.1, 0.1, 0.9]);
    d.select([200, 200, 10, 20]);
    d.run("image.mask.add", serde_json::json!({}));
    let job = d.images.upscale(&d.id, 2, UpscaleModel::Fast).unwrap();
    let done = d.wait(job);
    assert_eq!(done.state, JobState::Completed, "{:?}", done.error);
    let doc = d.doc();
    assert_eq!((doc.width, doc.height), (600, 520));
    assert_eq!(doc.layers.len(), 2);
    assert!(close(d.shown(250, 150), [0.9, 0.1, 0.1, 1.0]));
    assert!(close(d.shown(198, 150), GREY));
    assert!(
        close(d.shown(410, 420), [0.1, 0.1, 0.9, 1.0]),
        "in the mask"
    );
    assert!(close(d.shown(432, 420), GREY), "outside the mask");
    assert!(d.app.documents.undo(&d.id).unwrap());
    let doc = d.doc();
    assert_eq!((doc.width, doc.height), (300, 260));
    assert!(close(d.shown(125, 75), [0.9, 0.1, 0.1, 1.0]));
}

#[test]
fn brighter_than_white_survives_upscaling() {
    let d = desk([0.5, 0.5, 4.0, 1.0], Depth::F32);
    let job = d.images.upscale(&d.id, 2, UpscaleModel::Fast).unwrap();
    assert_eq!(d.wait(job).state, JobState::Completed);
    let doc = d.doc();
    let r = doc.layers[0].raster().unwrap();
    let was = r.get(300, 260, 2);
    assert!((was - 4.0).abs() < 0.05, "{was}");
}

#[test]
fn a_cancel_leaves_the_picture_alone_and_so_does_a_change() {
    let d = desk(GREY, Depth::U8);
    d.models.hold.store(true, Ordering::SeqCst);
    let job = d.images.upscale(&d.id, 2, UpscaleModel::Fast).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    d.app.jobs.cancel(job).unwrap();
    assert_eq!(d.wait(job).state, JobState::Cancelled);
    assert_eq!(d.doc().width, 300);

    let job = d.images.upscale(&d.id, 2, UpscaleModel::Fast).unwrap();
    d.fill([0, 0, 30, 30], [0.0, 0.0, 0.0]);
    d.models.hold.store(false, Ordering::SeqCst);
    let done = d.wait(job);
    assert_eq!(done.state, JobState::Failed);
    assert!(done.error.unwrap().contains("changed"));
    assert_eq!(d.doc().width, 300);
}

#[test]
fn a_batch_upscales_each_file_beside_it() {
    let d = desk(GREY, Depth::U8);
    let file = |name: &str| {
        let path = d.dir.path().join(name);
        image::RgbImage::from_pixel(50, 40, image::Rgb([200, 100, 50]))
            .save(&path)
            .unwrap();
        path
    };
    let paths: Vec<PathBuf> = vec![file("cat.jpg"), file("dog.png")];
    let opened = d.app.open_files(&paths, Some(UPSCALE_TOOL), "main");
    let id = opened.opened[0].id.clone();
    let set = CommandRecord::new(
        "tool.set_options",
        serde_json::json!({ "patch": { "by": 4 } }),
    );
    d.app.documents.execute(&id, &set).unwrap();
    let results: Vec<ToolResult> = d
        .images
        .run_batch_upscale(&id)
        .unwrap()
        .into_iter()
        .map(|job| {
            let done = d.wait(job);
            assert_eq!(done.state, JobState::Completed, "{:?}", done.error);
            serde_json::from_value(done.result.unwrap()).unwrap()
        })
        .collect();
    assert!(
        results[0].path.ends_with("cat (4x).jpg"),
        "{}",
        results[0].path
    );
    assert!(
        results[1].path.ends_with("dog (4x).png"),
        "{}",
        results[1].path
    );
    for r in results {
        let out = image::open(&r.path).unwrap().to_rgb8();
        assert_eq!(out.dimensions(), (200, 160));
        assert!(out.get_pixel(100, 80).0[0].abs_diff(200) < 6);
    }
}

#[test]
fn colour_goes_on_a_layer_that_only_tints() {
    for depth in [Depth::U8, Depth::F32] {
        let d = desk(GREY, depth);
        let before = d.shown(20, 20);
        let done = d.repair(Repair::Colourise {
            which: Colouriser::Natural,
        });
        assert_eq!(done.state, JobState::Completed, "{:?}", done.error);
        let doc = d.doc();
        let layer = &doc.layers[1];
        assert_eq!(layer.name, "Colour 1");
        assert_eq!(layer.blend, vellum_gpu::BlendMode::Color);
        let [r, g, b, a] = d.shown(20, 20);
        assert!(r > g && g > b && a > 0.99, "{r} {g} {b}");
        // the photo itself is still grey, and one undo takes the colour away
        assert!(d.app.documents.undo(&d.id).unwrap());
        assert!(close(d.shown(20, 20), before));
    }
}

#[test]
fn only_the_selection_is_coloured() {
    let d = desk(GREY, Depth::U8);
    d.select([0, 0, 40, 40]);
    let done = d.repair(Repair::Colourise {
        which: Colouriser::Bold,
    });
    assert_eq!(done.state, JobState::Completed, "{:?}", done.error);
    assert!(d.shown(20, 20)[0] > d.shown(20, 20)[2] + 0.1);
    assert!(close(d.shown(100, 100), GREY));
}
