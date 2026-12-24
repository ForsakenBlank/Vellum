//! objects picked by pointing at them: what the model answers, turned into an outline to
//! show while the pointer moves and into a mask that fits the picture once it is clicked.
//!
//! the model's mask is small (256 pixels square for segment anything) and covers the whole
//! layer. the outline comes straight from it, so it is quick; the mask is stretched to the
//! layer's size and fitted to the picture's own edges like a cutout's.

use std::sync::Arc;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use vellum_ai::ObjectMask;
use vellum_gpu::IRect;

use crate::commands::{self, Edit};
use crate::cutout::{content_stamp, fits_in_memory, pixels_in};
use crate::document::{Content, ImageDocument, Layer, LayerId};
use crate::matte::{self, Refine};
use crate::selection::{Combine, GrayBuf};

pub(crate) const NEEDS_MODEL: &str =
    "Picking an object needs the AI model, so click it with the tool itself.";

/// the object a model picked in a layer
#[derive(Debug, Clone)]
pub struct FoundObject {
    pub mask: Arc<ObjectMask>,
    /// the pixels it was found in, and the part of the document they cover
    pub stamp: u64,
    pub rect: IRect,
}

/// the layer to pick objects in, or why it cannot be
pub fn pointable(doc: &ImageDocument, id: LayerId) -> Result<&Layer, String> {
    let layer = doc.layer(id).ok_or("That layer is gone.")?;
    match &layer.content {
        Content::Group { .. } => Err(
            "Objects are picked in one layer at a time. Pick a layer inside the group first."
                .into(),
        ),
        Content::Adjustment(_) | Content::Fill(_) => Err(format!(
            "{} has no picture in it. Pick the layer with the photo first.",
            layer.name
        )),
        _ if layer.bounds().is_empty() => Err(format!(
            "{} is empty, so there are no objects in it.",
            layer.name
        )),
        _ if !fits_in_memory(layer.bounds()) => {
            Err("This layer is too big to find objects in. Make the image smaller first.".into())
        }
        _ => Ok(layer),
    }
}

/// where a document point is in a layer, 0 to 1 across and down
pub fn share_of(rect: IRect, at: [f32; 2]) -> [f32; 2] {
    [
        (at[0] - rect.x as f32) / rect.w.max(1) as f32,
        (at[1] - rect.y as f32) / rect.h.max(1) as f32,
    ]
}

/// the object's edge as closed loops in document pixels, holes included
pub fn outline(mask: &ObjectMask, rect: IRect) -> Vec<Vec<[f32; 2]>> {
    let (kx, ky) = (
        rect.w as f32 / mask.width as f32,
        rect.h as f32 / mask.height as f32,
    );
    contours(&mask.logits, mask.width as usize, mask.height as usize)
        .into_iter()
        .map(|l| {
            l.into_iter()
                .map(|[x, y]| [rect.x as f32 + x * kx, rect.y as f32 + y * ky])
                .collect()
        })
        .collect()
}

/// the lines where a grid of values crosses 0, by marching squares: between two cells the
/// line runs where the values say it should, so a small grid still gives a smooth outline.
/// loops have the positive side on their right.
fn contours(values: &[f32], w: usize, h: usize) -> Vec<Vec<[f32; 2]>> {
    if w == 0 || h == 0 || values.len() < w * h {
        return Vec::new();
    }
    // one ring of cells around the grid, outside wherever the grid ends inside, so that
    // every loop closes and runs along the grid's border there
    let (pw, ph) = (w + 2, h + 2);
    let value = |x: usize, y: usize| {
        let v = values[(y.clamp(1, h) - 1) * w + x.clamp(1, w) - 1];
        let ring = x == 0 || y == 0 || x > w || y > h;
        if ring { -v.abs().max(1e-6) } else { v }
    };
    const NONE: u32 = u32::MAX;
    // a crossing is named by the side it is on: twice the cell at its start, plus one for
    // the sides that go down
    let side = |x: usize, y: usize, down: bool| (2 * (y * pw + x) + usize::from(down)) as u32;
    let mut next = vec![NONE; 2 * pw * ph];
    let mut starts = Vec::new();
    for y in 0..ph - 1 {
        for x in 0..pw - 1 {
            // clockwise from the top left, with the side after each corner
            let corners = [
                value(x, y),
                value(x + 1, y),
                value(x + 1, y + 1),
                value(x, y + 1),
            ];
            let sides = [
                side(x, y, false),
                side(x + 1, y, true),
                side(x, y + 1, false),
                side(x, y, true),
            ];
            let inside = corners.map(|v| v > 0.0);
            let leaves = |i: usize| inside[i] && !inside[(i + 1) % 4];
            let enters = |i: usize| !inside[i] && inside[(i + 1) % 4];
            // where opposite corners are inside, the middle says whether they join up
            let joined = corners.iter().sum::<f32>() > 0.0;
            for i in (0..4).filter(|i| leaves(*i)) {
                let step = if joined { 1 } else { 3 };
                let to = (1..4).map(|n| (i + n * step) % 4).find(|j| enters(*j));
                if let Some(j) = to {
                    next[sides[i] as usize] = sides[j];
                    starts.push(sides[i]);
                }
            }
        }
    }
    let point = |s: u32| {
        let (at, down) = (s as usize / 2, s % 2 == 1);
        let (x, y) = (at % pw, at / pw);
        let a = value(x, y);
        let b = if down {
            value(x, y + 1)
        } else {
            value(x + 1, y)
        };
        let t = a / (a - b);
        let (x, y) = if down {
            (x as f32, y as f32 + t)
        } else {
            (x as f32 + t, y as f32)
        };
        // a cell's value sits in its middle, and the ring moved everything by one
        [
            (x - 0.5).clamp(0.0, w as f32),
            (y - 0.5).clamp(0.0, h as f32),
        ]
    };
    let mut loops = Vec::new();
    for s in starts {
        let mut line = Vec::new();
        let mut at = s;
        while next[at as usize] != NONE {
            line.push(point(at));
            at = std::mem::replace(&mut next[at as usize], NONE);
        }
        if line.len() >= 3 {
            loops.push(line);
        }
    }
    loops
}

/// how steeply the model's answer turns from out to in. it moves by several units from one
/// of its cells to the next at a clear edge.
const UNSURE: f32 = 0.5;
/// the fit leaves a faint fringe; this takes it off and keeps the edge smooth
const CRISP: f32 = -0.3;

/// how much each pixel belongs to the object, fitted to the edges in the picture. only
/// covers the part of the layer the object is in.
pub fn cover(doc: &ImageDocument, layer: &Layer, found: &FoundObject) -> Result<GrayBuf, String> {
    if content_stamp(layer) != found.stamp {
        return Err("The layer changed while the object was being picked. Click it again.".into());
    }
    let (mask, rect) = (&found.mask, found.rect);
    let (kx, ky) = (
        rect.w as f32 / mask.width as f32,
        rect.h as f32 / mask.height as f32,
    );
    let cells = mask
        .logits
        .iter()
        .enumerate()
        .filter(|(_, v)| **v > 0.0)
        .map(|(i, _)| (i as u32 % mask.width, i as u32 / mask.width))
        .fold(None, |b: Option<[u32; 4]>, (x, y)| {
            let [x0, y0, x1, y1] = b.unwrap_or([x, y, x, y]);
            Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)])
        });
    let Some([x0, y0, x1, y1]) = cells else {
        return Ok(GrayBuf::new(IRect::EMPTY));
    };
    let scale = kx.max(ky);
    // room for the edge to move, and for the fit to see what is on the other side of it
    let area = IRect::from_corners(
        rect.x + (x0 as f32 * kx) as i32,
        rect.y + (y0 as f32 * ky) as i32,
        rect.x + ((x1 + 1) as f32 * kx).ceil() as i32,
        rect.y + ((y1 + 1) as f32 * ky).ceil() as i32,
    )
    .expand((scale * 4.0).ceil() as i32 + 2)
    .intersect(&rect);
    let mut out = matte::stretch_part(&mask.logits, mask.width, mask.height, rect, area);
    // a click asks for all of an object, so what the model was unsure about counts as in or
    // out rather than leaving a ghost of itself half selected
    out.data
        .par_iter_mut()
        .for_each(|v| *v = (*v * UNSURE + 0.5).clamp(0.0, 1.0));
    let how = Refine {
        edge: CRISP,
        hair: 0.0,
        scale,
    };
    Ok(matte::refine(&out, &pixels_in(doc, layer, area)?, how))
}

/// selects the object at a point
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SelectObject {
    /// the layer to look in, the active one when left out
    pub id: Option<LayerId>,
    /// the click, in document pixels
    pub at: [f32; 2],
    pub mode: Combine,
    /// the object the model picked before the command ran
    #[serde(skip)]
    pub found: Option<FoundObject>,
}

impl Edit for SelectObject {
    const KIND: &'static str = "image.select.object";
    const TITLE: &'static str = "Smart select";
    const DESCRIPTION: &'static str = "Select the object at a point.";
    fn run(&mut self, doc: &mut ImageDocument) -> Result<(), String> {
        let id = self.id.or(doc.active).ok_or("Pick a layer first.")?;
        let found = self.found.as_ref().ok_or(NEEDS_MODEL)?;
        let cover = cover(doc, pointable(doc, id)?, found)?;
        commands::apply_mask(doc, cover.to_raster(doc.canvas()), self.mode);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raster::{Depth, Raster};

    /// a mask whose logits come from the distance to an edge, like the model's
    fn mask(w: u32, h: u32, f: impl Fn(f32, f32) -> f32) -> ObjectMask {
        ObjectMask {
            width: w,
            height: h,
            logits: (0..w * h)
                .map(|i| f((i % w) as f32 + 0.5, (i / w) as f32 + 0.5))
                .collect(),
            score: 1.0,
        }
    }

    fn disc(cx: f32, cy: f32, r: f32) -> impl Fn(f32, f32) -> f32 {
        move |x, y| r - (x - cx).hypot(y - cy)
    }

    /// positive when the loop runs clockwise on screen
    fn area(l: &[[f32; 2]]) -> f32 {
        (0..l.len())
            .map(|i| {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                (a[0] * b[1] - b[0] * a[1]) / 2.0
            })
            .sum()
    }

    #[test]
    fn a_small_mask_gives_a_smooth_outline_at_the_layers_size() {
        let m = mask(32, 32, disc(16.0, 16.0, 8.0));
        // the layer is twice as wide as it is high, and not at the corner
        let loops = outline(&m, IRect::new(100, 50, 640, 320));
        assert_eq!(loops.len(), 1);
        for [x, y] in &loops[0] {
            let r = ((x - 420.0) / 20.0).hypot((y - 210.0) / 10.0);
            assert!((r - 8.0).abs() < 0.05, "{x},{y} is {r} cells out");
        }
        let round = std::f32::consts::PI * 160.0 * 80.0;
        assert!((area(&loops[0]) / round - 1.0).abs() < 0.02);
    }

    #[test]
    fn holes_run_the_other_way_round() {
        let ring = |x: f32, y: f32| 3.0 - ((x - 16.0).hypot(y - 16.0) - 9.0).abs();
        let mut areas: Vec<f32> = outline(&mask(32, 32, ring), IRect::of_size(32, 32))
            .iter()
            .map(|l| area(l))
            .collect();
        areas.sort_by(f32::total_cmp);
        assert_eq!(areas.len(), 2);
        assert!(areas[0] < -100.0 && areas[1] > 400.0, "{areas:?}");
    }

    #[test]
    fn an_object_cut_off_by_the_border_is_closed_along_it() {
        let loops = outline(&mask(16, 16, |x, _| 6.0 - x), IRect::of_size(160, 160));
        assert_eq!(loops.len(), 1);
        assert!((area(&loops[0]) - 60.0 * 160.0).abs() < 60.0);
        let everything = outline(&mask(16, 16, |_, _| 4.0), IRect::of_size(160, 160));
        assert!((area(&everything[0]) - 160.0 * 160.0).abs() < 60.0);
        assert!(outline(&mask(16, 16, |_, _| -4.0), IRect::of_size(160, 160)).is_empty());
    }

    #[test]
    fn corners_that_touch_join_up_only_if_the_middle_is_inside() {
        let at = |a: f32, b: f32| ObjectMask {
            width: 2,
            height: 2,
            logits: vec![a, b, b, a],
            score: 1.0,
        };
        let rect = IRect::of_size(2, 2);
        assert_eq!(outline(&at(3.0, -1.0), rect).len(), 1);
        assert_eq!(outline(&at(1.0, -3.0), rect).len(), 2);
    }

    const SIZE: u32 = 256;
    const R: f32 = 60.0;

    /// a sharp red disc in the middle of a green layer
    fn photo() -> (ImageDocument, LayerId) {
        let mut doc = ImageDocument::new("t", SIZE, SIZE, Depth::U8, Some([1.0; 4]));
        let id = doc.layers[0].id;
        doc.layer_mut(id)
            .and_then(Layer::raster_mut)
            .unwrap()
            .update(IRect::of_size(SIZE, SIZE), |x, y, px| {
                let c = if inside(x, y) {
                    [0.9, 0.1, 0.1, 1.0]
                } else {
                    [0.1, 0.7, 0.2, 1.0]
                };
                px.copy_from_slice(&c);
            });
        doc.active = Some(id);
        (doc, id)
    }

    fn inside(x: i32, y: i32) -> bool {
        (x as f32 + 0.5 - 128.0).hypot(y as f32 + 0.5 - 128.0) < R
    }

    /// the disc as a model eight times smaller than the picture sees it
    fn found(doc: &ImageDocument, id: LayerId, at: f32, r: f32) -> FoundObject {
        let edge = disc(at / 8.0, 16.0, r / 8.0);
        let layer = doc.layer(id).unwrap();
        FoundObject {
            mask: Arc::new(mask(32, 32, |x, y| edge(x, y) * 4.0)),
            stamp: content_stamp(layer),
            rect: layer.bounds(),
        }
    }

    #[test]
    fn the_mask_snaps_to_the_edges_in_the_picture() {
        let (doc, id) = photo();
        // the model is off by three pixels all round
        let found = found(&doc, id, 128.0, R + 3.0);
        let cover = cover(&doc, doc.layer(id).unwrap(), &found).unwrap();
        assert!(cover.rect.w < SIZE, "only the part with the object in it");
        let wrong = (0..SIZE as i32)
            .flat_map(|y| (0..SIZE as i32).map(move |x| (x, y)))
            .filter(|&(x, y)| (cover.get(x, y) > 0.5) != inside(x, y))
            .count();
        // three pixels all round would be over a thousand
        assert!(wrong < 60, "{wrong} pixels are on the wrong side");
    }

    fn select(doc: &mut ImageDocument, id: LayerId, at: f32, mode: Combine) {
        SelectObject {
            id: Some(id),
            at: [at, 128.0],
            mode,
            found: Some(found(doc, id, at, 20.0)),
        }
        .run(doc)
        .unwrap();
    }

    #[test]
    fn objects_meet_the_selection_like_any_other_tool() {
        let (mut doc, id) = photo();
        // one colour, so the fit has no edges to pull the masks to
        doc.layer_mut(id).unwrap().content =
            Content::Pixels(Raster::from_rgba8(SIZE, SIZE, &[128; 262_144], Depth::U8));
        let on = |doc: &ImageDocument, x: i32| doc.selected(x, 128) > 0.5;
        select(&mut doc, id, 60.0, Combine::Add);
        assert!(on(&doc, 60) && !on(&doc, 180));
        select(&mut doc, id, 180.0, Combine::Add);
        assert!(on(&doc, 60) && on(&doc, 180) && !on(&doc, 120));
        select(&mut doc, id, 60.0, Combine::Subtract);
        assert!(!on(&doc, 60) && on(&doc, 180));
        select(&mut doc, id, 60.0, Combine::Replace);
        assert!(on(&doc, 60) && !on(&doc, 180));
        select(&mut doc, id, 180.0, Combine::Intersect);
        assert!(!doc.has_selection());
    }

    #[test]
    fn a_changed_layer_and_a_replay_without_the_model_are_refused() {
        let (mut doc, id) = photo();
        let stale = found(&doc, id, 128.0, R);
        doc.layer_mut(id)
            .and_then(Layer::raster_mut)
            .unwrap()
            .update(IRect::of_size(9, 9), |_, _, px| px[0] = 0.5);
        let mut edit = SelectObject {
            found: Some(stale),
            ..Default::default()
        };
        assert!(edit.run(&mut doc).unwrap_err().contains("changed"));
        edit.found = None;
        assert_eq!(edit.run(&mut doc).unwrap_err(), NEEDS_MODEL);
    }

    #[test]
    fn layers_without_a_picture_are_refused_with_a_reason() {
        let (mut doc, id) = photo();
        assert!(pointable(&doc, id).is_ok());
        doc.layer_mut(id).unwrap().content = Content::Pixels(Raster::rgba(Depth::U8));
        assert!(pointable(&doc, id).unwrap_err().contains("is empty"));
        let group = doc.new_id();
        doc.layers.push(Layer::group(group, "Things", Vec::new()));
        assert!(pointable(&doc, group).unwrap_err().contains("inside"));
    }
}
