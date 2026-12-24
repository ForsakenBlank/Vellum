//! click to select: looking at a layer once in a job, then answering the pointer from what
//! was seen.

use std::sync::Arc;

use vellum_ai::{Click, LookedAt, ObjectPicker};
use vellum_core::jobs::{JobContext, JobError, JobId, JobSpec, JobState};
use vellum_gpu::IRect;

use super::ImageService;
use crate::cutout::{self, CutoutObject, content_stamp};
use crate::document::{ImageDocument, LayerId};
use crate::objects::{self, FoundObject, SelectObject};
use crate::selection::Combine;

/// how many layers stay looked at, about 17 MB each
const KEPT: usize = 4;

const NOTHING_THERE: &str = "There is no clear object there. Click nearer the middle of it.";

/// what the model saw in one layer. it belongs to the pixels rather than to the layer, so
/// undoing a change finds the look from before it.
#[derive(Clone)]
struct Look {
    document: String,
    stamp: u64,
    rect: IRect,
    seen: Arc<dyn LookedAt>,
}

struct Looking {
    document: String,
    layer: LayerId,
    stamp: u64,
    job: JobId,
}

#[derive(Default)]
pub(super) struct Looks {
    pub(super) picker: Option<Arc<dyn ObjectPicker>>,
    /// the one used last is at the end
    ready: Vec<Look>,
    busy: Vec<Looking>,
}

impl Looks {
    fn get(&mut self, stamp: u64) -> Option<Look> {
        let at = self.ready.iter().position(|l| l.stamp == stamp)?;
        let look = self.ready.remove(at);
        self.ready.push(look.clone());
        Some(look)
    }

    fn put(&mut self, look: Look) {
        self.ready.retain(|l| l.stamp != look.stamp);
        self.ready.push(look);
        let over = self.ready.len().saturating_sub(KEPT);
        self.ready.drain(..over);
    }

    pub(super) fn forget_closed(&mut self, open: &[&str]) {
        self.ready.retain(|l| open.contains(&l.document.as_str()));
    }
}

impl ImageService {
    /// gives the service the model that picks objects. without one, the tools that need
    /// it say that the ai tools are off.
    pub fn set_object_picker(&self, picker: Arc<dyn ObjectPicker>) {
        self.inner.looks.lock().picker = Some(picker);
    }

    /// gets a layer ready for clicks. none when it already is, otherwise the job looking
    /// at it. asking again is cheap, and starts afresh only if the layer's pixels changed.
    pub fn look_at_layer(&self, id: &str, layer: LayerId) -> Result<Option<JobId>, String> {
        let doc = self.read(id, ImageDocument::clone)?;
        if doc.loading.is_some() {
            return Err("The picture is still opening.".into());
        }
        let on = objects::pointable(&doc, layer)?;
        let (name, stamp, rect) = (on.name.clone(), content_stamp(on), on.bounds());
        let jobs = &self.app().jobs;
        let mut looks = self.inner.looks.lock();
        if looks.get(stamp).is_some() {
            return Ok(None);
        }
        looks.busy.retain(|b| {
            jobs.snapshot(b.job)
                .is_some_and(|s| !s.state.is_finished() && s.state != JobState::Cancelling)
        });
        if let Some(b) = looks.busy.iter().find(|b| b.stamp == stamp) {
            return Ok(Some(b.job));
        }
        let picker = looks
            .picker
            .clone()
            .ok_or("The AI tools are off, so objects cannot be found. See Settings, AI.")?;
        // an older look at this layer is at pixels that are gone
        for b in &looks.busy {
            if b.document == id && b.layer == layer {
                let _ = jobs.cancel(b.job);
            }
        }
        let title = "Find objects";
        let spec = if picker.on_gpu() {
            JobSpec::gpu(title)
        } else {
            JobSpec::cpu(title)
        };
        let me = self.clone();
        let document = id.to_owned();
        let job = jobs.submit(
            spec.owned_by(id).about(name),
            move |ctx: &JobContext| -> Result<serde_json::Value, JobError> {
                ctx.checkpoint()?;
                ctx.set_message("Reading the layer");
                let on = objects::pointable(&doc, layer).map_err(JobError::fatal)?;
                let pic = cutout::pixels_in(&doc, on, rect).map_err(JobError::fatal)?;
                let seen = picker.look(&|w, h| cutout::draw_at(&pic, w, h), ctx)?;
                me.inner.looks.lock().put(Look {
                    document: document.clone(),
                    stamp,
                    rect,
                    seen,
                });
                // the tool lights up when it is ready, so no notification is needed
                Ok(serde_json::json!({ "layer": layer, "quiet": true }))
            },
        );
        looks.busy.push(Looking {
            document: id.to_owned(),
            layer,
            stamp,
            job,
        });
        Ok(Some(job))
    }

    /// the object at a document point: none when the layer was not looked at yet, and
    /// none inside when there is no object there
    fn find_object(
        &self,
        id: &str,
        layer: LayerId,
        at: [f32; 2],
    ) -> Result<Option<Option<FoundObject>>, String> {
        let stamp = self
            .read(id, |d| d.layer(layer).map(content_stamp))?
            .ok_or("That layer is gone.")?;
        let Some(look) = self.inner.looks.lock().get(stamp) else {
            return Ok(None);
        };
        let click = Click::keep(objects::share_of(look.rect, at));
        let mask = look.seen.pick(&[click]).map_err(super::failed)?;
        Ok(Some(mask.map(|mask| FoundObject {
            mask: Arc::new(mask),
            stamp,
            rect: look.rect,
        })))
    }

    /// the outline of what a click at a point would pick, empty where there is nothing.
    /// none when the layer has to be looked at first. quick enough to follow the pointer.
    pub fn object_outline(
        &self,
        id: &str,
        layer: LayerId,
        at: [f32; 2],
    ) -> Result<Option<Vec<Vec<[f32; 2]>>>, String> {
        let found = self.find_object(id, layer, at)?;
        Ok(found.map(|f| f.map_or_else(Vec::new, |f| objects::outline(&f.mask, f.rect))))
    }

    fn clicked_object(
        &self,
        id: &str,
        layer: LayerId,
        at: [f32; 2],
    ) -> Result<FoundObject, String> {
        self.find_object(id, layer, at)?
            .ok_or("Vellum is still looking at this layer. Try again in a moment.")?
            .ok_or_else(|| NOTHING_THERE.to_owned())
    }

    /// meets the selection with the object at a point
    pub fn select_object(
        &self,
        id: &str,
        layer: LayerId,
        at: [f32; 2],
        mode: Combine,
    ) -> Result<(), String> {
        let found = Some(self.clicked_object(id, layer, at)?);
        self.run_ahead(
            id,
            SelectObject {
                id: Some(layer),
                at,
                mode,
                found,
            },
        )
    }

    /// keeps or removes the object at a point in a layer's cutout
    pub fn cut_object(
        &self,
        id: &str,
        layer: LayerId,
        at: [f32; 2],
        keep: bool,
    ) -> Result<(), String> {
        let found = Some(self.clicked_object(id, layer, at)?);
        self.run_ahead(
            id,
            CutoutObject {
                id: Some(layer),
                at,
                keep,
                found,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    use vellum_ai::{AiError, DrawAt, ObjectMask};
    use vellum_core::app::{AppPaths, AppServices};
    use vellum_core::command::CommandRecord;
    use vellum_gpu::{ColorTransform, ViewHub};
    use vellum_media::MediaService;

    use super::*;
    use crate::raster::Depth;
    use crate::service::{DisplayFn, NewImage};

    const CELLS: u32 = 32;

    /// answers like a model that calls everything as bright as the clicked spot one
    /// object, and black nothing
    #[derive(Default)]
    struct SameBrightness {
        looks: AtomicUsize,
        hold: AtomicBool,
    }

    struct Seen(Vec<f32>);

    impl ObjectPicker for SameBrightness {
        fn look(&self, draw: DrawAt, ctx: &JobContext) -> Result<Arc<dyn LookedAt>, JobError> {
            self.looks.fetch_add(1, Ordering::SeqCst);
            ctx.set_message("Looking at the picture");
            while self.hold.load(Ordering::SeqCst) {
                ctx.checkpoint()?;
                std::thread::sleep(Duration::from_millis(5));
            }
            let px = draw(CELLS, CELLS);
            Ok(Arc::new(Seen(
                px.as_chunks::<3>().0.iter().map(|p| p[0]).collect(),
            )))
        }
    }

    impl LookedAt for Seen {
        fn pick(&self, clicks: &[Click]) -> Result<Option<ObjectMask>, AiError> {
            let [x, y] = clicks[0].at.map(|v| (v * CELLS as f32) as usize);
            let here = self.0[y * CELLS as usize + x];
            Ok((here > 0.1).then(|| ObjectMask {
                width: CELLS,
                height: CELLS,
                logits: self
                    .0
                    .iter()
                    .map(|v| if (v - here).abs() < 0.1 { 9.0 } else { -9.0 })
                    .collect(),
                score: 1.0,
            }))
        }
    }

    struct Desk {
        _dir: tempfile::TempDir,
        app: AppServices,
        images: ImageService,
        model: Arc<SameBrightness>,
        id: String,
        layer: LayerId,
    }

    /// a white square on the left and a grey one on the right of a black picture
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
        let model = Arc::new(SameBrightness::default());
        images.set_object_picker(model.clone());
        let id = images
            .new_document(
                &NewImage {
                    title: None,
                    width: 128,
                    height: 128,
                    depth: Depth::U8,
                    background: Some([0.0, 0.0, 0.0, 1.0]),
                },
                "main",
            )
            .unwrap()
            .id;
        let layer = images.read(&id, |d| d.layers[0].id).unwrap();
        let desk = Desk {
            _dir: dir,
            app,
            images,
            model,
            id,
            layer,
        };
        desk.square(16, 1.0);
        desk.square(80, 0.5);
        desk.run("image.select.op", serde_json::json!({ "op": "none" }));
        desk
    }

    impl Desk {
        fn run(&self, kind: &str, params: serde_json::Value) {
            self.images
                .execute(&self.id, &CommandRecord::new(kind, params))
                .unwrap();
        }

        fn square(&self, x: i32, v: f32) {
            let shape = serde_json::json!({ "type": "rect", "x": x, "y": 48, "w": 32, "h": 32 });
            self.run("image.select.shape", serde_json::json!({ "shape": shape }));
            self.run(
                "image.paint.fill",
                serde_json::json!({ "color": [v, v, v] }),
            );
        }

        fn look(&self) -> Option<JobId> {
            self.images.look_at_layer(&self.id, self.layer).unwrap()
        }

        fn looked(&self) {
            if let Some(job) = self.look() {
                let done = self.app.jobs.wait(job, Duration::from_secs(10)).unwrap();
                assert_eq!(done.state, JobState::Completed, "{:?}", done.error);
            }
        }

        fn looks(&self) -> usize {
            self.model.looks.load(Ordering::SeqCst)
        }

        fn selected(&self, x: i32, y: i32) -> bool {
            self.images
                .read(&self.id, |d| d.selected(x, y) > 0.5)
                .unwrap()
        }

        fn click(&self, x: f32, mode: Combine) -> Result<(), String> {
            self.images
                .select_object(&self.id, self.layer, [x, 64.0], mode)
        }
    }

    #[test]
    fn a_layer_is_looked_at_once_until_its_pixels_change() {
        let d = desk();
        d.model.hold.store(true, Ordering::SeqCst);
        let job = d.look().expect("a job");
        assert_eq!(d.look(), Some(job), "the same job while it runs");
        d.model.hold.store(false, Ordering::SeqCst);
        d.app.jobs.wait(job, Duration::from_secs(10)).unwrap();
        assert_eq!(d.look(), None);
        // selecting changes no pixels
        d.click(30.0, Combine::Add).unwrap();
        assert_eq!((d.look(), d.looks()), (None, 1));
        d.square(48, 0.8);
        assert_eq!(
            d.images.object_outline(&d.id, d.layer, [30.0, 64.0]),
            Ok(None),
            "an old look does not answer for new pixels"
        );
        d.looked();
        assert_eq!(d.looks(), 2);
        // back to the pixels from before, which it still remembers
        d.app.documents.undo(&d.id).unwrap();
        assert_eq!((d.look(), d.looks()), (None, 2));
    }

    #[test]
    fn hovering_outlines_what_a_click_selects() {
        let d = desk();
        d.looked();
        let at = |x: f32, y: f32| {
            d.images
                .object_outline(&d.id, d.layer, [x, y])
                .unwrap()
                .unwrap()
        };
        assert!(at(4.0, 4.0).is_empty(), "nothing there");
        assert!(at(-20.0, 64.0).is_empty(), "off the layer");
        let white = at(30.0, 64.0);
        assert_eq!(white.len(), 1);
        for [x, y] in &white[0] {
            assert!((14.0..50.0).contains(x) && (46.0..82.0).contains(y));
        }
        assert_eq!(
            d.images.read(&d.id, ImageDocument::has_selection),
            Ok(false),
            "hovering changes nothing"
        );

        d.click(30.0, Combine::Add).unwrap();
        assert!(d.selected(30, 64) && !d.selected(90, 64) && !d.selected(60, 64));
        d.click(90.0, Combine::Add).unwrap();
        assert!(d.selected(30, 64) && d.selected(90, 64));
        d.click(30.0, Combine::Subtract).unwrap();
        assert!(!d.selected(30, 64) && d.selected(90, 64));
        assert!(d.app.documents.undo(&d.id).unwrap());
        assert!(d.selected(30, 64), "each click is one step");
        let err = d.click(60.0, Combine::Add).unwrap_err();
        assert_eq!(err, NOTHING_THERE);
    }

    #[test]
    fn a_click_keeps_or_removes_in_a_cutout() {
        let d = desk();
        d.looked();
        d.run("image.cutout.start", serde_json::json!({ "id": d.layer }));
        let mask = |x: i32| {
            d.images
                .read(&d.id, |doc| {
                    let l = doc.layer(d.layer).unwrap();
                    l.mask.as_ref().unwrap().raster.get(x, 64, 0)
                })
                .unwrap()
        };
        let click = |x: f32, keep: bool| {
            d.images
                .cut_object(&d.id, d.layer, [x, 64.0], keep)
                .unwrap();
        };
        click(30.0, false);
        assert!(mask(30) < 0.01 && mask(90) > 0.99);
        click(30.0, true);
        assert!(mask(30) > 0.99);
    }

    #[test]
    fn a_stopped_look_can_be_asked_for_again() {
        let d = desk();
        d.model.hold.store(true, Ordering::SeqCst);
        let job = d.look().unwrap();
        assert!(d.click(30.0, Combine::Add).unwrap_err().contains("looking"));
        d.app.jobs.cancel(job).unwrap();
        d.model.hold.store(false, Ordering::SeqCst);
        d.app.jobs.wait(job, Duration::from_secs(10)).unwrap();
        d.looked();
        d.click(30.0, Combine::Add).unwrap();
        assert!(d.selected(30, 64));
    }

    #[test]
    fn only_the_last_few_looks_are_kept() {
        let mut looks = Looks::default();
        let look = |stamp| Look {
            document: "a".into(),
            stamp,
            rect: IRect::EMPTY,
            seen: Arc::new(Seen(Vec::new())),
        };
        for stamp in 0..KEPT as u64 {
            looks.put(look(stamp));
        }
        // using one makes it the newest
        assert!(looks.get(0).is_some());
        looks.put(look(99));
        assert!(looks.get(1).is_none() && looks.get(0).is_some());
        assert_eq!(looks.ready.len(), KEPT);
        looks.forget_closed(&["b"]);
        assert!(looks.ready.is_empty());
    }
}
