//! the remove background calls: finding the subject as a job, the panel's settings, and
//! live strokes of the keep and erase brushes.

use std::path::Path;
use std::sync::Arc;

use vellum_ai::{CutoutQuality, SubjectFinder};
use vellum_core::command::CommandError;
use vellum_core::documents::DocumentError;
use vellum_core::jobs::{JobContext, JobError, JobId, JobSpec};
use vellum_media::picture::{self, DecodeOptions};

use super::{ImageService, LiveStroke, failed};
use crate::commands::{Cmd, Edit};
use crate::cutout::{
    self, CutoutBackground, CutoutBrush, CutoutSettings, CutoutStroke, Found, RemoveBackground,
    SetCutout,
};
use crate::document::{ImageDocument, LayerId};
use crate::raster::{Depth, Raster};

impl ImageService {
    /// gives the service the model that finds subjects. without one, removing a
    /// background says that the ai tools are off.
    pub fn set_subject_finder(&self, finder: Arc<dyn SubjectFinder>) {
        *self.inner.finder.lock() = Some(finder);
    }

    /// removes a layer's background (the active layer when none is given) in a job. the
    /// result lands as one undoable step.
    pub fn remove_background(
        &self,
        id: &str,
        layer: Option<LayerId>,
        quality: CutoutQuality,
    ) -> Result<JobId, String> {
        let doc = self.read(id, ImageDocument::clone)?;
        if doc.loading.is_some() {
            return Err("The picture is still opening.".into());
        }
        let layer = layer
            .or(doc.active)
            .ok_or("Pick the layer with the photo first.")?;
        // refuse what cannot work now, rather than after a download
        let name = cutout::subject(&doc, layer)?.name.clone();
        let finder = self
            .inner
            .finder
            .lock()
            .clone()
            .ok_or("The AI tools are off, so the subject cannot be found. See Settings, AI.")?;
        let title = "Remove background".to_owned();
        let spec = if finder.on_gpu() {
            JobSpec::gpu(title)
        } else {
            JobSpec::cpu(title)
        };
        let me = self.clone();
        let id = id.to_owned();
        Ok(self.app().jobs.submit(
            spec.owned_by(id.clone()).about(name),
            move |ctx: &JobContext| {
                ctx.checkpoint()?;
                ctx.set_message("Reading the layer");
                let pic = cutout::picture(&doc, layer).map_err(JobError::fatal)?;
                let stamp = cutout::content_stamp(
                    cutout::subject(&doc, layer).map_err(JobError::fatal)?,
                );
                let matte =
                    finder.find_subject(&|w, h| cutout::draw_at(&pic, w, h), quality, ctx)?;
                ctx.checkpoint()?;
                if matte.data.iter().all(|v| *v < 0.5) {
                    return Err(JobError::fatal(
                        "No clear subject was found in this picture. You can still cut it out by hand with the keep and erase brushes.",
                    ));
                }
                ctx.set_message("Fitting the edge");
                let edit = RemoveBackground {
                    id: Some(layer),
                    quality,
                    found: Some(Found {
                        matte: Arc::new(matte),
                        stamp,
                    }),
                };
                me.run_ahead(&id, edit).map_err(JobError::fatal)?;
                Ok(serde_json::json!({ "layer": layer }))
            },
        ))
    }

    /// runs a slow edit on a copy first, so the document is not locked while it works
    pub(super) fn run_ahead<E: Edit>(&self, id: &str, edit: E) -> Result<(), String> {
        let doc = self.read(id, ImageDocument::clone)?;
        let cmd = Cmd::ahead(edit, &doc)?;
        let result = self
            .app()
            .documents
            .execute_command::<ImageDocument>(id, Box::new(cmd))
            .map_err(|err| match err {
                DocumentError::Command(CommandError::Failed(m)) => m,
                other => other.to_string(),
            });
        self.refresh(id);
        result
    }

    /// changes a cutout's settings, reading a new background picture first if it has one
    pub fn set_cutout(
        &self,
        id: &str,
        layer: LayerId,
        settings: CutoutSettings,
    ) -> Result<(), String> {
        let (depth, before) = self.read(id, |d| {
            let was = d
                .layer(layer)
                .and_then(|l| l.mask.as_ref())
                .and_then(|m| m.cutout.as_ref())
                .map(|c| c.settings.background.clone());
            (d.depth, was)
        })?;
        let file = match &settings.background {
            CutoutBackground::Picture { path } if before.as_ref() != Some(&settings.background) => {
                Some(self.read_background(Path::new(path), depth)?)
            }
            _ => None,
        };
        self.run_ahead(id, SetCutout::new(layer, settings, file))
    }

    /// any picture file vellum can open, not only what the image crate reads
    pub(super) fn read_background(
        &self,
        path: &Path,
        depth: Depth,
    ) -> Result<(Raster, u32, u32), String> {
        let mut pic = picture::decode(path, DecodeOptions::default(), self.inner.media.ffmpeg())
            .map_err(|err| format!("The background picture could not be opened. {err}"))?;
        if pic.frames.is_empty() {
            return Err("The background picture has nothing in it to show.".into());
        }
        let image = pic.frames.swap_remove(0).image;
        let (w, h) = image.dimensions();
        Ok((Raster::from_rgba8(w, h, image.as_raw(), depth), w, h))
    }

    /// starts a stroke of the keep or erase brush on a layer's cutout. more of it and its
    /// end go through the same calls as any brush stroke.
    pub fn begin_cutout_stroke(
        &self,
        id: &str,
        layer: LayerId,
        brush: CutoutBrush,
    ) -> Result<(), String> {
        let (stroke, base) = self.read(id, |doc| {
            let stroke = brush.begin(doc, layer)?;
            let base = crate::paint::raster_for(doc, &stroke.part)?;
            Ok::<_, String>((stroke, base))
        })??;
        let mut live = self.inner.live.lock();
        let l = live.entry(id.to_owned()).or_default();
        l.preview.replace = Some((stroke.part.clone(), base.clone()));
        l.stroke = Some(LiveStroke {
            stroke,
            base,
            cutout: Some((layer, brush)),
        });
        Ok(())
    }

    /// commits a finished keep or erase stroke as one step
    pub(super) fn end_cutout_stroke(
        &self,
        id: &str,
        layer: LayerId,
        brush: CutoutBrush,
        live: LiveStroke,
    ) -> Result<(), String> {
        let edit = CutoutStroke::from_stroke(layer, brush, &live.stroke, live.base);
        let doc = self.read(id, ImageDocument::clone)?;
        self.app()
            .documents
            .execute_command::<ImageDocument>(id, Box::new(Cmd::ahead(edit, &doc)?))
            .map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use vellum_ai::DrawAt;
    use vellum_ai::Matte;
    use vellum_core::app::{AppPaths, AppServices};
    use vellum_core::jobs::JobState;
    use vellum_gpu::{ColorTransform, IRect, ViewHub};
    use vellum_media::MediaService;

    use super::*;
    use crate::paint::StrokePoint;
    use crate::service::{DisplayFn, NewImage};

    /// answers like a model that calls bright pixels the subject. with `hold` it works
    /// until it is cancelled.
    struct Bright {
        hold: AtomicBool,
    }

    impl SubjectFinder for Bright {
        fn find_subject(
            &self,
            draw: DrawAt,
            _: CutoutQuality,
            ctx: &JobContext,
        ) -> Result<Matte, JobError> {
            ctx.set_message("Finding the subject");
            while self.hold.load(Ordering::SeqCst) {
                ctx.checkpoint()?;
                std::thread::sleep(Duration::from_millis(5));
            }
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
        _dir: tempfile::TempDir,
        app: AppServices,
        images: ImageService,
        finder: Arc<Bright>,
        id: String,
        layer: LayerId,
    }

    /// a white square in the middle of a black picture
    fn desk(square: bool) -> Desk {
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
        let finder = Arc::new(Bright {
            hold: AtomicBool::new(false),
        });
        images.set_subject_finder(finder.clone());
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
        if square {
            let select = vellum_core::command::CommandRecord::new(
                "image.select.shape",
                serde_json::json!({ "shape": { "type": "rect", "x": 32, "y": 32, "w": 64, "h": 64 } }),
            );
            images.execute(&id, &select).unwrap();
            let fill = vellum_core::command::CommandRecord::new(
                "image.paint.fill",
                serde_json::json!({ "color": [1.0, 1.0, 1.0] }),
            );
            images.execute(&id, &fill).unwrap();
        }
        images.open_view(&id).unwrap();
        Desk {
            _dir: dir,
            app,
            images,
            finder,
            id,
            layer,
        }
    }

    impl Desk {
        fn mask(&self, x: i32, y: i32) -> Option<f32> {
            self.images
                .read(&self.id, |d| {
                    d.layers
                        .last()
                        .and_then(|l| l.mask.as_ref())
                        .map(|m| m.raster.get(x, y, 0))
                })
                .unwrap()
        }

        fn remove(&self) -> vellum_core::jobs::JobSnapshot {
            let job = self
                .images
                .remove_background(&self.id, None, CutoutQuality::Best)
                .unwrap();
            self.app.jobs.wait(job, Duration::from_secs(30)).unwrap()
        }
    }

    #[test]
    fn one_call_masks_the_background_in_one_step() {
        let d = desk(true);
        let done = d.remove();
        assert_eq!(done.state, JobState::Completed, "{:?}", done.error);
        assert!(d.mask(64, 64).unwrap() > 0.99 && d.mask(4, 4).unwrap() < 0.01);
        assert!(d.app.documents.undo(&d.id).unwrap());
        assert_eq!(d.mask(64, 64), None);
    }

    #[test]
    fn a_cancelled_job_changes_nothing() {
        let d = desk(true);
        d.finder.hold.store(true, Ordering::SeqCst);
        let job = d
            .images
            .remove_background(&d.id, None, CutoutQuality::Best)
            .unwrap();
        let busy = d.app.jobs.wait_for(job, Duration::from_secs(10), |s| {
            s.message.as_deref() == Some("Finding the subject")
        });
        assert!(busy.is_some(), "says what it is doing");
        d.app.jobs.cancel(job).unwrap();
        let done = d.app.jobs.wait(job, Duration::from_secs(10)).unwrap();
        assert_eq!(done.state, JobState::Cancelled);
        assert_eq!(d.mask(64, 64), None);
    }

    #[test]
    fn finding_nothing_says_so_and_offers_the_brushes() {
        let d = desk(false);
        let done = d.remove();
        assert_eq!(done.state, JobState::Failed);
        assert!(done.error.unwrap().contains("by hand"));
        assert_eq!(d.mask(64, 64), None);
    }

    #[test]
    fn a_layer_changed_while_the_model_worked_is_not_given_the_wrong_mask() {
        let d = desk(true);
        d.finder.hold.store(true, Ordering::SeqCst);
        let job = d
            .images
            .remove_background(&d.id, None, CutoutQuality::Best)
            .unwrap();
        d.app
            .jobs
            .wait_for(job, Duration::from_secs(10), |s| s.message.is_some())
            .unwrap();
        let moved = vellum_core::command::CommandRecord::new(
            "image.layer.offset",
            serde_json::json!({ "ids": [], "dx": 9, "dy": 0 }),
        );
        d.images.execute(&d.id, &moved).unwrap();
        d.finder.hold.store(false, Ordering::SeqCst);
        let done = d.app.jobs.wait(job, Duration::from_secs(10)).unwrap();
        assert_eq!(done.state, JobState::Failed);
        assert!(done.error.unwrap().contains("changed while"));
        assert_eq!(d.mask(64, 64), None);
    }

    #[test]
    fn live_strokes_and_settings_go_through_the_service() {
        let d = desk(true);
        d.remove();
        let brush = CutoutBrush {
            keep: true,
            size: 12.0,
            hardness: 1.0,
        };
        d.images.begin_cutout_stroke(&d.id, d.layer, brush).unwrap();
        let point = StrokePoint {
            x: 10.0,
            y: 10.0,
            pressure: 1.0,
            tilt_x: 0.0,
            tilt_y: 0.0,
        };
        d.images.stroke(&d.id, &[point]).unwrap();
        assert!(d.mask(10, 10).unwrap() < 0.01, "not in the document yet");
        d.images.end_stroke(&d.id).unwrap();
        assert!(d.mask(10, 10).unwrap() > 0.99);

        let settings = CutoutSettings {
            edge: 0.5,
            background: CutoutBackground::Color {
                color: [1.0, 0.0, 0.0, 1.0],
            },
            ..CutoutSettings::default()
        };
        d.images.set_cutout(&d.id, d.layer, settings).unwrap();
        assert!(d.mask(10, 10).unwrap() > 0.99);
        assert_eq!(d.images.read(&d.id, |x| x.layers.len()).unwrap(), 2);
        let missing = CutoutSettings {
            background: CutoutBackground::Picture {
                path: "/nowhere.png".into(),
            },
            ..CutoutSettings::default()
        };
        let err = d.images.set_cutout(&d.id, d.layer, missing).unwrap_err();
        assert!(err.contains("could not be opened"), "{err}");
        assert_eq!(
            d.images
                .read(&d.id, |x| x.canvas() == IRect::of_size(128, 128))
                .ok(),
            Some(true)
        );
    }
}
