//! sky replacement. the selected sky gets a new picture on layers of its own: a group
//! masked to the old sky, holding the new one as a smart object that can be moved and
//! scaled, and under it a curves layer that leans the rest of the photo towards the new
//! sky's colour. nothing in the photo itself changes.

use serde::{Deserialize, Serialize};
use vellum_gpu::{IRect, ParamValue};

use vellum_ai::lab::{from_linear, to_linear};

use crate::adjustments::Adjustment;
use crate::ai_select::composite;
use crate::commands::Edit;
use crate::cutout::from_view;
use crate::document::{Content, EditTarget, ImageDocument, Layer, LayerMask};
use crate::raster::{Depth, Raster};
use crate::smart::SmartObject;

/// how strongly the photo takes on the new sky's colour to begin with
const MATCH: f32 = 0.6;
/// no channel is pushed further than this either way
const MOST_TINT: f32 = 1.4;
/// about how many points of each sky are averaged
const SAMPLES: u32 = 200_000;

/// how bright linear light looks
fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// what to multiply each channel of the photo's light by so it goes with a sky of the
/// average colour `new` instead of one of `old`, both in linear light. part of the change
/// in colour, and less of the change in brightness: ground lit by a darker sky is darker,
/// but not as much darker as the sky.
pub fn gains(old: [f32; 3], new: [f32; 3]) -> [f32; 3] {
    let (before, after) = (luminance(old).max(1e-4), luminance(new).max(1e-4));
    let light = (after / before).powf(0.35).clamp(0.7, 1.3);
    std::array::from_fn(|c| {
        let tint = (new[c] / after) / (old[c] / before).max(1e-4);
        tint.clamp(1.0 / MOST_TINT, MOST_TINT) * light
    })
}

/// a curve that multiplies the middle grey by `gain` in linear light and keeps black and
/// white where they are
pub fn curve(gain: f32) -> Vec<[f32; 2]> {
    let middle = from_linear((to_linear(0.5) * gain).clamp(0.0, 1.0)).clamp(0.1, 0.9);
    vec![[0.0, 0.0], [0.5, middle], [1.0, 1.0]]
}

/// where a `w` by `h` picture goes to cover `area`: as small as will still cover it,
/// centred across and top against top, since a sky's own top is what belongs up there
pub fn cover(area: IRect, w: u32, h: u32) -> [f32; 6] {
    let k = (area.w as f32 / w as f32).max(area.h as f32 / h as f32);
    let x = area.x as f32 + (area.w as f32 - w as f32 * k) / 2.0;
    [k, 0.0, 0.0, k, x, area.y as f32]
}

/// a weighted average colour in linear light
#[derive(Default)]
struct Average {
    sum: [f32; 3],
    weight: f32,
}

impl Average {
    fn add(&mut self, rgb: [f32; 3], weight: f32) {
        for (s, v) in self.sum.iter_mut().zip(rgb) {
            *s += to_linear(v) * weight;
        }
        self.weight += weight;
    }

    fn get(&self) -> Option<[f32; 3]> {
        (self.weight > 0.0).then(|| self.sum.map(|v| v / self.weight))
    }
}

/// every how many pixels of an area to look, to see about `SAMPLES` of them
fn stride(area: IRect) -> usize {
    ((area.area() as f32 / SAMPLES as f32).sqrt().ceil() as usize).max(1)
}

/// the pictures the new sky can be read from
pub type SkyPicture = (Raster, u32, u32);

/// reads a sky picture from a file, in the document's kind of values
pub fn read_sky(path: &str, depth: Depth) -> Result<SkyPicture, String> {
    let img = image::open(path).map_err(|err| format!("{path} could not be opened: {err}"))?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Ok((sky_raster(w, h, &rgba, depth), w, h))
}

/// 8 bit srgb pixels as a raster of the document's depth. 32 bit documents hold linear
/// light.
pub fn sky_raster(w: u32, h: u32, rgba: &[u8], depth: Depth) -> Raster {
    if depth != Depth::F32 {
        return Raster::from_rgba8(w, h, rgba, depth);
    }
    let mut out = Raster::rgba(depth);
    let values: Vec<f32> = rgba
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let v = f32::from(*v) / 255.0;
            if i % 4 == 3 { v } else { from_view(v, depth) }
        })
        .collect();
    out.write(IRect::of_size(w, h), &values);
    out
}

/// puts a picked sky in place of the selected one
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ReplaceSky {
    pub path: String,
    /// the picture, read before the command runs so the document is never locked on a
    /// file
    #[serde(skip)]
    pub sky: Option<SkyPicture>,
}

impl Edit for ReplaceSky {
    const KIND: &'static str = "image.sky.replace";
    const TITLE: &'static str = "Replace sky";
    const DESCRIPTION: &'static str = "Swap the selected sky for a picture and match the colours.";

    fn run(&mut self, doc: &mut ImageDocument) -> Result<(), String> {
        const NONE: &str = "Select the sky first, with Select sky or by hand.";
        let canvas = doc.canvas();
        let selection = doc.selection.clone().ok_or(NONE)?;
        let area = selection.content_bounds().intersect(&canvas);
        if area.is_empty() {
            return Err(NONE.into());
        }
        if self.sky.is_none() {
            self.sky = Some(read_sky(&self.path, doc.depth)?);
        }
        let (picture, w, h) = self.sky.clone().ok_or("There is no sky picture.")?;
        if w == 0 || h == 0 {
            return Err("The sky picture is empty.".into());
        }
        let seen = composite(doc)?;
        let place = cover(area, w, h);
        let [k, .., x, y] = place;

        let (mut before, mut after) = (Average::default(), Average::default());
        let step = stride(area);
        for py in (area.y..area.bottom()).step_by(step) {
            for px in (area.x..area.right()).step_by(step) {
                let share = selection.get(px, py, 0);
                if share <= 0.0 {
                    continue;
                }
                let c = seen.get(px, py);
                before.add([c[0], c[1], c[2]], share * c[3]);
                let u = ((px as f32 + 0.5 - x) / k) as i32;
                let v = ((py as f32 + 0.5 - y) / k) as i32;
                let (u, v) = (u.clamp(0, w as i32 - 1), v.clamp(0, h as i32 - 1));
                let sky = [0, 1, 2].map(|c| {
                    let value = picture.get(u, v, c);
                    crate::cutout::to_view(value, doc.depth)
                });
                after.add(sky, share * picture.get(u, v, 3));
            }
        }
        let (Some(before), Some(after)) = (before.get(), after.get()) else {
            return Err(NONE.into());
        };

        let [r, g, b] = gains(before, after).map(curve);
        let tone = Adjustment::new("effect.curves")
            .with("red", ParamValue::Curve(r))
            .with("green", ParamValue::Curve(g))
            .with("blue", ParamValue::Curve(b));

        // above the active layer and whatever is clipped to it
        let (parent, index) = match doc.active.and_then(|a| doc.locate(a)) {
            Some((parent, mut i)) => {
                let beside = doc.siblings(parent).ok_or("That layer is gone.")?;
                while beside.get(i + 1).is_some_and(|l| l.clipped) {
                    i += 1;
                }
                (parent, i + 1)
            }
            None => (None, doc.layers.len()),
        };

        let id = doc.new_id();
        let mut matched = Layer::pixels(
            id,
            doc.fresh_name("Match sky colour"),
            Raster::rgba(doc.depth),
        );
        matched.content = Content::Adjustment(tone);
        matched.opacity = MATCH;

        let mut object = SmartObject::new(picture, w, h, [0.0, 0.0]);
        object.transform = place;
        let id = doc.new_id();
        let mut sky = Layer::pixels(id, doc.fresh_name("Sky"), Raster::rgba(doc.depth));
        sky.content = Content::Smart(Box::new(object));

        let id = doc.new_id();
        let mut group = Layer::group(id, doc.fresh_name("New sky"), vec![sky]);
        let mut mask = selection.to_depth(doc.depth);
        mask.set_fill(0.0);
        group.mask = Some(LayerMask::new(mask));

        if !doc.insert(parent, index, matched) || !doc.insert(parent, index + 1, group) {
            return Err("The group that layer was in is gone.".into());
        }
        doc.selection = None;
        doc.quick_mask = false;
        doc.active = Some(id);
        doc.target = EditTarget::Pixels;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use vellum_core::command::Command;

    use super::*;
    use crate::commands::Cmd;

    fn linear(rgb: [f32; 3]) -> [f32; 3] {
        rgb.map(to_linear)
    }

    #[test]
    fn the_same_sky_changes_nothing() {
        let blue = linear([0.4, 0.6, 0.9]);
        for g in gains(blue, blue) {
            assert!((g - 1.0).abs() < 1e-5);
        }
        assert_eq!(curve(1.0)[1], [0.5, 0.5]);
    }

    #[test]
    fn a_warm_sky_warms_and_a_dark_one_dims() {
        let blue = linear([0.4, 0.6, 0.9]);
        let [r, g, b] = gains(blue, linear([0.9, 0.55, 0.35]));
        assert!(r > g && g >= b, "{r} {g} {b}");
        assert!(r > 1.0 && b < 1.0);
        let grey = linear([0.8; 3]);
        let dim = gains(grey, linear([0.3; 3]));
        assert!(dim.iter().all(|v| *v < 0.8 && *v >= 0.69), "{dim:?}");
        // black against white stays within bounds
        for g in gains(linear([1.0; 3]), linear([0.0; 3])) {
            assert!((0.5..=1.8).contains(&g), "{g}");
        }
    }

    #[test]
    fn curves_keep_the_ends_and_move_the_middle() {
        let up = curve(1.3);
        assert_eq!((up[0], up[2]), ([0.0, 0.0], [1.0, 1.0]));
        assert!(up[1][1] > 0.55 && curve(0.7)[1][1] < 0.45);
    }

    #[test]
    fn a_sky_covers_the_area_it_replaces() {
        // a wide picture over a squarish area is scaled by the height and centred
        assert_eq!(
            cover(IRect::new(10, 0, 100, 50), 400, 100),
            [0.5, 0.0, 0.0, 0.5, -40.0, 0.0]
        );
        // a tall one is scaled by the width, and keeps its top
        let [k, .., x, y] = cover(IRect::new(0, 20, 100, 50), 50, 100);
        assert_eq!((k, x, y), (2.0, 0.0, 20.0));
    }

    /// blue sky over grey ground, the sky selected
    fn doc() -> ImageDocument {
        let mut d = ImageDocument::empty("test", 40, 40, Depth::U8);
        let mut r = Raster::rgba(Depth::U8);
        let pixels: Vec<f32> = (0..1600)
            .flat_map(|i| {
                if i < 800 {
                    [0.4, 0.6, 0.9, 1.0]
                } else {
                    [0.5, 0.5, 0.5, 1.0]
                }
            })
            .collect();
        r.write(IRect::of_size(40, 40), &pixels);
        let id = d.new_id();
        d.layers.push(Layer::pixels(id, "photo", r));
        d.active = Some(id);
        let mut sel = Raster::gray(Depth::U8, 0.0);
        sel.write(IRect::new(0, 0, 40, 20), &vec![1.0; 800]);
        d.selection = Some(sel);
        d
    }

    fn orange() -> SkyPicture {
        let px: Vec<u8> = [230, 140, 80, 255].repeat(8 * 4);
        (sky_raster(8, 4, &px, Depth::U8), 8, 4)
    }

    #[test]
    fn the_sky_is_swapped_on_layers_and_undone_in_one_step() {
        let mut d = doc();
        let mut cmd = Cmd::new(ReplaceSky {
            path: String::new(),
            sky: Some(orange()),
        });
        cmd.apply(&mut d).unwrap();
        assert!(d.selection.is_none());
        let names: Vec<&str> = d.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["photo", "Match sky colour 1", "New sky 1"]);
        assert!(d.layers[2].mask.is_some());
        assert!(d.layers[2].children()[0].smart().is_some());
        let seen = composite(&d).unwrap();
        let sky = seen.get(20, 5);
        assert!(sky[0] > 0.85 && sky[2] < 0.35, "{sky:?}");
        // the ground leans warm
        let ground = seen.get(20, 30);
        assert!(ground[0] > ground[2] + 0.02, "{ground:?}");
        cmd.revert(&mut d).unwrap();
        assert_eq!(d.layers.len(), 1);
        assert!(d.selection.is_some());
    }

    #[test]
    fn with_nothing_selected_it_says_what_to_do() {
        let mut d = doc();
        d.selection = None;
        let mut edit = ReplaceSky {
            path: String::new(),
            sky: Some(orange()),
        };
        assert!(edit.run(&mut d).unwrap_err().contains("Select"));
    }
}
