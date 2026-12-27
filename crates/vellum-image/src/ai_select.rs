//! select subject and select sky. the models look at the picture as it shows, every
//! visible layer together, and the answer becomes an ordinary selection.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vellum_ai::{AiError, Matte, ObjectPicker};
use vellum_core::jobs::{JobContext, JobError};
use vellum_gpu::IRect;

use crate::commands::{self, Edit};
use crate::cutout::{self, content_stamp};
use crate::document::ImageDocument;
use crate::matte::{self, Refine};
use crate::raster::Depth;
use crate::selection::{ColorBuf, Combine, GrayBuf};
use crate::sky::{self, Grid};

/// how far the fit looks for hair and fur around a subject
const SUBJECT_HAIR: f32 = 0.4;
/// a sky has no hair, but leaves and wires against it need some reach
const SKY_HAIR: f32 = 0.25;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AiTarget {
    #[default]
    Subject,
    Sky,
}

impl AiTarget {
    pub fn title(self) -> &'static str {
        match self {
            Self::Subject => "Select subject",
            Self::Sky => "Select sky",
        }
    }
}

/// changes when the picture the model saw does: any layer's pixels or place, or how it is
/// shown. the selection does not count.
pub fn look_stamp(doc: &ImageDocument) -> u64 {
    let (state, _) = crate::format::describe(doc);
    let mut h = std::hash::DefaultHasher::new();
    (state.width, state.height).hash(&mut h);
    for layer in doc.all_layers() {
        layer.id.hash(&mut h);
        layer.visible.hash(&mut h);
        layer.opacity.to_bits().hash(&mut h);
        content_stamp(layer).hash(&mut h);
        if let Some(r) = layer.raster() {
            let b = r.content_bounds();
            (b.x, b.y, b.w, b.h).hash(&mut h);
        }
        layer
            .mask
            .as_ref()
            .map(|m| crate::format::stamp(&m.raster))
            .hash(&mut h);
    }
    h.finish()
}

/// the whole canvas as it shows, in screen values
pub fn composite(doc: &ImageDocument) -> Result<ColorBuf, String> {
    seen_in(doc, doc.canvas())
}

/// part of the canvas as it shows, in screen values
pub fn seen_in(doc: &ImageDocument, rect: IRect) -> Result<ColorBuf, String> {
    if !cutout::fits_in_memory(rect) {
        return Err("This picture is too big for that. Make the image smaller first.".into());
    }
    // groups and blend modes need the renderer, which a layer on its own does not
    let mut whole = doc.clone();
    whole.quick_mask = false;
    let mut buf = crate::flatten::colors(&whole, rect)?;
    in_screen_values(&mut buf, doc.depth);
    Ok(buf)
}

/// turns a document's own colour values into the ones a screen shows. only 32 bit
/// documents differ, being linear light.
pub fn in_screen_values(buf: &mut ColorBuf, depth: Depth) {
    if depth != Depth::F32 {
        return;
    }
    for p in &mut buf.data {
        for v in &mut p[..3] {
            let e = cutout::to_view(f32::from(*v) / 65535.0, Depth::F32);
            *v = (e.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
        }
    }
}

/// a model's small mask of the whole picture, fitted to the picture's own edges
fn fit(data: &[f32], w: u32, h: u32, pic: &ColorBuf, hair: f32) -> GrayBuf {
    let how = Refine {
        edge: 0.0,
        hair,
        scale: (pic.rect.w as f32 / w as f32)
            .max(pic.rect.h as f32 / h as f32)
            .max(1.0),
    };
    matte::refine(&matte::stretch(data, w, h, pic.rect), pic, how)
}

/// the subject the background remover's model found
pub fn subject(found: &Matte, pic: &ColorBuf) -> Result<GrayBuf, String> {
    if found.data.iter().all(|v| *v < 0.5) {
        return Err("No clear subject was found. Try Smart select and click it.".into());
    }
    Ok(fit(
        &found.data,
        found.width,
        found.height,
        pic,
        SUBJECT_HAIR,
    ))
}

const NO_SKY: &str = "No sky was found in this picture. Try Smart select or the magic wand.";

/// the sky, by colour and position with sam 2 checking the edges of it
pub fn sky(
    pic: &ColorBuf,
    picker: &dyn ObjectPicker,
    ctx: &JobContext,
) -> Result<GrayBuf, JobError> {
    let (w, h) = sky::grid_size(pic.rect.w, pic.rect.h);
    let grid = Grid::new(&cutout::draw_at(pic, w, h), w, h);
    // no sky at all should not cost a download and a slow look
    let coarse = grid.coarse().ok_or_else(|| JobError::fatal(NO_SKY))?;
    let seen = picker.look(&|w, h| cutout::draw_at(pic, w, h), ctx)?;
    ctx.checkpoint()?;
    ctx.set_message("Finding the sky");
    let clicks = grid.clicks(&coarse);
    let model = seen.pick(&clicks).map_err(|e: AiError| JobError::from(e))?;
    let settled = grid.settle(&coarse, model.as_ref());
    ctx.set_message("Fitting the edge");
    Ok(fit(&settled, w, h, pic, SKY_HAIR))
}

/// what a model found, ready to meet the selection
#[derive(Debug, Clone)]
pub struct AiFound {
    pub mask: Arc<GrayBuf>,
    pub stamp: u64,
}

/// select subject and select sky
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SelectAi {
    pub target: AiTarget,
    pub mode: Combine,
    /// what the model found. it runs in a job before the command does.
    #[serde(skip)]
    pub found: Option<AiFound>,
}

impl Edit for SelectAi {
    const KIND: &'static str = "image.select.ai";
    const TITLE: &'static str = "Select with AI";
    const DESCRIPTION: &'static str = "Select the subject or the sky.";

    fn name(&self) -> String {
        self.target.title().to_owned()
    }

    fn run(&mut self, doc: &mut ImageDocument) -> Result<(), String> {
        let title = self.target.title();
        let found = self.found.as_ref().ok_or_else(|| {
            format!("{title} needs the AI model, so run it from the Select menu.")
        })?;
        if look_stamp(doc) != found.stamp {
            return Err(format!(
                "The picture changed while the model looked at it. Run {title} again."
            ));
        }
        commands::apply_mask(doc, found.mask.to_raster(doc.canvas()), self.mode);
        Ok(())
    }
}
