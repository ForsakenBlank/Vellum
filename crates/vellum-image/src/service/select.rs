//! select subject and select sky, as jobs.

use std::sync::Arc;

use vellum_ai::CutoutQuality;
use vellum_core::jobs::{JobContext, JobError, JobId, JobSpec};
use vellum_media::picture::{self, DecodeOptions};

use super::ImageService;
use crate::ai_select::{self, AiFound, AiTarget, SelectAi};
use crate::document::ImageDocument;
use crate::raster::Depth;
use crate::selection::Combine;
use crate::sky_replace::{ReplaceSky, SkyPicture, sky_raster};

impl ImageService {
    /// selects the subject or the sky of the picture as it shows, in a job. the result
    /// lands as one undoable step. `quality` picks the subject model.
    pub fn select_ai(
        &self,
        id: &str,
        target: AiTarget,
        quality: CutoutQuality,
    ) -> Result<JobId, String> {
        let doc = self.read(id, ImageDocument::clone)?;
        if doc.loading.is_some() {
            return Err("The picture is still opening.".into());
        }
        let off = "The AI tools are off, so this cannot run. See Settings, AI.";
        // refuse what cannot work now, rather than after a download
        let finder = self.inner.finder.lock().clone();
        let picker = self.inner.looks.lock().picker.clone();
        let on_gpu = match target {
            AiTarget::Subject => finder.as_ref().ok_or(off)?.on_gpu(),
            AiTarget::Sky => picker.as_ref().ok_or(off)?.on_gpu(),
        };
        let title = target.title();
        let spec = if on_gpu {
            JobSpec::gpu(title)
        } else {
            JobSpec::cpu(title)
        };
        let me = self.clone();
        let id = id.to_owned();
        Ok(self.app().jobs.submit(
            spec.owned_by(id.clone()),
            move |ctx: &JobContext| -> Result<serde_json::Value, JobError> {
                ctx.checkpoint()?;
                ctx.set_message("Reading the picture");
                let pic = ai_select::composite(&doc).map_err(JobError::fatal)?;
                let stamp = ai_select::look_stamp(&doc);
                let mask = match (target, &finder, &picker) {
                    (AiTarget::Subject, Some(finder), _) => {
                        let matte = finder.find_subject(
                            &|w, h| crate::cutout::draw_at(&pic, w, h),
                            quality,
                            ctx,
                        )?;
                        ctx.checkpoint()?;
                        ctx.set_message("Fitting the edge");
                        ai_select::subject(&matte, &pic).map_err(JobError::fatal)?
                    }
                    (AiTarget::Sky, _, Some(picker)) => ai_select::sky(&pic, picker.as_ref(), ctx)?,
                    _ => return Err(JobError::fatal(off)),
                };
                ctx.checkpoint()?;
                let edit = SelectAi {
                    target,
                    mode: Combine::Replace,
                    found: Some(AiFound {
                        mask: Arc::new(mask),
                        stamp,
                    }),
                };
                me.run_ahead(&id, edit).map_err(JobError::fatal)?;
                // the marching ants say it worked
                Ok(serde_json::json!({ "quiet": true }))
            },
        ))
    }
}

impl ImageService {
    /// swaps the selected sky for a picture file, in a job, on layers of its own
    pub fn replace_sky(&self, id: &str, path: &std::path::Path) -> Result<JobId, String> {
        let (depth, selected, loading) = self.read(id, |d| {
            (d.depth, d.selection.is_some(), d.loading.is_some())
        })?;
        if loading {
            return Err("The picture is still opening.".into());
        }
        if !selected {
            return Err("Select the sky first, with Select sky or by hand.".into());
        }
        let me = self.clone();
        let id = id.to_owned();
        let path = path.to_path_buf();
        Ok(self.app().jobs.submit(
            JobSpec::cpu("Replace sky").owned_by(id.clone()),
            move |ctx: &JobContext| -> Result<serde_json::Value, JobError> {
                ctx.checkpoint()?;
                ctx.set_message("Reading the sky picture");
                let sky = me.read_sky(&path, depth)?;
                ctx.checkpoint()?;
                ctx.set_message("Matching the colours");
                let edit = ReplaceSky {
                    path: path.to_string_lossy().into_owned(),
                    sky: Some(sky),
                };
                me.run_ahead(&id, edit).map_err(JobError::fatal)?;
                Ok(serde_json::json!({ "quiet": true }))
            },
        ))
    }

    /// a picture file as a sky, turned the way its camera held it
    fn read_sky(&self, path: &std::path::Path, depth: Depth) -> Result<SkyPicture, JobError> {
        let mut pic = picture::decode(path, DecodeOptions::default(), self.inner.media.ffmpeg())
            .map_err(|err| JobError::fatal(err.to_string()))?;
        if pic.frames.is_empty() {
            return Err(JobError::fatal("The sky picture has nothing in it."));
        }
        let image = pic.frames.swap_remove(0).image;
        let (w, h) = image.dimensions();
        Ok((sky_raster(w, h, image.as_raw(), depth), w, h))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;
    use std::time::Duration;

    use vellum_ai::{
        AiError, Click, DrawAt, LookedAt, Matte, ObjectMask, ObjectPicker, SubjectFinder,
    };
    use vellum_core::app::{AppPaths, AppServices};
    use vellum_core::command::CommandRecord;
    use vellum_core::jobs::{JobSnapshot, JobState};
    use vellum_gpu::{ColorTransform, ViewHub};
    use vellum_media::MediaService;

    use super::*;
    use crate::raster::Depth;
    use crate::service::{DisplayFn, NewImage};

    /// calls red the subject
    struct Red;

    impl SubjectFinder for Red {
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
                .map(|p| f32::from(u8::from(p[0] > 0.8 && p[2] < 0.3)))
                .collect();
            Ok(Matte {
                width,
                height,
                data,
            })
        }
    }

    /// a model that finds nothing, so the sky comes from the colours alone
    struct Nothing;

    impl ObjectPicker for Nothing {
        fn look(&self, _: DrawAt, _: &JobContext) -> Result<Arc<dyn LookedAt>, JobError> {
            Ok(Arc::new(Nothing))
        }
    }

    impl LookedAt for Nothing {
        fn pick(&self, _: &[Click]) -> Result<Option<ObjectMask>, AiError> {
            Ok(None)
        }
    }

    struct Desk {
        _dir: tempfile::TempDir,
        app: AppServices,
        images: ImageService,
        id: String,
    }

    /// a blue sky over dark ground with a red box standing on it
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
        images.set_subject_finder(Arc::new(Red));
        images.set_object_picker(Arc::new(Nothing));
        let id = images
            .new_document(
                &NewImage {
                    title: None,
                    width: 128,
                    height: 128,
                    depth: Depth::U8,
                    background: Some([0.45, 0.65, 0.95, 1.0]),
                },
                "main",
            )
            .unwrap()
            .id;
        let desk = Desk {
            _dir: dir,
            app,
            images,
            id,
        };
        desk.fill([0, 90, 128, 38], [0.2, 0.15, 0.05]);
        desk.fill([44, 60, 40, 30], [0.95, 0.1, 0.1]);
        desk.run("image.select.op", serde_json::json!({ "op": "none" }));
        desk
    }

    impl Desk {
        fn run(&self, kind: &str, params: serde_json::Value) {
            self.images
                .execute(&self.id, &CommandRecord::new(kind, params))
                .unwrap();
        }

        fn fill(&self, [x, y, w, h]: [u32; 4], color: [f32; 3]) {
            let shape = serde_json::json!({ "type": "rect", "x": x, "y": y, "w": w, "h": h });
            self.run("image.select.shape", serde_json::json!({ "shape": shape }));
            self.run("image.paint.fill", serde_json::json!({ "color": color }));
        }

        fn select(&self, target: AiTarget) -> JobSnapshot {
            let job = self
                .images
                .select_ai(&self.id, target, CutoutQuality::Best)
                .unwrap();
            self.app.jobs.wait(job, Duration::from_secs(60)).unwrap()
        }

        fn selected(&self, x: i32, y: i32) -> f32 {
            self.images.read(&self.id, |d| d.selected(x, y)).unwrap()
        }
    }

    #[test]
    fn select_subject_makes_a_selection_in_one_step() {
        let d = desk();
        let done = d.select(AiTarget::Subject);
        assert_eq!(done.state, JobState::Completed, "{:?}", done.error);
        assert!(d.selected(64, 75) > 0.9 && d.selected(10, 10) < 0.1);
        assert!(d.app.documents.undo(&d.id).unwrap());
        assert!(!d.images.read(&d.id, ImageDocument::has_selection).unwrap());
    }

    #[test]
    fn select_sky_takes_the_sky_and_nothing_else() {
        let d = desk();
        let done = d.select(AiTarget::Sky);
        assert_eq!(done.state, JobState::Completed, "{:?}", done.error);
        assert!(d.selected(10, 10) > 0.9, "{}", d.selected(10, 10));
        assert!(d.selected(110, 70) > 0.9);
        assert!(d.selected(64, 75) < 0.1, "not the box");
        assert!(d.selected(10, 110) < 0.1, "not the ground");
    }

    #[test]
    fn a_picture_without_a_sky_says_so() {
        let d = desk();
        d.fill([0, 0, 128, 128], [0.15, 0.3, 0.1]);
        let done = d.select(AiTarget::Sky);
        assert_eq!(done.state, JobState::Failed);
        assert!(done.error.unwrap().contains("No sky"));
    }
}
