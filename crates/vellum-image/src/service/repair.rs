//! remove object, restore faces and reduce noise, as jobs that end with a new layer.

use std::sync::Arc;

use vellum_ai::{Colouriser, Enlarge, FaceFinder, PhotoRepair, UpscaleModel};
use vellum_core::jobs::{JobContext, JobError, JobId, JobSpec};
use vellum_gpu::IRect;

use super::ImageService;
use super::face::draw_area;
use crate::ai_select::{look_stamp, seen_in};
use crate::colourise::{colour_at, recolour};
use crate::cutout::{self, from_view};
use crate::document::ImageDocument;
use crate::raster::{Depth, Raster};
use crate::removal::{self, Hole};
use crate::repair::{AddRepair, Drawn, Repair, under};
use crate::selection::{ColorBuf, GrayBuf};
use crate::{restore, upscale};

/// more faces than this in one photo take too long to find and redraw
const MOST_FACES: usize = 40;

pub(super) const AI_OFF: &str = "The AI tools are off, so this cannot run. See Settings, AI.";

/// what one job works with
struct Work<'a> {
    /// the layers the repair may look at
    seen: &'a ImageDocument,
    /// only this part of the picture is repaired, when something is selected
    selection: Option<&'a Raster>,
    models: &'a dyn PhotoRepair,
    ctx: &'a JobContext,
}

impl ImageService {
    /// gives the service the models that repair photos. without them those tools say that
    /// the ai tools are off.
    pub fn set_photo_repair(&self, models: Arc<dyn PhotoRepair>) {
        *self.inner.repair.lock() = Some(models);
    }

    pub(super) fn photo_repair(&self) -> Result<Arc<dyn PhotoRepair>, String> {
        self.inner.repair.lock().clone().ok_or(AI_OFF.to_owned())
    }

    /// has a model repair what shows up to the active layer, in a job. the result is a new
    /// layer above it, added in one undoable step.
    pub fn repair(&self, id: &str, repair: Repair) -> Result<JobId, String> {
        let doc = self.read(id, ImageDocument::clone)?;
        if doc.loading.is_some() {
            return Err("The picture is still opening.".into());
        }
        // refuse what cannot work now, rather than after a download
        let models = self.photo_repair()?;
        let faces = match &repair {
            Repair::RestoreFaces => Some(self.inner.face_finder.lock().clone().ok_or(AI_OFF)?),
            _ => None,
        };
        if let Repair::RemoveObject { marks } = &repair
            && marks.is_empty()
            && doc.selection.is_none()
        {
            return Err("Paint over what should go first, or select it.".into());
        }
        let over = doc.active;
        let seen = under(&doc, over)?.doc;
        let title = repair.title();
        let spec = if models.on_gpu() {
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
                let work = Work {
                    seen: &seen,
                    selection: doc.selection.as_ref(),
                    models: models.as_ref(),
                    ctx,
                };
                let raster = match (&repair, &faces) {
                    (Repair::RemoveObject { marks }, _) => work.remove_object(marks)?,
                    (Repair::RestoreFaces, Some(finder)) => work.restore_faces(finder.as_ref())?,
                    (Repair::RestoreFaces, None) => return Err(JobError::fatal(AI_OFF)),
                    (Repair::ReduceNoise, _) => work.reduce_noise()?,
                    (Repair::Colourise { which }, _) => work.colourise(*which)?,
                };
                ctx.checkpoint()?;
                let edit = AddRepair {
                    id: over,
                    repair: repair.clone(),
                    drawn: Some(Drawn {
                        raster,
                        stamp: look_stamp(&seen),
                    }),
                };
                me.run_ahead(&id, edit).map_err(JobError::fatal)?;
                // the new layer says it worked
                Ok(serde_json::json!({ "quiet": true }))
            },
        ))
    }
}

impl Work<'_> {
    fn picture(&self, rect: IRect) -> Result<ColorBuf, JobError> {
        seen_in(self.seen, rect).map_err(JobError::fatal)
    }

    /// a raster like the document's, `color` saying what each pixel in `rect` is: screen
    /// colour and coverage. what the picture itself has nothing of stays see through.
    fn layer(
        &self,
        out: &mut Raster,
        rect: IRect,
        color: impl Fn(i32, i32) -> ([f32; 3], f32) + Sync,
    ) {
        let depth = self.seen.depth;
        out.update(rect, |x, y, px| {
            let (c, a) = color(x, y);
            if a <= 0.0 {
                return;
            }
            // over what an earlier piece left here
            let under = px[3] * (1.0 - a);
            let all = a + under;
            for (to, v) in px[..3].iter_mut().zip(c) {
                let v = from_view(v, depth);
                *to = (v * a + *to * under) / all;
            }
            px[3] = all;
        });
    }

    fn remove_object(&self, marks: &[removal::RemoveMark]) -> Result<Raster, JobError> {
        let canvas = self.seen.canvas();
        let cover = if marks.is_empty() {
            self.selection
                .map(|s| GrayBuf::from_raster(s, s.content_bounds().intersect(&canvas)))
        } else {
            removal::marked(marks, canvas).map_err(JobError::fatal)?
        }
        .ok_or_else(|| JobError::fatal("The marks are all outside the picture."))?;
        let hole = Hole::new(&cover, canvas).map_err(JobError::fatal)?;
        let windows = removal::windows(&hole, canvas);
        let mut pic = self.picture(removal::looked_at(&windows, canvas))?;
        let something = |x: i32, y: i32| hole.alpha_at(x, y) > 0.0 && pic.get(x, y)[3] > 0.0;
        let r = hole.rect;
        if !(r.y..r.bottom()).any(|y| (r.x..r.right()).any(|x| something(x, y))) {
            return Err(JobError::fatal(
                "There is nothing there to remove on this layer or under it.",
            ));
        }
        let mut filler = self.models.hole_filler(self.ctx)?;
        self.ctx.set_message("Filling in what was behind it");
        removal::fill(&mut pic, &hole, &windows, filler.as_mut(), |done| {
            self.ctx
                .set_progress_steps(done as u64, windows.len() as u64);
            self.ctx.checkpoint()
        })?;
        let mut out = Raster::rgba(self.seen.depth);
        self.layer(&mut out, hole.rect, |x, y| {
            let [r, g, b, a] = pic.get(x, y);
            ([r, g, b], hole.alpha_at(x, y) * a)
        });
        Ok(out)
    }

    fn restore_faces(&self, finder: &dyn FaceFinder) -> Result<Raster, JobError> {
        let canvas = self.seen.canvas();
        let pic = self.picture(canvas)?;
        let size = (canvas.w, canvas.h);
        let mut faces = finder.find_faces(
            size,
            &|area, w, h| draw_area(&pic, area, w, h),
            MOST_FACES,
            self.ctx,
        )?;
        if faces.is_empty() {
            return Err(JobError::fatal(
                "No face was found in this picture. Faces need to look roughly towards the camera.",
            ));
        }
        if let Some(sel) = self.selection {
            faces.retain(|f| {
                let [x, y, w, h] = f.rect;
                sel.get((x + w / 2.0) as i32, (y + h / 2.0) as i32, 0) > 0.5
            });
            if faces.is_empty() {
                return Err(JobError::fatal(
                    "There is no face in the selection. Deselect to restore every face.",
                ));
            }
        }
        let mut model = self.models.face_restorer(self.ctx)?;
        let mut out = Raster::rgba(self.seen.depth);
        for (i, face) in faces.iter().enumerate() {
            self.ctx.set_progress_steps(i as u64, faces.len() as u64);
            self.ctx
                .set_message(format!("Face {} of {}", i + 1, faces.len()));
            self.ctx.checkpoint()?;
            if let Some(drawn) = restore::redraw(&pic, face, model.as_mut())? {
                self.layer(&mut out, drawn.rect, |x, y| {
                    let (c, share) = drawn.at(x, y);
                    (c, share * pic.get(x, y)[3])
                });
            }
        }
        Ok(out)
    }

    /// the whole picture, or the selected part of it, with the model's colours
    fn colourise(&self, which: Colouriser) -> Result<Raster, JobError> {
        let canvas = self.seen.canvas();
        let rect = self
            .selection
            .map_or(canvas, |s| s.content_bounds().intersect(&canvas));
        if rect.is_empty() {
            return Err(JobError::fatal("The selection is outside the picture."));
        }
        // the model sees the whole picture, which gives a part of it better colours
        let pic = self.picture(canvas)?;
        if pic.data.iter().all(|p| p[3] == 0) {
            return Err(JobError::fatal(
                "There is nothing to colour on this layer or under it.",
            ));
        }
        let chroma = self
            .models
            .colourise(which, &|w, h| cutout::draw_at(&pic, w, h), self.ctx)?;
        self.ctx.checkpoint()?;
        self.ctx.set_message("Painting the colours in");
        let mut out = Raster::rgba(self.seen.depth);
        self.layer(&mut out, rect, |x, y| {
            let [r, g, b, a] = pic.get(x, y);
            let share = self.selection.map_or(1.0, |s| s.get(x, y, 0));
            if a * share <= 0.0 {
                return ([0.0; 3], 0.0);
            }
            let u = (x - canvas.x) as f32 + 0.5;
            let v = (y - canvas.y) as f32 + 0.5;
            let ab = colour_at(&chroma, u / canvas.w as f32, v / canvas.h as f32);
            (recolour([r, g, b], ab), a * share)
        });
        Ok(out)
    }

    fn reduce_noise(&self) -> Result<Raster, JobError> {
        let canvas = self.seen.canvas();
        let rect = self
            .selection
            .map_or(canvas, |s| s.content_bounds().intersect(&canvas));
        if rect.is_empty() {
            return Err(JobError::fatal("The selection is outside the picture."));
        }
        let pic = self.picture(rect)?;
        if pic.data.iter().all(|p| p[3] == 0) {
            return Err(JobError::fatal(
                "There is nothing to clean up on this layer or under it.",
            ));
        }
        let depth = self.seen.depth;
        let mut out = Raster::rgba(depth);
        self.models.enlarge(
            UpscaleModel::Fast,
            Enlarge {
                width: rect.w,
                height: rect.h,
                by: 1,
                cut: &|t| {
                    let (x, y) = (rect.x + t.x as i32, rect.y + t.y as i32);
                    let part = IRect::new(x, y, t.width, t.height);
                    let wanted = self
                        .selection
                        .is_none_or(|s| s.read(part).iter().any(|v| *v > 0.0));
                    wanted.then(|| upscale::tile_in(&pic, part)).flatten()
                },
                rows: &mut |y, rows| {
                    let high = (rows.len() / 3) as u32 / rect.w;
                    let band = IRect::new(rect.x, rect.y + y as i32, rect.w, high);
                    // an earlier try with bigger tiles may have left something here
                    out.update(band, |_, _, px| px.fill(0.0));
                    self.layer(&mut out, band, |px, py| {
                        let i = ((py - band.y) as u32 * band.w + (px - band.x) as u32) as usize * 3;
                        let seen = pic.get(px, py);
                        // brighter than white is more than the model knows, so leave it be
                        let glows = depth == Depth::F32 && seen[..3].iter().any(|v| *v >= 1.0);
                        let share = self.selection.map_or(1.0, |s| s.get(px, py, 0));
                        let a = if glows { 0.0 } else { seen[3] * share };
                        ([rows[i], rows[i + 1], rows[i + 2]], a)
                    });
                },
            },
            [0.0, 1.0],
            self.ctx,
        )?;
        Ok(out)
    }
}

#[cfg(test)]
#[path = "repair_tests.rs"]
mod tests;
