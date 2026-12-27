//! portrait blur, as a job: the model works out the depth of a layer's pixels and the
//! blur is added as a smart filter.

use std::collections::BTreeMap;
use std::sync::Arc;

use vellum_ai::{DepthFinder, DepthMap};
use vellum_core::jobs::{JobContext, JobError, JobId, JobSpec};
use vellum_gpu::{IRect, ParamValue};

use super::ImageService;
use super::repair::AI_OFF;
use crate::ai_select::in_screen_values;
use crate::cutout;
use crate::document::{ImageDocument, LayerId};
use crate::matte::{self, Refine};
use crate::portrait::{self, AddDepthBlur, DepthFound};
use crate::selection::{ColorBuf, GrayBuf};
use crate::smart::SmartObject;

/// the focus starts on what is nearer than all but this share of the picture
const SUBJECT: f32 = 0.05;

impl ImageService {
    /// gives the service the model that works out depth. without it portrait blur says
    /// that the ai tools are off.
    pub fn set_depth_finder(&self, finder: Arc<dyn DepthFinder>) {
        *self.inner.depth.lock() = Some(finder);
    }

    /// adds a portrait blur to a layer (the active one if none is named), in a job. the
    /// focus starts on the nearest subject.
    pub fn portrait_blur(&self, id: &str, layer: Option<LayerId>) -> Result<JobId, String> {
        let doc = self.read(id, ImageDocument::clone)?;
        if doc.loading.is_some() {
            return Err("The picture is still opening.".into());
        }
        // refuse what cannot work now, rather than after a download
        let layer = layer.or(doc.active).ok_or("Pick a layer first.")?;
        let object = portrait::object_of(&doc, Some(layer))?;
        let known = object.depth.is_some();
        let finder = self.inner.depth.lock().clone();
        if !known && finder.is_none() {
            return Err(AI_OFF.to_owned());
        }
        let spec = if finder.as_ref().is_some_and(|f| f.on_gpu()) {
            JobSpec::gpu("Portrait blur")
        } else {
            JobSpec::cpu("Portrait blur")
        };
        let me = self.clone();
        let id = id.to_owned();
        Ok(self.app().jobs.submit(
            spec.owned_by(id.clone()),
            move |ctx: &JobContext| -> Result<serde_json::Value, JobError> {
                ctx.checkpoint()?;
                let edit = match &finder {
                    Some(finder) if !known => {
                        with_depth(&object, &doc, layer, finder.as_ref(), ctx)?
                    }
                    _ => AddDepthBlur {
                        id: Some(layer),
                        params: BTreeMap::new(),
                        depth: None,
                    },
                };
                ctx.checkpoint()?;
                me.run_ahead(&id, edit).map_err(JobError::fatal)?;
                Ok(serde_json::json!({ "quiet": true }))
            },
        ))
    }
}

/// the edit that adds the blur, with the depth the model found
fn with_depth(
    object: &SmartObject,
    doc: &ImageDocument,
    layer: LayerId,
    finder: &dyn DepthFinder,
    ctx: &JobContext,
) -> Result<AddDepthBlur, JobError> {
    ctx.set_message("Reading the layer");
    let rect = IRect::of_size(object.width, object.height);
    if !cutout::fits_in_memory(rect) {
        return Err(JobError::fatal(
            "This picture is too big for that. Make the image smaller first.",
        ));
    }
    let mut pic = ColorBuf::from_raster(&object.source, rect);
    in_screen_values(&mut pic, doc.depth);
    let map = finder.find_depth((rect.w, rect.h), &|w, h| cutout::draw_at(&pic, w, h), ctx)?;
    ctx.checkpoint()?;
    ctx.set_message("Fitting the edges");
    let fitted = fit(&map, &pic);
    let raster = fitted
        .to_raster(rect)
        .ok_or_else(|| JobError::fatal("The layer is empty."))?;
    let (nearest, centre) = subject(&fitted);
    let mut params = BTreeMap::new();
    params.insert(
        "radius".into(),
        ParamValue::Float(portrait::usual_radius(rect.w, rect.h)),
    );
    params.insert("focus".into(), ParamValue::Float(nearest * 100.0));
    let [a, b, c, d, e, f] = object.transform;
    let [u, v] = centre;
    params.insert(
        "point".into(),
        ParamValue::Point([a * u + c * v + e, b * u + d * v + f]),
    );
    Ok(AddDepthBlur {
        id: Some(layer),
        params,
        depth: Some(DepthFound {
            raster,
            stamp: portrait::source_stamp(doc, layer),
        }),
    })
}

/// the model's small map stretched over the picture and snapped to its edges
fn fit(map: &DepthMap, pic: &ColorBuf) -> GrayBuf {
    let how = Refine {
        edge: 0.0,
        hair: 0.0,
        scale: (pic.rect.w as f32 / map.width as f32)
            .max(pic.rect.h as f32 / map.height as f32)
            .max(1.0),
    };
    let stretched = matte::stretch(&map.data, map.width, map.height, pic.rect);
    matte::refine(&stretched, pic, how)
}

/// the depth of the nearest thing that is more than a speck, and the middle of it
fn subject(depth: &GrayBuf) -> (f32, [f32; 2]) {
    let mut counts = [0usize; 256];
    for v in &depth.data {
        counts[(v.clamp(0.0, 1.0) * 255.0) as usize] += 1;
    }
    let want = (depth.data.len() as f32 * SUBJECT) as usize;
    let mut seen = 0;
    let level = (0..256)
        .rev()
        .find(|&i| {
            seen += counts[i];
            seen > want
        })
        .unwrap_or(0);
    let nearest = level as f32 / 255.0;
    let w = depth.rect.w.max(1) as usize;
    let (mut x, mut y, mut n) = (0.0, 0.0, 0.0);
    for (i, v) in depth.data.iter().enumerate() {
        if *v >= nearest {
            x += (i % w) as f64;
            y += (i / w) as f64;
            n += 1.0;
        }
    }
    let at = |sum: f64| (sum / f64::max(n, 1.0)) as f32 + 0.5;
    (nearest, [at(x), at(y)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_focus_starts_on_the_nearest_thing_that_is_not_a_speck() {
        let mut depth = GrayBuf::new(IRect::new(0, 0, 100, 100));
        depth.data.fill(0.2);
        // one very near pixel, and a near square a tenth of the picture
        depth.data[0] = 1.0;
        for y in 40..70 {
            for x in 10..50 {
                depth.data[y * 100 + x] = 0.8;
            }
        }
        let (nearest, centre) = subject(&depth);
        assert!((nearest - 0.8).abs() < 0.01, "{nearest}");
        assert!((centre[0] - 30.0).abs() < 1.0 && (centre[1] - 55.0).abs() < 1.0);
    }
}
