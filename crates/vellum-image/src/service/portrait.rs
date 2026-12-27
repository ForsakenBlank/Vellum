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

/// the narrowest and widest sharp range a new blur starts with, in percent
const RANGE: (f32, f32) = (20.0, 60.0);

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
    let found = subject(&fitted);
    let mut params = BTreeMap::new();
    params.insert(
        "radius".into(),
        ParamValue::Float(portrait::usual_radius(rect.w, rect.h)),
    );
    params.insert("focus".into(), ParamValue::Float(found.depth * 100.0));
    params.insert("range".into(), ParamValue::Float(found.range));
    let [a, b, c, d, e, f] = object.transform;
    let [u, v] = found.centre;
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

/// where the focus should start: on the subject, meaning the nearer of the two groups the
/// picture's depths fall into
#[derive(Debug, Clone, Copy)]
struct Subject {
    /// its middle depth, 0 to 1
    depth: f32,
    /// a sharp range that takes in nearly all of it, in percent
    range: f32,
    /// its middle, in the picture's pixels
    centre: [f32; 2],
}

/// the level that best splits a histogram into a near group and a far one (otsu)
fn split(counts: &[usize; 256]) -> usize {
    let all: f64 = counts.iter().map(|&c| c as f64).sum();
    let total: f64 = counts
        .iter()
        .enumerate()
        .map(|(i, &c)| i as f64 * c as f64)
        .sum();
    let (mut under, mut sum, mut best) = (0.0, 0.0, (0.0, 0));
    for (i, &c) in counts.iter().enumerate() {
        under += c as f64;
        sum += i as f64 * c as f64;
        let over = all - under;
        if under == 0.0 || over == 0.0 {
            continue;
        }
        let apart = sum / under - (total - sum) / over;
        let score = under * over * apart * apart;
        if score > best.0 {
            best = (score, i + 1);
        }
    }
    best.1
}

/// the level with `share` of the pixels from `from` up below it
fn level_at(counts: &[usize; 256], from: usize, share: f32) -> f32 {
    let near: usize = counts[from..].iter().sum();
    let want = (near as f32 * share) as usize;
    let mut seen = 0;
    let found = (from..256).find(|&i| {
        seen += counts[i];
        seen > want
    });
    found.unwrap_or(255) as f32 / 255.0
}

fn subject(depth: &GrayBuf) -> Subject {
    let mut counts = [0usize; 256];
    for v in &depth.data {
        counts[(v.clamp(0.0, 1.0) * 255.0).round() as usize] += 1;
    }
    let from = split(&counts).min(255);
    let middle = level_at(&counts, from, 0.5);
    let back = level_at(&counts, from, 0.03);
    let range = ((middle - back) * 200.0 + 6.0)
        .clamp(RANGE.0, RANGE.1)
        .round();
    let edge = (from as f32 - 0.5) / 255.0;
    let w = depth.rect.w.max(1) as usize;
    let (mut x, mut y, mut n) = (0.0, 0.0, 0.0);
    for (i, v) in depth.data.iter().enumerate() {
        if *v >= edge {
            x += (i % w) as f64;
            y += (i / w) as f64;
            n += 1.0;
        }
    }
    let at = |sum: f64| (sum / f64::max(n, 1.0)) as f32 + 0.5;
    Subject {
        depth: middle,
        range,
        centre: [at(x), at(y)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a far background with a subject a tenth of the picture or so, whose parts are not
    /// all equally near
    fn scene() -> GrayBuf {
        let mut depth = GrayBuf::new(IRect::new(0, 0, 100, 100));
        depth.data.fill(0.1);
        // one very near speck
        depth.data[0] = 1.0;
        for y in 40..70 {
            for x in 10..50 {
                depth.data[y * 100 + x] = if y < 50 { 0.75 } else { 0.85 };
            }
        }
        depth
    }

    #[test]
    fn the_focus_starts_on_the_subject_and_its_range_takes_all_of_it() {
        let found = subject(&scene());
        assert!((found.depth - 0.85).abs() < 0.01, "{found:?}");
        // the farther part of the subject, 10 below the middle, is inside half the range
        assert!(found.range / 2.0 >= 10.0, "{found:?}");
        assert!((found.centre[0] - 30.0).abs() < 1.0 && (found.centre[1] - 55.0).abs() < 1.0);
    }

    #[test]
    fn a_flat_picture_still_has_a_focus() {
        let mut depth = GrayBuf::new(IRect::new(0, 0, 10, 10));
        depth.data.fill(0.5);
        let found = subject(&depth);
        assert!((found.depth - 0.5).abs() < 0.01, "{found:?}");
        assert_eq!(found.range, RANGE.0);
    }
}
