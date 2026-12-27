//! portrait blur: a smart filter that reads a depth map of the smart object's own
//! pixels. the map is kept with the object, so the focus, the blur and everything else can
//! be changed, hidden or removed later without running the model again.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use vellum_gpu::{BlendMode, IRect, ParamValue};

use crate::commands::Edit;
use crate::document::{Content, ImageDocument, LayerId};
use crate::layer_ops::ConvertToSmart;
use crate::raster::{Depth, Raster};
use crate::smart::{SmartFilter, SmartObject};

/// the render node
pub const KIND: &str = "effect.depth_blur";
/// what the layers panel calls it by
pub const ENTRY: &str = "depth_blur";

/// the blur and sharp range a new portrait blur starts with
const RANGE: f32 = 20.0;

/// a blur that suits a picture this many pixels across
pub fn usual_radius(width: u32, height: u32) -> f32 {
    (width.max(height) as f32 * 0.012).round().clamp(4.0, 80.0)
}

/// the layer a portrait blur would go on, if it can have one
fn blurrable(doc: &ImageDocument, id: Option<LayerId>) -> Result<LayerId, String> {
    let id = id.or(doc.active).ok_or("Pick a layer first.")?;
    let layer = doc.layer(id).ok_or("That layer is gone.")?;
    match layer.content {
        Content::Pixels(_) | Content::Smart(_) => Ok(id),
        _ => Err(format!(
            "Portrait blur works on a photo. {} is not a picture layer or smart object.",
            layer.name
        )),
    }
}

/// the layer's smart object, or the one it would turn into
pub fn object_of(doc: &ImageDocument, id: Option<LayerId>) -> Result<SmartObject, String> {
    let id = blurrable(doc, id)?;
    let of = |d: &ImageDocument| d.layer(id).and_then(|l| l.smart().cloned());
    if let Some(found) = of(doc) {
        return Ok(found);
    }
    let mut copy = doc.clone();
    ConvertToSmart { id: Some(id) }.run(&mut copy)?;
    of(&copy).ok_or_else(|| "That layer could not be kept as a smart object.".to_owned())
}

/// changes when the pixels a depth map is made from do: the layer's own, or the ones its
/// smart object keeps
pub fn source_stamp(doc: &ImageDocument, id: LayerId) -> u64 {
    match doc.layer(id).map(|l| &l.content) {
        Some(Content::Pixels(r)) => crate::format::stamp(r),
        Some(Content::Smart(s)) => crate::format::stamp(&s.source),
        _ => 0,
    }
}

/// a depth map a model made, in the smart object's own pixels
#[derive(Debug, Clone)]
pub struct DepthFound {
    pub raster: Raster,
    /// [`source_stamp`] of the pixels it was made from
    pub stamp: u64,
}

/// adds a portrait blur to a layer, turning it into a smart object first if it is not one
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AddDepthBlur {
    pub id: Option<LayerId>,
    pub params: BTreeMap<String, ParamValue>,
    /// what the model found. it runs in a job before the command does.
    #[serde(skip)]
    pub depth: Option<DepthFound>,
}

impl Edit for AddDepthBlur {
    const KIND: &'static str = "image.smart.depth_blur";
    const TITLE: &'static str = "Portrait blur";
    const DESCRIPTION: &'static str = "Blur the background of a photo like a wide lens would.";

    fn run(&mut self, doc: &mut ImageDocument) -> Result<(), String> {
        let id = blurrable(doc, self.id)?;
        if self
            .depth
            .as_ref()
            .is_some_and(|d| d.stamp != source_stamp(doc, id))
        {
            return Err(
                "The layer changed while the model looked at it. Run Portrait blur again.".into(),
            );
        }
        if doc.layer(id).is_some_and(|l| l.smart().is_none()) {
            ConvertToSmart { id: Some(id) }.run(doc)?;
        }
        let object = doc
            .layer_mut(id)
            .and_then(|l| l.smart_mut())
            .ok_or("That layer is gone.")?;
        if let Some(found) = &self.depth {
            object.depth = Some(found.raster.clone());
        } else if object.depth.is_none() {
            return Err("Portrait blur needs the AI model, so run it from the Filter menu.".into());
        }
        if object.filters.iter().all(|f| f.kind != KIND) {
            let fid = object.next_filter.max(1);
            object.next_filter = fid + 1;
            let mut params = self.params.clone();
            params
                .entry("range".into())
                .or_insert(ParamValue::Float(RANGE));
            object.filters.push(SmartFilter {
                id: fid,
                entry: ENTRY.into(),
                kind: KIND.into(),
                params,
                visible: true,
                opacity: 1.0,
                blend: BlendMode::Normal,
            });
            if object.filter_mask.is_none() {
                object.filter_mask = Some(Raster::gray(Depth::U8, 1.0));
            }
        }
        doc.active = Some(id);
        Ok(())
    }
}

/// where a point of the document lands in the smart object's own pixels
fn in_source(object: &SmartObject, x: f32, y: f32) -> Option<[f32; 2]> {
    let [a, b, c, d, e, f] = object.transform;
    let det = a * d - b * c;
    if det.abs() < 1e-9 {
        return None;
    }
    let (x, y) = (x - e, y - f);
    Some([(d * x - c * y) / det, (a * y - b * x) / det])
}

/// the depth under a point of the document: the middle value of the pixels around it, so
/// a speck does not decide
pub fn depth_at(object: &SmartObject, x: f32, y: f32) -> Option<f32> {
    let depth = object.depth.as_ref()?;
    let [u, v] = in_source(object, x, y)?;
    let (w, h) = (object.width as f32, object.height as f32);
    if u < 0.0 || v < 0.0 || u >= w || v >= h {
        return None;
    }
    let area = IRect::new(u as i32 - 4, v as i32 - 4, 9, 9)
        .intersect(&IRect::of_size(object.width, object.height));
    let mut near = depth.read(area);
    near.sort_by(f32::total_cmp);
    near.get(near.len() / 2).copied()
}

/// focuses a portrait blur on whatever is at a point of the picture
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FocusDepthBlur {
    pub id: Option<LayerId>,
    pub filter: u32,
    pub x: f32,
    pub y: f32,
}

impl Edit for FocusDepthBlur {
    const KIND: &'static str = "image.smart.depth_focus";
    const TITLE: &'static str = "Set focus";
    const DESCRIPTION: &'static str = "Focus a portrait blur on a point of the picture.";

    fn run(&mut self, doc: &mut ImageDocument) -> Result<(), String> {
        let id = blurrable(doc, self.id)?;
        let object = doc
            .layer_mut(id)
            .and_then(|l| l.smart_mut())
            .ok_or("That layer has no portrait blur.")?;
        let depth =
            depth_at(object, self.x, self.y).ok_or("Click on the picture the blur is on.")?;
        let filter = object
            .filters
            .iter_mut()
            .find(|f| f.id == self.filter && f.kind == KIND)
            .ok_or("That filter is gone.")?;
        filter
            .params
            .insert("focus".into(), ParamValue::Float(depth * 100.0));
        filter
            .params
            .insert("point".into(), ParamValue::Point([self.x, self.y]));
        Ok(())
    }
}

#[cfg(test)]
#[path = "portrait_tests.rs"]
mod tests;
