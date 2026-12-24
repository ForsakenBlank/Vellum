//! face aware liquify: finding the faces of the layer liquify is open on, as a job, and
//! reshaping them as the sliders move.

use std::sync::Arc;

use vellum_ai::{Face, FaceFinder};
use vellum_core::jobs::{JobContext, JobError, JobId, JobSpec};
use vellum_gpu::IRect;

use super::ImageService;
use crate::cutout::{self, content_stamp};
use crate::document::ImageDocument;
use crate::face::{self, FaceShape};
use crate::selection::ColorBuf;

/// nobody reshapes more faces than this at once
const MOST_FACES: usize = 8;

const NOT_OPEN: &str = "Liquify is not open.";

/// the faces of one layer's pixels, in document pixels
#[derive(Clone)]
pub(super) struct FoundFaces {
    stamp: u64,
    faces: Arc<Vec<Face>>,
}

/// part of a picture, `area` in its own pixels from its top left, at `w` by `h`. each
/// pixel averages the ones it covers, and see through parts look white.
fn draw_area(pic: &ColorBuf, area: [f32; 4], w: u32, h: u32) -> Vec<f32> {
    let [left, top, width, height] = area;
    let (kx, ky) = (width / w as f32, height / h as f32);
    let (nx, ny) = (
        (kx.ceil() as u32).clamp(1, 8),
        (ky.ceil() as u32).clamp(1, 8),
    );
    let pixel = |x: i32, y: i32| -> [f32; 3] {
        let (x, y) = (pic.rect.x + x, pic.rect.y + y);
        if !pic.rect.contains(x, y) {
            return [1.0; 3];
        }
        let c = pic.get(x, y);
        [0, 1, 2].map(|k| c[k] * c[3] + 1.0 - c[3])
    };
    // between the four nearest pixels
    let at = |x: f32, y: f32| -> [f32; 3] {
        let (x, y) = (x - 0.5, y - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i32, y0 as i32);
        let (a, b) = (pixel(x0, y0), pixel(x0 + 1, y0));
        let (c, d) = (pixel(x0, y0 + 1), pixel(x0 + 1, y0 + 1));
        [0, 1, 2].map(|k| {
            let top = a[k] + (b[k] - a[k]) * fx;
            let bottom = c[k] + (d[k] - c[k]) * fx;
            top + (bottom - top) * fy
        })
    };
    let mut out = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0.0; 3];
            for j in 0..ny {
                for i in 0..nx {
                    let c = at(
                        left + (x as f32 + (i as f32 + 0.5) / nx as f32) * kx,
                        top + (y as f32 + (j as f32 + 0.5) / ny as f32) * ky,
                    );
                    for k in 0..3 {
                        sum[k] += c[k];
                    }
                }
            }
            out.extend(sum.map(|v| v / (nx * ny) as f32));
        }
    }
    out
}

impl ImageService {
    /// gives the service the models that find faces. without them, face aware liquify
    /// says that the ai tools are off.
    pub fn set_face_finder(&self, finder: Arc<dyn FaceFinder>) {
        *self.inner.face_finder.lock() = Some(finder);
    }

    /// the layer liquify is open on: its pixels' stamp, and where they are
    fn warped_layer(&self, id: &str) -> Result<(crate::document::LayerId, u64, IRect), String> {
        let lid = self
            .inner
            .live
            .lock()
            .get(id)
            .and_then(|l| l.warp.as_ref().map(|w| w.0))
            .ok_or(NOT_OPEN)?;
        self.read(id, |d| {
            d.layer(lid)
                .map(|l| (lid, content_stamp(l), l.bounds()))
                .ok_or_else(|| "That layer is gone.".to_owned())
        })?
    }

    /// finds the faces in the layer liquify is open on, in a job whose result lists their
    /// boxes. pixels looked at before answer straight away.
    pub fn find_faces(&self, id: &str) -> Result<JobId, String> {
        let (lid, stamp, rect) = self.warped_layer(id)?;
        if rect.is_empty() {
            return Err("The layer is empty, so there are no faces in it.".into());
        }
        if !cutout::fits_in_memory(rect) {
            return Err("This layer is too big to look for faces in.".into());
        }
        let finder = self
            .inner
            .face_finder
            .lock()
            .clone()
            .ok_or("The AI tools are off, so faces cannot be found. See Settings, AI.")?;
        let known = self.inner.faces.lock().clone().filter(|f| f.stamp == stamp);
        let doc = self.read(id, ImageDocument::clone)?;
        let title = "Find faces";
        let spec = if finder.on_gpu() && known.is_none() {
            JobSpec::gpu(title)
        } else {
            JobSpec::cpu(title)
        };
        let me = self.clone();
        Ok(self.app().jobs.submit(
            spec.owned_by(id),
            move |ctx: &JobContext| -> Result<serde_json::Value, JobError> {
                ctx.checkpoint()?;
                let faces = match &known {
                    Some(k) => k.faces.clone(),
                    None => {
                        ctx.set_message("Reading the layer");
                        let layer = doc
                            .layer(lid)
                            .ok_or_else(|| JobError::fatal("That layer is gone."))?;
                        let pic = cutout::pixels_in(&doc, layer, rect).map_err(JobError::fatal)?;
                        let mut faces = finder.find_faces(
                            (rect.w, rect.h),
                            &|area, w, h| draw_area(&pic, area, w, h),
                            MOST_FACES,
                            ctx,
                        )?;
                        // from the layer's corner to the document's
                        let (dx, dy) = (rect.x as f32, rect.y as f32);
                        for f in &mut faces {
                            f.rect[0] += dx;
                            f.rect[1] += dy;
                            for p in &mut f.points {
                                *p = [p[0] + dx, p[1] + dy];
                            }
                        }
                        Arc::new(faces)
                    }
                };
                if faces.is_empty() {
                    return Err(JobError::fatal(
                        "No face was found in this layer. Faces need to look roughly towards the camera.",
                    ));
                }
                let boxes: Vec<[f32; 4]> = faces.iter().map(|f| f.rect).collect();
                *me.inner.faces.lock() = Some(FoundFaces { stamp, faces });
                Ok(serde_json::json!({ "faces": boxes, "quiet": true }))
            },
        ))
    }

    /// reshapes the faces found in the layer: one set of sliders for each, in the order
    /// they were listed
    pub fn face_shape(&self, id: &str, shapes: &[FaceShape]) -> Result<(), String> {
        let (_, stamp, _) = self.warped_layer(id)?;
        let faces = self
            .inner
            .faces
            .lock()
            .clone()
            .filter(|f| f.stamp == stamp)
            .ok_or("Find the faces first.")?;
        let warps = face::warps(&faces.faces, shapes);
        {
            let mut live = self.inner.live.lock();
            let l = live.get_mut(id).ok_or(NOT_OPEN)?;
            let (lid, mesh) = l.warp.as_ref().ok_or(NOT_OPEN)?;
            l.face = face::offsets(mesh, &warps);
            l.preview.mesh = Some((*lid, Arc::new(face::with_offsets(mesh, &l.face))));
        }
        self.refresh(id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use vellum_ai::CropAt;
    use vellum_core::app::{AppPaths, AppServices};
    use vellum_core::jobs::{JobSnapshot, JobState};
    use vellum_gpu::{ColorTransform, ViewHub};
    use vellum_media::MediaService;

    use super::*;
    use crate::face::tests::face;
    use crate::raster::Depth;
    use crate::service::{DisplayFn, NewImage};

    /// finds the test face in any picture that is not black
    #[derive(Default)]
    struct OneFace {
        looks: AtomicUsize,
    }

    impl FaceFinder for OneFace {
        fn find_faces(
            &self,
            (w, h): (u32, u32),
            crop: CropAt,
            _: usize,
            _: &JobContext,
        ) -> Result<Vec<Face>, JobError> {
            self.looks.fetch_add(1, Ordering::SeqCst);
            let seen = crop([0.0, 0.0, w as f32, h as f32], 4, 4);
            Ok(if seen.iter().any(|v| *v > 0.5) {
                vec![face()]
            } else {
                Vec::new()
            })
        }
    }

    struct Desk {
        _dir: tempfile::TempDir,
        app: AppServices,
        images: ImageService,
        finder: Arc<OneFace>,
        id: String,
    }

    fn desk(color: [f32; 4]) -> Desk {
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
        let finder = Arc::new(OneFace::default());
        images.set_face_finder(finder.clone());
        let id = images
            .new_document(
                &NewImage {
                    title: None,
                    width: 400,
                    height: 400,
                    depth: Depth::U8,
                    background: Some(color),
                },
                "main",
            )
            .unwrap()
            .id;
        images.open_view(&id).unwrap();
        Desk {
            _dir: dir,
            app,
            images,
            finder,
            id,
        }
    }

    impl Desk {
        fn find(&self) -> JobSnapshot {
            let job = self.images.find_faces(&self.id).unwrap();
            self.app.jobs.wait(job, Duration::from_secs(30)).unwrap()
        }

        fn pixels(&self) -> Vec<f32> {
            self.images
                .read(&self.id, |d| {
                    d.layers[0]
                        .raster()
                        .unwrap()
                        .read(IRect::new(150, 280, 100, 60))
                })
                .unwrap()
        }

        /// a dark stripe under the chin, so a warp there shows
        fn stripe(&self) {
            let shape = serde_json::json!({ "type": "rect", "x": 0, "y": 305, "w": 400, "h": 8 });
            for (kind, params) in [
                ("image.select.shape", serde_json::json!({ "shape": shape })),
                (
                    "image.paint.fill",
                    serde_json::json!({ "color": [0.1, 0.1, 0.1] }),
                ),
                ("image.select.op", serde_json::json!({ "op": "none" })),
            ] {
                let record = vellum_core::command::CommandRecord::new(kind, params);
                self.images.execute(&self.id, &record).unwrap();
            }
        }
    }

    #[test]
    fn sliders_reshape_the_face_and_commit_as_one_liquify_step() {
        let d = desk([1.0; 4]);
        d.stripe();
        let before = d.pixels();
        let chin = [FaceShape {
            chin: 1.0,
            ..Default::default()
        }];
        assert_eq!(d.images.face_shape(&d.id, &chin).unwrap_err(), NOT_OPEN);
        d.images.warp_begin(&d.id, None, None).unwrap();
        assert!(
            d.images
                .face_shape(&d.id, &chin)
                .unwrap_err()
                .contains("Find")
        );

        let done = d.find();
        assert_eq!(done.state, JobState::Completed, "{:?}", done.error);
        assert_eq!(done.result.unwrap()["faces"][0][2], 200.0);
        d.images.face_shape(&d.id, &chin).unwrap();
        assert_eq!(d.pixels(), before, "only a preview so far");
        d.images.warp_end(&d.id, true, "Liquify").unwrap();
        assert_ne!(d.pixels(), before);
        assert!(d.app.documents.undo(&d.id).unwrap());
        assert_eq!(d.pixels(), before);

        // the same pixels are not looked at twice
        d.images.warp_begin(&d.id, None, None).unwrap();
        d.find();
        assert_eq!(d.finder.looks.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_picture_without_a_face_says_so() {
        let d = desk([0.0, 0.0, 0.0, 1.0]);
        d.images.warp_begin(&d.id, None, None).unwrap();
        let done = d.find();
        assert_eq!(done.state, JobState::Failed);
        assert!(done.error.unwrap().contains("No face"));
    }

    #[test]
    fn a_crop_is_taken_from_the_right_place() {
        let mut pic = ColorBuf {
            rect: IRect::new(10, 20, 4, 4),
            data: vec![[0, 0, 0, u16::MAX]; 16],
        };
        pic.data[5] = [u16::MAX; 4];
        let one = draw_area(&pic, [1.0, 1.0, 1.0, 1.0], 1, 1);
        assert!(one.iter().all(|v| *v > 0.99), "{one:?}");
        // off the picture is white, like see through parts
        assert!(
            draw_area(&pic, [8.0, 8.0, 2.0, 2.0], 1, 1)
                .iter()
                .all(|v| *v > 0.99)
        );
        let all = draw_area(&pic, [0.0, 0.0, 4.0, 4.0], 1, 1);
        assert!((all[0] - 1.0 / 16.0).abs() < 0.01, "{all:?}");
    }
}
