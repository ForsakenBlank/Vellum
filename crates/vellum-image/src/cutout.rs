//! the background remover's side of a document.
//!
//! a cutout is a layer mask that remembers how it was made: the mask the model found, what
//! the keep and erase brushes did on top, and the settings. the mask the layer shows is
//! worked out from those, so every slider still works after painting, after undo, and
//! after the file was saved and opened again. the layer's own pixels are never touched:
//!
//! ```text
//! found ── refine (edge, hair) ── keep and erase strokes ── the layer mask
//!                                                             │
//!            the picture ── edge colours, kept shadow ────────┘ drawn with the mask
//! ```
//!
//! edge colours and the kept shadow belong to the mask too. they are drawn with the layer
//! while the mask is on, move with it, and go when the mask is deleted. a new background
//! is an ordinary layer below, and an added drop shadow is an ordinary layer style.

use std::collections::HashSet;
use std::hash::Hasher;
use std::sync::Arc;

use parking_lot::Mutex;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vellum_ai::Matte;
use vellum_gpu::{BlendMode, IRect};

use crate::commands::Edit;
use crate::compose::Part;
use crate::document::{Content, EditTarget, ImageDocument, Layer, LayerId, LayerMask};
use crate::fills::FillLayer;
use crate::flatten;
use crate::format::stamp;
use crate::matte::{self, EdgeColors, Refine};
use crate::objects::{self, FoundObject};
use crate::paint::{BrushSettings, BrushTool, Stroke, StrokePoint};
use crate::raster::{Depth, Raster, tile_rect, tiles_under};
use crate::selection::{ColorBuf, GrayBuf};
use crate::smart::SmartObject;
use crate::styles::{Blend, LayerStyle, Shadow};

/// what shows where the background was
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum CutoutBackground {
    /// nothing, so whatever is below the layer shows
    #[default]
    Transparent,
    /// straight srgb
    Color { color: [f32; 4] },
    /// the picture's own background, out of focus. amount is 0 to 1.
    Blur { amount: f32 },
    /// a picture file, scaled to cover the canvas
    Picture { path: String },
}

/// what happens to the subject's shadow
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum CutoutShadow {
    /// no shadow at all
    #[default]
    Remove,
    /// the shadow from the picture, 0 to 1 strong
    Keep { strength: f32 },
    /// a new drop shadow, kept as the layer's style
    Drop {
        /// 0 to 1
        opacity: f32,
        /// degrees, where the light comes from
        angle: f32,
        distance: f32,
        size: f32,
    },
}

/// everything the remove background panel can change
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct CutoutSettings {
    /// -1 is a hard cut, 0 the edge as it was found, 1 a wide fade
    pub edge: f32,
    /// 0 to 1, how far from the edge to look for hair and fur
    pub hair: f32,
    /// 0 to 1, how much of the old background's colour to take out of the edge
    pub decontaminate: f32,
    pub background: CutoutBackground,
    pub shadow: CutoutShadow,
}

impl Default for CutoutSettings {
    fn default() -> Self {
        Self {
            edge: 0.0,
            hair: 0.4,
            decontaminate: 1.0,
            background: CutoutBackground::Transparent,
            shadow: CutoutShadow::Remove,
        }
    }
}

impl CutoutSettings {
    /// every number inside its range, whatever a macro or a file says
    fn sane(&self) -> Self {
        let unit = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let mut out = self.clone();
        out.edge = if self.edge.is_finite() {
            self.edge.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        out.hair = unit(self.hair);
        out.decontaminate = unit(self.decontaminate);
        match &mut out.background {
            CutoutBackground::Color { color } => *color = color.map(unit),
            CutoutBackground::Blur { amount } => *amount = unit(*amount),
            CutoutBackground::Transparent | CutoutBackground::Picture { .. } => {}
        }
        match &mut out.shadow {
            CutoutShadow::Keep { strength } => *strength = unit(*strength),
            CutoutShadow::Drop {
                opacity,
                angle,
                distance,
                size,
            } => {
                *opacity = unit(*opacity);
                *angle = if angle.is_finite() { *angle } else { 120.0 };
                *distance = distance.clamp(0.0, 5000.0);
                *size = size.clamp(0.0, 1000.0);
            }
            CutoutShadow::Remove => {}
        }
        out
    }
}

/// how a cutout mask was made. lives on the layer mask it made.
#[derive(Debug, Clone)]
pub struct Cutout {
    pub settings: CutoutSettings,
    /// pixels covered by one pixel of the model's mask, 1 for a mask drawn by hand
    pub scale: f32,
    /// the mask before refining and painting
    pub found: Raster,
    /// what the brushes did: the mask is `refined * (1 - touched) + kept`. any run of
    /// strokes folds into these two, so painting survives a change of the settings.
    pub touched: Raster,
    pub kept: Raster,
    /// the subject's own colours along the edge, opaque where they replace the layer's
    pub colors: Option<Raster>,
    /// how dark the kept shadow is
    pub shadow: Option<Raster>,
    /// the new background's layer
    pub background: Option<LayerId>,
    /// stamps of the mask these made and of the pixels the colours were taken from. when
    /// either no longer fits, something else changed the layer since.
    pub made: u64,
    pub taken: u64,
}

fn empty_gray() -> Raster {
    Raster::gray(Depth::U8, 0.0)
}

/// changes when what the layer's pixels look like changes
pub fn content_stamp(layer: &Layer) -> u64 {
    match &layer.content {
        Content::Pixels(r) | Content::Text { pixels: r, .. } | Content::Shape { pixels: r, .. } => {
            stamp(r)
        }
        Content::Smart(s) => {
            let mut h = std::hash::DefaultHasher::new();
            h.write_u64(stamp(&s.source));
            for v in s.transform {
                h.write_u32(v.to_bits());
            }
            h.write_u8(u8::from(s.filters_visible));
            h.write(&serde_json::to_vec(&s.filters).unwrap_or_default());
            h.write_u64(s.filter_mask.as_ref().map_or(0, stamp));
            h.write_u64(s.depth.as_ref().map_or(0, stamp));
            h.finish()
        }
        _ => 0,
    }
}

impl Cutout {
    /// a cutout that starts from a mask as it is, with every edge setting at rest
    fn from_mask(mask: &Raster, taken: u64) -> Self {
        Self {
            settings: CutoutSettings {
                hair: 0.0,
                decontaminate: 0.0,
                ..CutoutSettings::default()
            },
            scale: 1.0,
            found: mask.clone(),
            touched: empty_gray(),
            kept: empty_gray(),
            colors: None,
            shadow: None,
            background: None,
            made: stamp(mask),
            taken,
        }
    }

    /// the cutout of a layer as it stands now. a mask that was painted or changed by
    /// something else since becomes the new starting point, so nothing done to it is lost.
    pub fn of(layer: &Layer) -> Option<Self> {
        let mask = layer.mask.as_ref()?;
        let kept = mask.cutout.as_deref()?;
        let taken = content_stamp(layer);
        let mut now = kept.clone();
        if kept.made != stamp(&mask.raster) {
            let fresh = Self::from_mask(&mask.raster, taken);
            now.settings.edge = fresh.settings.edge;
            now.settings.hair = fresh.settings.hair;
            now.scale = fresh.scale;
            now.found = fresh.found;
            now.touched = fresh.touched;
            now.kept = fresh.kept;
            now.made = fresh.made;
        }
        if kept.taken != taken {
            // the pixels changed, so colours taken from the old ones would show as a rim
            now.colors = None;
            now.settings.decontaminate = 0.0;
            now.taken = taken;
        }
        Some(now)
    }

    /// every raster, and whether it is grey, for changes to the canvas or the layer
    pub fn rasters_mut(&mut self) -> impl Iterator<Item = (&mut Raster, bool)> {
        [
            (&mut self.found, true),
            (&mut self.touched, true),
            (&mut self.kept, true),
        ]
        .into_iter()
        .chain(self.shadow.iter_mut().map(|r| (r, true)))
        .chain(self.colors.iter_mut().map(|r| (r, false)))
    }

    pub fn rasters(&self) -> impl Iterator<Item = &Raster> {
        [&self.found, &self.touched, &self.kept]
            .into_iter()
            .chain(self.shadow.iter())
            .chain(self.colors.iter())
    }

    /// true once a keep or erase stroke was painted
    pub fn painted(&self) -> bool {
        !self.touched.is_empty()
    }

    /// the edge colours to draw, if they still fit the layer's pixels
    pub fn live_colors(&self, layer: &Layer) -> Option<&Raster> {
        self.colors
            .as_ref()
            .filter(|c| !c.is_empty() && self.taken == content_stamp(layer))
    }

    /// the shadow to draw and how strong
    pub fn live_shadow(&self) -> Option<(&Raster, f32)> {
        match (&self.settings.shadow, &self.shadow) {
            (CutoutShadow::Keep { strength }, Some(s)) if *strength > 0.0 && !s.is_empty() => {
                Some((s, *strength))
            }
            _ => None,
        }
    }
}

/// which cutouts fit their mask and their pixels right now. take it before moving a
/// layer's rasters and hand it to [`settle`] afterwards.
pub fn in_step(doc: &ImageDocument) -> Vec<(LayerId, bool, bool)> {
    doc.all_layers()
        .into_iter()
        .filter_map(|l| {
            let m = l.mask.as_ref()?;
            let c = m.cutout.as_deref()?;
            Some((
                l.id,
                c.made == stamp(&m.raster),
                c.taken == content_stamp(l),
            ))
        })
        .collect()
}

/// marks cutouts whose rasters moved along with the layer as fitting again
pub fn settle(doc: &mut ImageDocument, steps: &[(LayerId, bool, bool)]) {
    for &(id, mask, pixels) in steps {
        let Some(layer) = doc.layer_mut(id) else {
            continue;
        };
        settle_layer(layer, mask, pixels);
    }
}

fn settle_layer(layer: &mut Layer, mask: bool, pixels: bool) {
    let taken = content_stamp(layer);
    if let Some(m) = &mut layer.mask {
        let made = stamp(&m.raster);
        if let Some(c) = m.cutout.as_deref_mut() {
            if mask {
                c.made = made;
            }
            if pixels {
                c.taken = taken;
            }
        }
    }
}

/// [`settle`] after moving layers on their own, where a mask that is not linked stays
/// behind and no longer fits
pub fn settle_linked(doc: &mut ImageDocument, steps: &[(LayerId, bool, bool)]) {
    for &(id, mask, pixels) in steps {
        if let Some(l) = doc.layer_mut(id)
            && l.mask.as_ref().is_some_and(|m| m.linked)
        {
            settle_layer(l, mask, pixels);
        }
    }
}

/// a cutout read from a file fits its layer, or it would not have been written that way
pub fn opened(layer: &mut Layer) {
    settle_layer(layer, true, true);
}

/// marks a copy's cutout as fitting where the original's did
pub fn carried(from: &Layer, to: &mut Layer) {
    if let Some(m) = &from.mask
        && let Some(c) = m.cutout.as_deref()
    {
        let (mask, pixels) = (c.made == stamp(&m.raster), c.taken == content_stamp(from));
        settle_layer(to, mask, pixels);
    }
}

/// like [`in_step`] and [`settle`] for one layer whose content was swapped for the same
/// picture, eg rasterized
pub fn same_look(before: &Layer, after: &mut Layer) {
    let fits = before
        .mask
        .as_ref()
        .and_then(|m| m.cutout.as_deref())
        .is_some_and(|c| c.taken == content_stamp(before));
    settle_layer(after, false, fits);
}

/// the most pixels a layer may have; past this the buffers would not fit in memory
const MAX_PIXELS: u64 = 200_000_000;

/// the picture of the layer being worked on, kept while a slider moves: its stamp and
/// what it looks like
type Seen = (u64, Arc<ColorBuf>);
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

/// frees the picture kept for the sliders
pub fn forget_picture() {
    *SEEN.lock() = None;
}

/// 32 bit documents hold linear light; models and eyes want it encoded
pub(crate) fn to_view(v: f32, depth: Depth) -> f32 {
    if depth != Depth::F32 {
        return v;
    }
    if v <= 0.003_130_8 {
        v.max(0.0) * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

pub(crate) fn from_view(v: f32, depth: Depth) -> f32 {
    if depth != Depth::F32 {
        return v;
    }
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// what a layer looks like on its own, without its masks and style, as screen values
pub fn picture(doc: &ImageDocument, id: LayerId) -> Result<Arc<ColorBuf>, String> {
    let layer = subject(doc, id)?;
    let rect = layer.bounds();
    if rect.is_empty() {
        return Err(format!(
            "{} is empty, so there is no background to remove.",
            layer.name
        ));
    }
    if !fits_in_memory(rect) {
        return Err(
            "This layer is too big for Remove background. Make the image smaller first.".into(),
        );
    }
    let key = content_stamp(layer);
    if let Some((_, seen)) = SEEN
        .lock()
        .as_ref()
        .filter(|(k, s)| *k == key && s.rect == rect)
    {
        return Ok(seen.clone());
    }
    let buf = Arc::new(pixels_in(doc, layer, rect)?);
    *SEEN.lock() = Some((key, buf.clone()));
    Ok(buf)
}

/// false for a layer too big to work on in one piece
pub fn fits_in_memory(rect: IRect) -> bool {
    rect.area() <= MAX_PIXELS
}

/// like [`picture`], for one part of a layer and without keeping it
pub fn pixels_in(doc: &ImageDocument, layer: &Layer, rect: IRect) -> Result<ColorBuf, String> {
    let mut buf = match layer.raster() {
        Some(r) => ColorBuf::from_raster(r, rect),
        None => {
            let mut only = doc.clone();
            only.quick_mask = false;
            only.layers = vec![bare(layer)];
            flatten::colors(&only, rect)?
        }
    };
    if doc.depth == Depth::F32 {
        for p in &mut buf.data {
            for v in &mut p[..3] {
                let e = to_view(f32::from(*v) / 65535.0, Depth::F32);
                *v = (e.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
            }
        }
    }
    Ok(buf)
}

/// the layer as plain pixels in place: nothing that hides, fades or decorates it
pub fn bare(layer: &Layer) -> Layer {
    Layer {
        visible: true,
        opacity: 1.0,
        fill: 1.0,
        blend: BlendMode::Normal,
        clipped: false,
        mask: None,
        vector_mask: None,
        style: None,
        ..layer.clone()
    }
}

/// the layer to cut out, or why it cannot be
pub fn subject(doc: &ImageDocument, id: LayerId) -> Result<&Layer, String> {
    let layer = doc.layer(id).ok_or("That layer is gone.")?;
    match &layer.content {
        Content::Group { .. } => {
            return Err(
                "Remove background works on one layer. Pick a layer inside the group, or merge the group first."
                    .into(),
            );
        }
        Content::Adjustment(_) | Content::Fill(_) => {
            return Err(format!(
                "{} has no picture in it. Pick the layer with the photo first.",
                layer.name
            ));
        }
        _ => {}
    }
    if layer.locks.all {
        return Err(format!(
            "{} is locked. Unlock it in the Layers panel first.",
            layer.name
        ));
    }
    Ok(layer)
}

/// the picture at `w` by `h`, for a model: averaged down, or blended up when it is smaller
pub fn draw_at(pic: &ColorBuf, w: u32, h: u32) -> Vec<f32> {
    let mut out = vec![0.0; (w * h * 3) as usize];
    let rect = pic.rect;
    let (across, down) = (samples(w, rect.w), samples(h, rect.h));
    out.par_chunks_mut((w * 3) as usize)
        .zip(&down)
        .for_each(|(row, (y0, ys))| {
            for (px, (x0, xs)) in row.as_chunks_mut::<3>().0.iter_mut().zip(&across) {
                for (sy, wy) in ys.iter().enumerate() {
                    for (sx, wx) in xs.iter().enumerate() {
                        let c = pic.get(rect.x + x0 + sx as i32, rect.y + y0 + sy as i32);
                        for k in 0..3 {
                            // see through parts look white, like on a page
                            px[k] += (c[k] * c[3] + 1.0 - c[3]) * wx * wy;
                        }
                    }
                }
            }
        });
    out
}

/// for each of `n` pixels drawn from a line of `of`: the first one to read and how much
/// each from there on counts
fn samples(n: u32, of: u32) -> Vec<(i32, Vec<f32>)> {
    (0..n)
        .map(|i| {
            if n > of {
                let last = of.saturating_sub(1) as f32;
                let at = ((i as f32 + 0.5) * of as f32 / n as f32 - 0.5).clamp(0.0, last);
                let part = at.fract();
                let weights = if part > 0.0 {
                    vec![1.0 - part, part]
                } else {
                    vec![1.0]
                };
                return (at as i32, weights);
            }
            let a = u64::from(i) * u64::from(of) / u64::from(n);
            let b = (u64::from(i + 1) * u64::from(of))
                .div_ceil(u64::from(n))
                .max(a + 1);
            let count = (b - a) as usize;
            (a as i32, vec![1.0 / count as f32; count])
        })
        .collect()
}

/// part of a picture, `area` as x, y, width and height, drawn at `w` by `h`: each pixel
/// averages the ones it covers, or blends its neighbours when there are fewer. `pixel`
/// says what is where, also past the picture's edges.
pub(crate) fn draw_part<const N: usize>(
    area: [f32; 4],
    w: u32,
    h: u32,
    pixel: impl Fn(i32, i32) -> [f32; N] + Sync,
) -> Vec<f32> {
    let [left, top, width, height] = area;
    let (kx, ky) = (width / w as f32, height / h as f32);
    let (nx, ny) = (
        (kx.ceil() as u32).clamp(1, 16),
        (ky.ceil() as u32).clamp(1, 16),
    );
    let mut out = vec![0.0; (w * h) as usize * N];
    out.par_chunks_mut(w as usize * N)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, px) in row.as_chunks_mut::<N>().0.iter_mut().enumerate() {
                for j in 0..ny {
                    for i in 0..nx {
                        let c = between(
                            left + (x as f32 + (i as f32 + 0.5) / nx as f32) * kx,
                            top + (y as f32 + (j as f32 + 0.5) / ny as f32) * ky,
                            &pixel,
                        );
                        for k in 0..N {
                            px[k] += c[k];
                        }
                    }
                }
                px.iter_mut().for_each(|v| *v /= (nx * ny) as f32);
            }
        });
    out
}

/// the value at a point, blended from the four pixels around it
pub(crate) fn between<const N: usize>(
    x: f32,
    y: f32,
    pixel: impl Fn(i32, i32) -> [f32; N],
) -> [f32; N] {
    let (x, y) = (x - 0.5, y - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (x0, y0) = (x0 as i32, y0 as i32);
    if fx == 0.0 && fy == 0.0 {
        return pixel(x0, y0);
    }
    let (a, b) = (pixel(x0, y0), pixel(x0 + 1, y0));
    let (c, d) = (pixel(x0, y0 + 1), pixel(x0 + 1, y0 + 1));
    std::array::from_fn(|k| {
        let top = a[k] + (b[k] - a[k]) * fx;
        let bottom = c[k] + (d[k] - c[k]) * fx;
        top + (bottom - top) * fy
    })
}

/// what the model found, before the layer has it
#[derive(Debug, Clone)]
pub struct Found {
    pub matte: Arc<Matte>,
    /// the pixels it was found in
    pub stamp: u64,
}

/// the mask a cutout makes, as a raster and as the plain values the rest is worked out from
fn mask_of(cut: &Cutout, pic: &ColorBuf, depth: Depth) -> (Raster, GrayBuf) {
    let rect = pic.rect;
    let found = GrayBuf::from_raster(&cut.found, rect);
    let mut refined = matte::refine(
        &found,
        pic,
        Refine {
            edge: cut.settings.edge,
            hair: cut.settings.hair,
            scale: cut.scale,
        },
    );
    if cut.painted() {
        let area = cut.touched.content_bounds().intersect(&rect);
        let touched = cut.touched.read(area);
        let kept = cut.kept.read(area);
        for (n, (t, k)) in touched.iter().zip(&kept).enumerate() {
            let (x, y) = (n as u32 % area.w, n as u32 / area.w);
            let row = (area.y - rect.y) as usize + y as usize;
            let at = row * rect.w as usize + (area.x - rect.x) as usize + x as usize;
            let v = &mut refined.data[at];
            *v = (*v * (1.0 - t) + k).clamp(0.0, 1.0);
        }
    }
    let mut out = Raster::gray(depth, cut.found.fill());
    out.write(rect, &refined.data);
    (out, refined)
}

/// takes the edge colours over `area` afresh, leaving the rest as they are
///
/// `mask` holds the mask's values at least as far around `area` as [`colors_reach`]
fn take_colors(cut: &mut Cutout, layer: &Layer, mask: &GrayBuf, pic: &ColorBuf, area: IRect) {
    let amount = cut.settings.decontaminate;
    cut.taken = content_stamp(layer);
    if amount <= 0.0 {
        cut.colors = None;
        return;
    }
    let depth = match layer.raster() {
        Some(r) => r.depth(),
        None => match &layer.content {
            Content::Smart(s) => s.source.depth(),
            _ => Depth::U8,
        },
    };
    let area = area.intersect(&pic.rect);
    if area.is_empty() {
        return;
    }
    let reach = EdgeColors::reach(pic.rect);
    let around = colors_reach(area, pic);
    let alpha = |x: i32, y: i32| mask.get(x, y);
    let near = EdgeColors::gather(pic, &alpha, around, reach);
    let own = layer.raster();
    let mut out = cut.colors.take().unwrap_or_else(|| Raster::rgba(depth));
    // tiles the edge does not touch have nothing to replace
    let edge: HashSet<(i32, i32)> = tiles_under(area)
        .into_par_iter()
        .filter(|&(tx, ty)| {
            let t = tile_rect(tx, ty).intersect(&area);
            out.tile(tx, ty).is_some()
                || (t.y..t.bottom()).any(|y| (t.x..t.right()).any(|x| matte::on_edge(alpha(x, y))))
        })
        .collect();
    out.update_where(
        area,
        |key| edge.contains(&key),
        |x, y, px| {
            let a = alpha(x, y);
            let [r, g, b, seen] = pic.get(x, y);
            if !matte::on_edge(a) || seen < 0.999 {
                px.fill(0.0);
                return;
            }
            let clean = near.clean(x, y, [r, g, b], a);
            for (c, v) in [r, g, b].into_iter().enumerate() {
                // as a change to the layer's own value, so deep documents keep their depth
                let now = own.map_or_else(|| from_view(v, depth), |o| o.get(x, y, c));
                let change = from_view(clean[c], depth) - from_view(v, depth);
                px[c] = (now + change * amount).max(0.0);
            }
            px[3] = 1.0;
        },
    );
    cut.colors = Some(out);
}

/// the part of the mask that has a say in the edge colours of `area`
fn colors_reach(area: IRect, pic: &ColorBuf) -> IRect {
    let reach = EdgeColors::reach(pic.rect);
    area.expand((reach * 4.0) as i32 + 1).intersect(&pic.rect)
}

fn find_shadow(mask: &GrayBuf, pic: &ColorBuf) -> Raster {
    let grid = matte::shadow(pic, &|x, y| mask.get(x, y), pic.rect);
    let mut out = empty_gray();
    out.update(pic.rect, |x, y, v| v[0] = grid.at(x, y)[0]);
    out
}

/// puts the wanted background in the layer below the subject, or takes it away
fn set_background(
    doc: &mut ImageDocument,
    id: LayerId,
    cut: &mut Cutout,
    mask: &GrayBuf,
    file: Option<(Raster, u32, u32)>,
) -> Result<(), String> {
    let old = cut.background.filter(|b| doc.layer(*b).is_some());
    let depth = doc.depth;
    let (name, content) = match &cut.settings.background {
        CutoutBackground::Transparent => {
            if let Some(b) = old {
                doc.remove(b);
            }
            cut.background = None;
            return Ok(());
        }
        CutoutBackground::Color { color } => (
            "Background colour",
            Content::Fill(FillLayer::Solid { color: *color }),
        ),
        CutoutBackground::Blur { amount } => {
            let pic = picture(doc, id)?;
            let grid = matte::blurred_background(&pic, &|x, y| mask.get(x, y), pic.rect, *amount);
            let mut r = Raster::rgba(depth);
            r.update(pic.rect, |x, y, px| {
                let [a, b, c] = grid.at(x, y).map(|v| from_view(v, depth));
                px.copy_from_slice(&[a, b, c, 1.0]);
            });
            ("Blurred background", Content::Pixels(r))
        }
        CutoutBackground::Picture { path } => {
            let (source, w, h) = match file {
                Some(f) => f,
                None => crate::layer_ops::read_picture(path, depth)?,
            };
            let (cw, ch) = (doc.width as f32, doc.height as f32);
            let k = (cw / w as f32).max(ch / h as f32);
            let mut object = SmartObject::new(source, w, h, [0.0, 0.0]);
            object.transform = [
                k,
                0.0,
                0.0,
                k,
                ((cw - w as f32 * k) / 2.0).round(),
                ((ch - h as f32 * k) / 2.0).round(),
            ];
            ("New background", Content::Smart(Box::new(object)))
        }
    };
    if let Some(layer) = old.and_then(|b| doc.layer_mut(b)) {
        layer.name = name.to_owned();
        layer.content = content;
        layer.visible = true;
        return Ok(());
    }
    let clipped = doc.layer(id).is_some_and(|l| l.clipped);
    let (parent, index) = doc.locate(id).ok_or("That layer is gone.")?;
    let new = doc.new_id();
    let layer = Layer {
        content,
        // inside a clipping group it has to clip too, or it would become the base
        clipped,
        ..Layer::pixels(new, name, Raster::rgba(depth))
    };
    doc.insert(parent, index, layer);
    cut.background = Some(new);
    Ok(())
}

/// the drop shadow a cutout adds, as the layer style it is
fn drop_shadow(shadow: &CutoutShadow) -> Option<Shadow> {
    match shadow {
        CutoutShadow::Drop {
            opacity,
            angle,
            distance,
            size,
        } => Some(Shadow {
            blend: Blend::new(BlendMode::Multiply, *opacity),
            color: [0.0, 0.0, 0.0, 1.0],
            angle: *angle,
            distance: *distance,
            spread: 0.0,
            size: *size,
            knockout: true,
        }),
        _ => None,
    }
}

fn style_shadow(layer: &mut Layer, was: &CutoutShadow, now: &CutoutShadow) {
    let new = drop_shadow(now);
    // a drop shadow the person gave the layer themselves is not ours to take away
    if new.is_none() && drop_shadow(was).is_none() {
        return;
    }
    let mut style = layer.style.clone().unwrap_or_default();
    style.drop_shadow = new;
    layer.style = Some(style).filter(|s| *s != LayerStyle::default());
}

fn pick(doc: &ImageDocument, id: Option<LayerId>) -> Result<LayerId, String> {
    let id = id
        .or(doc.active)
        .ok_or("Pick the layer with the photo first.")?;
    subject(doc, id).map(|l| l.id)
}

fn put_mask(doc: &mut ImageDocument, id: LayerId, raster: Raster, mut cut: Cutout) {
    cut.made = stamp(&raster);
    if let Some(l) = doc.layer_mut(id) {
        let linked = l.mask.as_ref().is_none_or(|m| m.linked);
        l.mask = Some(LayerMask {
            raster,
            enabled: true,
            linked,
            cutout: Some(Box::new(cut)),
        });
    }
}

/// works everything out from `cut.found` and puts it on the layer
fn build_all(
    doc: &mut ImageDocument,
    id: LayerId,
    mut cut: Cutout,
    file: Option<(Raster, u32, u32)>,
) -> Result<(), String> {
    let pic = picture(doc, id)?;
    let (raster, mask) = mask_of(&cut, &pic, doc.depth);
    let layer = subject(doc, id)?.clone();
    cut.colors = None;
    take_colors(&mut cut, &layer, &mask, &pic, pic.rect);
    cut.shadow =
        matches!(cut.settings.shadow, CutoutShadow::Keep { .. }).then(|| find_shadow(&mask, &pic));
    if matches!(cut.settings.background, CutoutBackground::Blur { .. }) || cut.background.is_none()
    {
        set_background(doc, id, &mut cut, &mask, file)?;
    }
    put_mask(doc, id, raster, cut);
    doc.active = Some(id);
    doc.target = EditTarget::Pixels;
    Ok(())
}

/// removes a layer's background: masks everything but the subject
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RemoveBackground {
    pub id: Option<LayerId>,
    pub quality: vellum_ai::CutoutQuality,
    /// what the model found. it runs in a job before the command does.
    #[serde(skip)]
    pub found: Option<Found>,
}

impl Edit for RemoveBackground {
    const KIND: &'static str = "image.cutout.remove";
    const TITLE: &'static str = "Remove background";
    const DESCRIPTION: &'static str = "Mask everything in a layer but its subject.";
    fn run(&mut self, doc: &mut ImageDocument) -> Result<(), String> {
        let id = pick(doc, self.id)?;
        let found = self
            .found
            .clone()
            .ok_or("Finding the subject needs the AI model, so run Remove background as a job.")?;
        let layer = subject(doc, id)?;
        if content_stamp(layer) != found.stamp {
            return Err(
                "The layer changed while its subject was being found. Run Remove background again."
                    .into(),
            );
        }
        let rect = layer.bounds();
        let m = &found.matte;
        let mut buf = matte::stretch(&m.data, m.width, m.height, rect);
        let before = Cutout::of(layer);
        // a mask somebody drew keeps hiding what it hid
        if let (None, Some(mask)) = (&before, layer.mask.as_ref()) {
            let old = mask.raster.read(rect);
            for (v, o) in buf.data.iter_mut().zip(&old) {
                *v *= o;
            }
        }
        let mut raster = empty_gray();
        raster.write(rect, &buf.data);
        let mut cut = Cutout::from_mask(&raster, found.stamp);
        cut.scale = (rect.w as f32 / m.width as f32)
            .max(rect.h as f32 / m.height as f32)
            .max(1.0);
        cut.settings = CutoutSettings::default();
        if let Some(b) = before {
            cut.settings.background = b.settings.background;
            cut.settings.shadow = b.settings.shadow;
            cut.background = b.background;
        }
        build_all(doc, id, cut, None)
    }
}

/// starts a cutout by hand, for when no subject was found or there is no model: the
/// layer's mask as it is, or a mask that shows everything
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StartCutout {
    pub id: Option<LayerId>,
}

impl Edit for StartCutout {
    const KIND: &'static str = "image.cutout.start";
    const TITLE: &'static str = "Cut out by hand";
    const DESCRIPTION: &'static str =
        "Give a layer a mask to paint with the keep and erase brushes.";
    fn run(&mut self, doc: &mut ImageDocument) -> Result<(), String> {
        let id = pick(doc, self.id)?;
        let layer = subject(doc, id)?;
        if Cutout::of(layer).is_some() {
            return Err("The layer is already cut out.".into());
        }
        let raster = match &layer.mask {
            Some(m) => m.raster.clone(),
            None => Raster::gray(doc.depth, 1.0),
        };
        let cut = Cutout::from_mask(&raster, content_stamp(layer));
        put_mask(doc, id, raster, cut);
        doc.active = Some(id);
        doc.target = EditTarget::Pixels;
        Ok(())
    }
}

/// which setting a [`SetCutout`] changed
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Changed {
    Edge,
    Hair,
    Colors,
    /// true when only a value moved, not the kind of background or shadow
    Background(bool),
    Shadow(bool),
}

/// changes a cutout's settings. a slider drag is one step.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SetCutout {
    pub id: Option<LayerId>,
    pub settings: CutoutSettings,
    /// the picture for a new background, read before the command runs
    #[serde(skip)]
    pub file: Option<(Raster, u32, u32)>,
    #[serde(skip)]
    changed: Option<Changed>,
}

impl SetCutout {
    pub fn new(id: LayerId, settings: CutoutSettings, file: Option<(Raster, u32, u32)>) -> Self {
        Self {
            id: Some(id),
            settings,
            file,
            changed: None,
        }
    }
}

impl Edit for SetCutout {
    const KIND: &'static str = "image.cutout.set";
    const TITLE: &'static str = "Cutout settings";
    const DESCRIPTION: &'static str =
        "Change a cutout's edge, hair, colours, new background or shadow.";
    fn name(&self) -> String {
        match self.changed {
            Some(Changed::Edge) => "Edge softness",
            Some(Changed::Hair) => "Hair and fur",
            Some(Changed::Colors) => "Clean edge colours",
            Some(Changed::Background(_)) => "New background",
            Some(Changed::Shadow(_)) => "Subject shadow",
            None => Self::TITLE,
        }
        .to_owned()
    }
    fn run(&mut self, doc: &mut ImageDocument) -> Result<(), String> {
        let id = pick(doc, self.id)?;
        let layer = subject(doc, id)?.clone();
        let mut cut = Cutout::of(&layer).ok_or("Remove the layer's background first.")?;
        let next = self.settings.sane();
        let was = std::mem::replace(&mut cut.settings, next.clone());
        let edge = was.edge != next.edge || was.hair != next.hair;
        let colors = was.decontaminate != next.decontaminate;
        let background = was.background != next.background;
        let shadow = was.shadow != next.shadow;
        self.changed = match (edge, colors, background, shadow) {
            (true, false, false, false) if was.hair == next.hair => Some(Changed::Edge),
            (true, false, false, false) if was.edge == next.edge => Some(Changed::Hair),
            (false, true, false, false) => Some(Changed::Colors),
            (false, false, true, false) => Some(Changed::Background(
                std::mem::discriminant(&was.background) == std::mem::discriminant(&next.background),
            )),
            (false, false, false, true) => Some(Changed::Shadow(
                std::mem::discriminant(&was.shadow) == std::mem::discriminant(&next.shadow),
            )),
            _ => None,
        };
        let mut mask = layer
            .mask
            .as_ref()
            .map(|m| m.raster.clone())
            .ok_or("Remove the layer's background first.")?;
        // a background layer deleted by hand comes back when a background is picked again
        let gone = cut.background.is_some_and(|b| doc.layer(b).is_none());
        let place = background || (gone && next.background != CutoutBackground::Transparent);
        let keep = matches!(next.shadow, CutoutShadow::Keep { .. });
        let blur = place && matches!(next.background, CutoutBackground::Blur { .. });
        // colours, shadows and blurred backgrounds need the picture; the rest does not
        let mut values = GrayBuf::new(IRect::EMPTY);
        if edge || colors || blur || (keep && cut.shadow.is_none()) {
            let pic = picture(doc, id)?;
            if edge {
                (mask, values) = mask_of(&cut, &pic, doc.depth);
            } else {
                values = GrayBuf::from_raster(&mask, pic.rect);
            }
            if edge || colors {
                cut.colors = None;
                take_colors(&mut cut, &layer, &values, &pic, pic.rect);
            }
            if keep && cut.shadow.is_none() {
                cut.shadow = Some(find_shadow(&values, &pic));
            }
        }
        if !keep {
            cut.shadow = None;
        }
        if place {
            set_background(doc, id, &mut cut, &values, self.file.clone())?;
        }
        if shadow && let Some(l) = doc.layer_mut(id) {
            style_shadow(l, &was.shadow, &next.shadow);
        }
        put_mask(doc, id, mask, cut);
        Ok(())
    }
    fn continues(&self, next: &Self) -> bool {
        self.id == next.id
            && match (self.changed, next.changed) {
                (Some(Changed::Background(_)), Some(Changed::Background(steady)))
                | (Some(Changed::Shadow(_)), Some(Changed::Shadow(steady))) => steady,
                (Some(a), Some(b)) => a == b,
                _ => false,
            }
    }
}

/// the tip of the keep and erase brushes
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct CutoutBrush {
    /// true paints the picture back, false paints it away
    pub keep: bool,
    /// diameter in document pixels
    pub size: f32,
    /// 0 is soft all the way from the middle, 1 is a hard edge
    pub hardness: f32,
}

impl Default for CutoutBrush {
    fn default() -> Self {
        Self {
            keep: true,
            size: 60.0,
            hardness: 0.8,
        }
    }
}

impl CutoutBrush {
    fn settings(&self) -> BrushSettings {
        BrushSettings {
            tool: BrushTool::Brush,
            size: self.size.clamp(1.0, 5000.0),
            hardness: self.hardness.clamp(0.0, 1.0),
            smoothing: 0.0,
            pressure_size: false,
            pressure_opacity: true,
            color: if self.keep { [1.0; 3] } else { [0.0; 3] },
            ..BrushSettings::default()
        }
    }

    /// a live stroke on a cutout's mask, whatever the document is set to paint
    pub fn begin(&self, doc: &ImageDocument, id: LayerId) -> Result<Stroke, String> {
        let layer = subject(doc, id)?;
        if Cutout::of(layer).is_none() {
            return Err("Remove the layer's background first.".into());
        }
        Stroke::on_mask(doc, id, self.settings())
    }
}

/// a stroke of the keep or erase brush
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CutoutStroke {
    pub id: Option<LayerId>,
    pub brush: CutoutBrush,
    pub points: Vec<StrokePoint>,
    /// a stroke drawn live: the mask it started from, and what it made
    #[serde(skip)]
    pub live: Option<LiveCutout>,
}

/// what a live stroke made
#[derive(Debug, Clone)]
pub struct LiveCutout {
    pub base: Raster,
    pub result: Raster,
    pub cover: Raster,
    pub area: IRect,
}

impl CutoutStroke {
    pub fn from_stroke(id: LayerId, brush: CutoutBrush, stroke: &Stroke, base: Raster) -> Self {
        let (cover, area) = stroke.cover();
        Self {
            id: Some(id),
            brush,
            points: stroke.points().to_vec(),
            live: Some(LiveCutout {
                base,
                result: stroke.result().clone(),
                cover,
                area,
            }),
        }
    }
}

impl Edit for CutoutStroke {
    const KIND: &'static str = "image.cutout.stroke";
    const TITLE: &'static str = "Keep or erase brush";
    const DESCRIPTION: &'static str = "Paint parts of a cutout back in, or away.";
    fn name(&self) -> String {
        if self.brush.keep {
            "Keep brush".into()
        } else {
            "Erase brush".into()
        }
    }
    fn run(&mut self, doc: &mut ImageDocument) -> Result<(), String> {
        let id = pick(doc, self.id)?;
        let layer = subject(doc, id)?.clone();
        let mut cut = Cutout::of(&layer).ok_or("Remove the layer's background first.")?;
        let mask = layer.mask.as_ref().map(|m| &m.raster);
        let live = self
            .live
            .take()
            .filter(|l| mask.is_some_and(|m| m.same_as(&l.base)));
        let LiveCutout {
            result,
            cover,
            area,
            ..
        } = match live {
            Some(l) => l,
            None => {
                let mut stroke = self.brush.begin(doc, id)?;
                stroke.add(&self.points);
                stroke.finish();
                let (cover, area) = stroke.cover();
                LiveCutout {
                    base: stroke.result().clone(),
                    result: stroke.result().clone(),
                    cover,
                    area,
                }
            }
        };
        fold(&mut cut, self.brush.keep, area, |x, y| cover.get(x, y, 0));
        repaint(doc, id, &layer, cut, result, area)
    }
}

/// adds a keep or an erase to what was done to a cutout by hand
fn fold(cut: &mut Cutout, keep: bool, area: IRect, cover: impl Fn(i32, i32) -> f32 + Sync) {
    let keep = f32::from(u8::from(keep));
    cut.touched
        .update(area, |x, y, v| v[0] += (1.0 - v[0]) * cover(x, y));
    cut.kept
        .update(area, |x, y, v| v[0] += (keep - v[0]) * cover(x, y));
}

/// puts a mask that changed inside `area` on the layer
fn repaint(
    doc: &mut ImageDocument,
    id: LayerId,
    layer: &Layer,
    mut cut: Cutout,
    mask: Raster,
    area: IRect,
) -> Result<(), String> {
    if cut.settings.decontaminate > 0.0 {
        let pic = picture(doc, id)?;
        // colours near the change go with the mask it changed
        let near = area
            .expand(EdgeColors::reach(pic.rect) as i32)
            .intersect(&pic.rect);
        let values = GrayBuf::from_raster(&mask, colors_reach(near, &pic));
        take_colors(&mut cut, layer, &values, &pic, near);
    }
    put_mask(doc, id, mask, cut);
    Ok(())
}

/// keeps or removes a whole object that was clicked on
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CutoutObject {
    pub id: Option<LayerId>,
    /// the click, in document pixels
    pub at: [f32; 2],
    /// true brings the object back, false takes it away
    pub keep: bool,
    /// the object the model picked before the command ran
    #[serde(skip)]
    pub found: Option<FoundObject>,
}

impl Edit for CutoutObject {
    const KIND: &'static str = "image.cutout.object";
    const TITLE: &'static str = "Keep or remove object";
    const DESCRIPTION: &'static str = "Keep or remove the object at a point of a cutout.";
    fn name(&self) -> String {
        if self.keep {
            "Keep object".into()
        } else {
            "Remove object".into()
        }
    }
    fn run(&mut self, doc: &mut ImageDocument) -> Result<(), String> {
        let id = pick(doc, self.id)?;
        let layer = subject(doc, id)?.clone();
        let mut cut = Cutout::of(&layer).ok_or("Remove the layer's background first.")?;
        let found = self.found.as_ref().ok_or(objects::NEEDS_MODEL)?;
        let cover = objects::cover(doc, &layer, found)?;
        let mut mask = layer
            .mask
            .as_ref()
            .map(|m| m.raster.clone())
            .ok_or("Remove the layer's background first.")?;
        let to = f32::from(u8::from(self.keep));
        mask.update(cover.rect, |x, y, v| {
            v[0] += (to - v[0]) * cover.get(x, y);
        });
        fold(&mut cut, self.keep, cover.rect, |x, y| cover.get(x, y));
        repaint(doc, id, &layer, cut, mask, cover.rect)
    }
}

/// takes every keep and erase stroke and click off again, leaving the settings alone
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ClearCutoutPaint {
    pub id: Option<LayerId>,
}

impl Edit for ClearCutoutPaint {
    const KIND: &'static str = "image.cutout.clear_paint";
    const TITLE: &'static str = "Clear touch ups";
    const DESCRIPTION: &'static str = "Undo every keep and erase stroke and click on a cutout.";
    fn run(&mut self, doc: &mut ImageDocument) -> Result<(), String> {
        let id = pick(doc, self.id)?;
        let layer = subject(doc, id)?.clone();
        let mut cut = Cutout::of(&layer).ok_or("Remove the layer's background first.")?;
        if !cut.painted() {
            return Err("There are no touch ups to clear.".into());
        }
        cut.touched = empty_gray();
        cut.kept = empty_gray();
        let pic = picture(doc, id)?;
        let (raster, mask) = mask_of(&cut, &pic, doc.depth);
        cut.colors = None;
        take_colors(&mut cut, &layer, &mask, &pic, pic.rect);
        put_mask(doc, id, raster, cut);
        Ok(())
    }
}

/// the layer's pixels with its edge colours painted in, for places that cannot keep the
/// two apart (applying the mask, photoshop files). none when there is nothing to paint in.
pub fn with_colors(layer: &Layer) -> Option<Raster> {
    let cut = layer
        .mask
        .as_ref()
        .filter(|m| m.enabled)?
        .cutout
        .as_deref()?;
    let colors = cut.live_colors(layer)?;
    let mut out = layer.raster()?.clone();
    out.update(colors.content_bounds(), |x, y, px| {
        let k = colors.get(x, y, 3);
        if k > 0.0 {
            for (c, v) in px.iter_mut().enumerate().take(3) {
                *v += (colors.get(x, y, c) - *v) * k;
            }
        }
    });
    Some(out)
}

/// the kept shadow as black pixels
pub fn shadow_pixels(cut: &Cutout, depth: Depth) -> Option<Raster> {
    let (shadow, strength) = cut.live_shadow()?;
    let mut out = Raster::rgba(depth);
    out.update(shadow.content_bounds(), |x, y, px| {
        px.copy_from_slice(&[0.0, 0.0, 0.0, shadow.get(x, y, 0) * strength]);
    });
    Some(out)
}

/// the raster behind one of a cutout's parts
pub fn part_of<'a>(doc: &'a ImageDocument, part: &Part) -> Option<&'a Raster> {
    let cut = |id: LayerId| doc.layer(id)?.mask.as_ref()?.cutout.as_deref();
    match part {
        Part::EdgeColors(id) => cut(*id)?.colors.as_ref(),
        Part::KeptShadow(id) => cut(*id)?.shadow.as_ref(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{Cmd, registry};
    use crate::compose::{self, CutoutPreview, CutoutView, Preview};
    use vellum_core::command::CommandRecord;
    use vellum_core::history::{History, HistoryLimits};

    const W: i32 = 120;
    const H: i32 = 90;

    /// a red disc with a soft edge on green, with a dark patch of shadow beside it
    fn cover(x: i32, y: i32) -> f32 {
        (26.0 - (x as f32 + 0.5 - 60.0).hypot(y as f32 + 0.5 - 40.0)).clamp(0.0, 4.0) / 4.0
    }

    fn photo(depth: Depth) -> (ImageDocument, LayerId) {
        let mut doc = ImageDocument::new("t", W as u32, H as u32, depth, Some([1.0; 4]));
        let id = doc.layers[0].id;
        doc.layer_mut(id)
            .and_then(Layer::raster_mut)
            .expect("raster")
            .update(IRect::of_size(W as u32, H as u32), |x, y, px| {
                let a = cover(x, y);
                let lit = if (60..100).contains(&x) && (60..78).contains(&y) {
                    0.5
                } else {
                    1.0
                };
                let back = [0.2 * lit, 0.8 * lit, 0.3 * lit];
                let front = [0.9, 0.1, 0.1];
                for c in 0..3 {
                    px[c] = front[c] * a + back[c] * (1.0 - a);
                }
                px[3] = 1.0;
            });
        doc.active = Some(id);
        (doc, id)
    }

    fn found(doc: &ImageDocument, id: LayerId) -> Found {
        // half size, like a model that is smaller than the picture
        let (w, h) = (W as u32 / 2, H as u32 / 2);
        let data = (0..(w * h) as i32)
            .map(|i| cover((i % w as i32) * 2 + 1, (i / w as i32) * 2 + 1))
            .collect();
        Found {
            matte: Arc::new(Matte {
                width: w,
                height: h,
                data,
            }),
            stamp: content_stamp(doc.layer(id).expect("layer")),
        }
    }

    struct Desk {
        doc: ImageDocument,
        id: LayerId,
        history: History<ImageDocument>,
    }

    impl Desk {
        fn new(depth: Depth) -> Self {
            let (doc, id) = photo(depth);
            let mut desk = Self {
                doc,
                id,
                history: History::new(HistoryLimits::default()),
            };
            let edit = RemoveBackground {
                id: Some(id),
                found: Some(found(&desk.doc, id)),
                ..Default::default()
            };
            desk.edit(edit).expect("remove");
            desk
        }

        fn edit<E: Edit>(&mut self, edit: E) -> Result<(), String> {
            self.history
                .execute(Box::new(Cmd::new(edit)), &mut self.doc)
                .map(|_| ())
                .map_err(|e| e.to_string())
        }

        fn set(&mut self, f: impl FnOnce(&mut CutoutSettings)) {
            let mut settings = self.cut().settings;
            f(&mut settings);
            self.edit(SetCutout::new(self.id, settings, None))
                .expect("set");
        }

        fn cut(&self) -> Cutout {
            Cutout::of(self.layer()).expect("cutout")
        }

        fn layer(&self) -> &Layer {
            self.doc.layer(self.id).expect("layer")
        }

        fn mask(&self, x: i32, y: i32) -> f32 {
            self.layer()
                .mask
                .as_ref()
                .expect("mask")
                .raster
                .get(x, y, 0)
        }

        fn shown(&self, preview: &Preview) -> Raster {
            let (g, n) = compose::build_raw(&self.doc, preview);
            let canvas = self.doc.canvas();
            flatten::node_to_raster(&g, n, canvas, self.doc.depth, self.doc.working())
                .expect("render")
        }

        fn stroke(&mut self, keep: bool, at: (f32, f32)) {
            let brush = CutoutBrush {
                keep,
                size: 16.0,
                hardness: 1.0,
            };
            let point = StrokePoint {
                x: at.0,
                y: at.1,
                pressure: 1.0,
                tilt_x: 0.0,
                tilt_y: 0.0,
            };
            self.edit(CutoutStroke {
                id: Some(self.id),
                brush,
                points: vec![point],
                live: None,
            })
            .expect("stroke");
        }
    }

    #[test]
    fn removing_a_background_makes_a_mask_and_leaves_the_pixels() {
        for depth in [Depth::U8, Depth::U16, Depth::F32] {
            let (doc, id) = photo(depth);
            let mut desk = Desk::new(depth);
            assert!(desk.mask(60, 40) > 0.99, "{depth:?} subject kept");
            assert!(desk.mask(5, 5) < 0.01, "{depth:?} background hidden");
            let now = desk.layer().raster().expect("raster");
            let was = doc.layer(id).and_then(Layer::raster).expect("raster");
            for (x, y) in [(5, 5), (60, 40), (34, 40)] {
                for c in 0..4 {
                    assert_eq!(now.get(x, y, c), was.get(x, y, c), "{depth:?} at {x},{y}");
                }
            }
            assert!(desk.history.undo(&mut desk.doc).expect("undo"));
            assert!(desk.layer().mask.is_none(), "one step");
        }
    }

    #[test]
    fn clean_edge_colours_show_and_can_be_turned_off() {
        let mut desk = Desk::new(Depth::U8);
        // the ramp at the left of the disc, where red and green mix
        let edge = (30..42)
            .find(|x| (0.3..0.7).contains(&desk.mask(*x, 40)))
            .expect("a soft edge");
        let green = |d: &Desk| d.shown(&Preview::default()).get(edge, 40, 1);
        let clean = green(&desk);
        assert!(clean < 0.2, "the green is gone from the edge: {clean}");
        desk.set(|s| s.decontaminate = 0.0);
        let plain = green(&desk);
        assert!(plain > clean + 0.15, "and back: {plain}");
    }

    #[test]
    fn brush_strokes_survive_the_sliders() {
        let mut desk = Desk::new(Depth::U8);
        desk.stroke(true, (15.0, 15.0));
        desk.stroke(false, (60.0, 40.0));
        assert!(desk.mask(15, 15) > 0.99 && desk.mask(60, 40) < 0.01);
        desk.set(|s| s.edge = 0.6);
        desk.set(|s| s.hair = 0.9);
        assert!(desk.mask(15, 15) > 0.99, "kept stays kept");
        assert!(desk.mask(60, 40) < 0.01, "erased stays erased");
        // painting over a spot again wins over the stroke before it
        desk.stroke(true, (60.0, 40.0));
        desk.set(|s| s.edge = -0.5);
        assert!(desk.mask(60, 40) > 0.99);
        desk.edit(ClearCutoutPaint { id: Some(desk.id) })
            .expect("clear");
        assert!(desk.mask(15, 15) < 0.01 && desk.mask(60, 40) > 0.99);
    }

    /// a click on a square of 20 pixels around a point
    fn object(desk: &Desk, keep: bool, at: (i32, i32)) -> CutoutObject {
        let layer = desk.layer();
        let logits = (0..W * H)
            .map(|i| 10 - (i % W - at.0).abs().max((i / W - at.1).abs()))
            .map(|v| v as f32 * 4.0)
            .collect();
        CutoutObject {
            id: Some(desk.id),
            at: [at.0 as f32, at.1 as f32],
            keep,
            found: Some(FoundObject {
                mask: Arc::new(vellum_ai::ObjectMask {
                    width: W as u32,
                    height: H as u32,
                    logits,
                    score: 1.0,
                }),
                stamp: content_stamp(layer),
                rect: layer.bounds(),
            }),
        }
    }

    #[test]
    fn clicked_objects_merge_into_the_mask_like_strokes() {
        let mut desk = Desk::new(Depth::U8);
        assert!(desk.mask(15, 70) < 0.01 && desk.mask(60, 40) > 0.99);
        desk.edit(object(&desk, true, (15, 70))).expect("keep");
        desk.edit(object(&desk, false, (60, 40))).expect("remove");
        assert!(desk.mask(15, 70) > 0.99, "brought back");
        assert!(desk.mask(60, 40) < 0.01, "taken away");
        assert!(desk.mask(60, 22) > 0.99, "the rest of the subject stays");
        assert!(desk.cut().painted());
        // the sliders redo the edge under the clicks
        desk.set(|s| s.edge = 0.6);
        desk.set(|s| s.hair = 0.9);
        assert!(desk.mask(15, 70) > 0.99 && desk.mask(60, 40) < 0.01);
        // the last one wins, whether it was a brush or a click
        desk.stroke(false, (15.0, 70.0));
        assert!(desk.mask(15, 70) < 0.01);
        desk.edit(object(&desk, true, (15, 70))).expect("again");
        assert!(desk.mask(15, 70) > 0.99);
        desk.history.undo(&mut desk.doc).expect("undo");
        assert!(desk.mask(15, 70) < 0.01);
        desk.edit(ClearCutoutPaint { id: Some(desk.id) })
            .expect("clear");
        assert!(desk.mask(15, 70) < 0.01 && desk.mask(60, 40) > 0.99);
    }

    #[test]
    fn a_live_stroke_and_its_replay_make_the_same_mask() {
        let mut live = Desk::new(Depth::U8);
        let mut again = Desk::new(Depth::U8);
        let brush = CutoutBrush {
            keep: true,
            size: 14.0,
            hardness: 0.3,
        };
        let points: Vec<StrokePoint> = (0..6)
            .map(|i| StrokePoint {
                x: 10.0 + i as f32 * 6.0,
                y: 30.0 + i as f32,
                pressure: 1.0,
                tilt_x: 0.0,
                tilt_y: 0.0,
            })
            .collect();
        let base = live.layer().mask.as_ref().expect("mask").raster.clone();
        let mut stroke = brush.begin(&live.doc, live.id).expect("begin");
        for p in &points {
            stroke.add(&[*p]);
        }
        stroke.finish();
        let id = live.id;
        live.edit(CutoutStroke::from_stroke(id, brush, &stroke, base))
            .expect("live");
        let record = CommandRecord::new(
            CutoutStroke::KIND,
            serde_json::json!({ "id": id, "brush": brush, "points": points }),
        );
        let cmd = registry().instantiate(&record).expect("command");
        again.history.execute(cmd, &mut again.doc).expect("replay");
        for y in 0..H {
            for x in 0..W {
                assert!(
                    (live.mask(x, y) - again.mask(x, y)).abs() < 0.005,
                    "{x},{y}"
                );
            }
        }
    }

    #[test]
    fn a_slider_drag_is_one_step_and_other_changes_are_their_own() {
        let mut desk = Desk::new(Depth::U8);
        let steps = |d: &Desk| d.history.view().entries.len();
        let start = steps(&desk);
        for i in 1..5 {
            desk.set(|s| s.edge = i as f32 * 0.1);
        }
        assert_eq!(steps(&desk), start + 1);
        desk.set(|s| s.hair = 0.8);
        assert_eq!(steps(&desk), start + 2);
        let color = |v: f32| CutoutBackground::Color {
            color: [v, v, v, 1.0],
        };
        desk.set(|s| s.background = color(0.2));
        desk.set(|s| s.background = color(0.3));
        assert_eq!(
            steps(&desk),
            start + 3,
            "picking a colour, then changing it"
        );
        desk.set(|s| s.background = CutoutBackground::Blur { amount: 0.5 });
        assert_eq!(steps(&desk), start + 4);
    }

    #[test]
    fn new_backgrounds_go_in_one_layer_below() {
        let mut desk = Desk::new(Depth::U8);
        desk.set(|s| {
            s.background = CutoutBackground::Color {
                color: [0.0, 0.0, 1.0, 1.0],
            }
        });
        assert_eq!(desk.doc.layers.len(), 2);
        assert_eq!(desk.doc.layers[1].id, desk.id, "the subject stays on top");
        assert_eq!(desk.doc.active, Some(desk.id));
        let out = desk.shown(&Preview::default());
        assert!(out.get(5, 5, 2) > 0.99 && out.get(5, 5, 1) < 0.01);

        desk.set(|s| s.background = CutoutBackground::Blur { amount: 0.4 });
        assert_eq!(desk.doc.layers.len(), 2, "the same layer changes");
        let out = desk.shown(&Preview::default());
        assert!(
            (out.get(5, 5, 1) - 0.8).abs() < 0.05,
            "{}",
            out.get(5, 5, 1)
        );
        assert!(
            desk.doc.layers[0].raster().expect("pixels").get(60, 40, 0) < 0.35,
            "no red behind the subject"
        );

        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("sky.png");
        image::RgbaImage::from_pixel(10, 10, image::Rgba([255, 255, 0, 255]))
            .save(&path)
            .expect("save");
        desk.set(|s| {
            s.background = CutoutBackground::Picture {
                path: path.display().to_string(),
            }
        });
        let out = desk.shown(&Preview::default());
        for (x, y) in [(1, 1), (W - 2, H - 2)] {
            assert!(
                out.get(x, y, 0) > 0.95 && out.get(x, y, 2) < 0.05,
                "covers {x},{y}"
            );
        }

        // deleted by hand, then picked again
        let below = desk.doc.layers[0].id;
        desk.edit(crate::commands::RemoveLayers { ids: vec![below] })
            .expect("remove");
        desk.set(|s| s.background = CutoutBackground::Blur { amount: 0.1 });
        assert_eq!(desk.doc.layers.len(), 2);
        desk.set(|s| s.background = CutoutBackground::Transparent);
        assert_eq!(desk.doc.layers.len(), 1);
        assert_eq!(desk.shown(&Preview::default()).get(5, 5, 3), 0.0);
    }

    #[test]
    fn shadows_are_kept_added_or_removed() {
        let mut desk = Desk::new(Depth::U8);
        let at = |d: &Desk, x: i32, y: i32| d.shown(&Preview::default()).get(x, y, 3);
        assert_eq!(at(&desk, 92, 70), 0.0, "removed to begin with");
        desk.set(|s| s.shadow = CutoutShadow::Keep { strength: 1.0 });
        let full = at(&desk, 92, 70);
        assert!((full - 0.5).abs() < 0.12, "{full}");
        assert!(at(&desk, 8, 40) < 0.03, "only the shadow comes back");
        desk.set(|s| s.shadow = CutoutShadow::Keep { strength: 0.5 });
        assert!((at(&desk, 92, 70) - full / 2.0).abs() < 0.03);
        desk.set(|s| {
            s.shadow = CutoutShadow::Drop {
                opacity: 0.6,
                angle: 90.0,
                distance: 12.0,
                size: 2.0,
            }
        });
        let style = desk.layer().style.clone().expect("a drop shadow");
        assert_eq!(style.drop_shadow.expect("shadow").distance, 12.0);
        // light from above throws it down
        assert!(at(&desk, 60, 74) > 0.4, "{}", at(&desk, 60, 74));
        desk.set(|s| s.shadow = CutoutShadow::Remove);
        assert!(desk.layer().style.is_none());
        assert_eq!(at(&desk, 60, 74), 0.0);
    }

    #[test]
    fn a_mask_drawn_before_keeps_hiding_what_it_hid() {
        let (mut doc, id) = photo(Depth::U8);
        let mut mask = Raster::gray(Depth::U8, 1.0);
        mask.update(IRect::new(0, 0, 60, H as u32), |_, _, v| v[0] = 0.0);
        doc.layer_mut(id).expect("layer").mask = Some(LayerMask::new(mask));
        let mut edit = RemoveBackground {
            id: Some(id),
            found: Some(found(&doc, id)),
            ..Default::default()
        };
        edit.run(&mut doc).expect("remove");
        let m = &doc
            .layer(id)
            .and_then(|l| l.mask.as_ref())
            .expect("mask")
            .raster;
        assert!(m.get(45, 40, 0) < 0.02 && m.get(75, 40, 0) > 0.98);
    }

    #[test]
    fn painting_the_mask_elsewhere_is_the_new_starting_point() {
        let mut desk = Desk::new(Depth::U8);
        desk.set(|s| s.edge = 0.5);
        let mask = desk
            .doc
            .layer_mut(desk.id)
            .and_then(|l| l.mask.as_mut())
            .expect("mask");
        mask.raster
            .update(IRect::new(0, 0, 12, 12), |_, _, v| v[0] = 1.0);
        let cut = desk.cut();
        assert_eq!((cut.settings.edge, cut.settings.hair), (0.0, 0.0));
        desk.set(|s| s.edge = -0.4);
        assert!(desk.mask(4, 4) > 0.99, "the outside change is kept");
    }

    #[test]
    fn moves_and_canvas_changes_carry_the_cutout_along() {
        let mut desk = Desk::new(Depth::U8);
        desk.stroke(true, (15.0, 15.0));
        desk.set(|s| s.shadow = CutoutShadow::Keep { strength: 1.0 });
        let before = desk.cut();
        desk.edit(crate::commands::OffsetLayers {
            ids: vec![desk.id],
            dx: 7,
            dy: -3,
        })
        .expect("move");
        let after = desk.cut();
        assert_eq!(after.settings, before.settings, "still in step");
        assert!(after.painted() && after.colors.is_some());
        assert!(after.live_colors(desk.layer()).is_some());
        desk.set(|s| s.edge = 0.2);
        assert!(desk.mask(22, 12) > 0.99, "the stroke moved too");

        desk.edit(crate::canvas::OrientCanvas {
            op: crate::canvas::Orient::FlipHorizontal,
        })
        .expect("flip");
        assert!(desk.cut().live_colors(desk.layer()).is_some());
        assert_eq!(desk.cut().settings.edge, 0.2);
        desk.set(|s| s.edge = 0.0);
        assert!(desk.mask(W - 1 - 22, 12) > 0.99);
    }

    #[test]
    fn a_copy_keeps_its_cutout() {
        let mut desk = Desk::new(Depth::U8);
        desk.set(|s| s.background = CutoutBackground::Blur { amount: 0.2 });
        desk.edit(crate::commands::DuplicateLayer { id: Some(desk.id) })
            .expect("copy");
        let copy = desk.doc.active_layer().expect("copy");
        assert_ne!(copy.id, desk.id);
        let cut = Cutout::of(copy).expect("cutout");
        assert!(cut.live_colors(copy).is_some());
        assert_eq!(cut.settings.hair, CutoutSettings::default().hair);
        assert_eq!(cut.background, None, "the background belongs to the first");
    }

    #[test]
    fn changed_pixels_do_not_show_old_edge_colours() {
        let mut desk = Desk::new(Depth::U8);
        let area = desk.doc.canvas();
        desk.doc
            .layer_mut(desk.id)
            .and_then(Layer::raster_mut)
            .expect("raster")
            .update(area, |_, _, px| px.copy_from_slice(&[0.0, 0.0, 1.0, 1.0]));
        let out = desk.shown(&Preview::default());
        for x in 30..45 {
            if out.get(x, 40, 3) > 0.05 {
                assert!(out.get(x, 40, 0) < 0.02, "red left at {x}");
            }
        }
    }

    #[test]
    fn a_saved_cutout_opens_with_everything_still_adjustable() {
        let mut desk = Desk::new(Depth::U8);
        desk.stroke(true, (15.0, 15.0));
        desk.set(|s| {
            s.edge = 0.3;
            s.shadow = CutoutShadow::Keep { strength: 0.7 };
            s.background = CutoutBackground::Blur { amount: 0.3 };
        });
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("cut.vellum");
        crate::format::save(&desk.doc, &path, None).expect("save");
        let shown = desk.shown(&Preview::default());
        let mut opened = Desk {
            doc: crate::format::open(&path).expect("open"),
            id: desk.id,
            history: History::new(HistoryLimits::default()),
        };
        assert_eq!(opened.cut().settings, desk.cut().settings);
        assert_eq!(opened.cut().background, desk.cut().background);
        let again = opened.shown(&Preview::default());
        for (x, y) in [(5, 5), (15, 15), (36, 40), (60, 40), (92, 70)] {
            for c in 0..4 {
                assert!((shown.get(x, y, c) - again.get(x, y, c)).abs() < 0.01);
            }
        }
        opened.set(|s| s.edge = 0.0);
        assert!(opened.mask(15, 15) > 0.99);
    }

    #[test]
    fn applying_the_mask_keeps_the_look() {
        let mut desk = Desk::new(Depth::U8);
        desk.set(|s| s.shadow = CutoutShadow::Keep { strength: 1.0 });
        let before = desk.shown(&Preview::default());
        desk.edit(crate::commands::RemoveMask {
            id: Some(desk.id),
            apply: true,
        })
        .expect("apply");
        let after = desk.shown(&Preview::default());
        for y in 0..H {
            for x in 0..W {
                for c in 0..4 {
                    // colours of nearly see through pixels do not matter
                    let k = if c == 3 { 1.0 } else { before.get(x, y, 3) };
                    let d = (before.get(x, y, c) - after.get(x, y, c)).abs() * k;
                    assert!(d < 0.03, "{x},{y} channel {c}: {d}");
                }
            }
        }
    }

    #[test]
    fn every_view_shows_what_it_says() {
        let mut desk = Desk::new(Depth::U8);
        desk.set(|s| {
            s.background = CutoutBackground::Color {
                color: [0.0, 0.0, 1.0, 1.0],
            }
        });
        let at = |view, x, y| {
            let out = desk.shown(&Preview {
                cutout: Some(CutoutPreview {
                    layer: desk.id,
                    view,
                    color: [1.0, 1.0, 0.0],
                }),
                ..Default::default()
            });
            [0, 1, 2, 3].map(|c| out.get(x, y, c))
        };
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 0.03);
        let photo = [0.2, 0.8, 0.3, 1.0];
        let original = at(CutoutView::Original, 5, 5);
        assert!(near(original, photo), "{original:?}");
        let tinted = at(CutoutView::Overlay, 5, 5);
        assert!(tinted[0] > 0.6 && tinted[1] < 0.45, "{tinted:?}");
        let kept = at(CutoutView::Overlay, 60, 40);
        assert!(near(kept, [0.9, 0.1, 0.1, 1.0]), "{kept:?}");
        assert_eq!(at(CutoutView::Checkerboard, 5, 5)[3], 0.0);
        assert!(near(at(CutoutView::Color, 5, 5), [1.0, 1.0, 0.0, 1.0]));
        assert!(near(at(CutoutView::Result, 5, 5), [0.0, 0.0, 1.0, 1.0]));
    }

    #[test]
    fn work_done_ahead_is_used_only_if_nothing_changed() {
        let (doc, id) = photo(Depth::U8);
        let edit = RemoveBackground {
            id: Some(id),
            found: Some(found(&doc, id)),
            ..Default::default()
        };
        let ready = Cmd::ahead(edit.clone(), &doc).expect("ahead");
        let mut history = History::new(HistoryLimits::default());
        let mut same = doc.clone();
        history.execute(Box::new(ready), &mut same).expect("same");
        assert!(same.layer(id).is_some_and(|l| l.mask.is_some()));

        // a layer added meanwhile is not lost
        let ready = Cmd::ahead(edit, &doc).expect("ahead");
        let mut other = doc.clone();
        let extra = other.new_id();
        other
            .layers
            .push(Layer::pixels(extra, "new", Raster::rgba(Depth::U8)));
        history.execute(Box::new(ready), &mut other).expect("other");
        assert!(other.layer(extra).is_some());
        assert!(other.layer(id).is_some_and(|l| l.mask.is_some()));
    }

    #[test]
    fn layers_without_a_picture_are_refused_with_a_reason() {
        let (mut doc, id) = photo(Depth::U8);
        let photo = doc.layers.remove(0);
        let group = doc.new_id();
        doc.layers.push(Layer::group(group, "Group", vec![photo]));
        assert!(picture(&doc, id).is_ok());
        assert!(picture(&doc, group).unwrap_err().contains("one layer"));
        let empty = doc.new_id();
        doc.layers
            .push(Layer::pixels(empty, "Empty", Raster::rgba(Depth::U8)));
        assert!(picture(&doc, empty).unwrap_err().contains("is empty"));
    }

    #[test]
    fn a_small_picture_is_blended_up_for_a_model() {
        let mut r = Raster::rgba(Depth::U8);
        let two = IRect::of_size(2, 1);
        r.write(two, &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0]);
        let up = draw_at(&ColorBuf::from_raster(&r, two), 8, 1);
        let red: Vec<f32> = up.iter().step_by(3).copied().collect();
        assert!(red.windows(2).all(|w| w[0] <= w[1]), "{red:?}");
        assert!(red[0] == 0.0 && red[7] == 1.0);
        assert!((red[3] + red[4] - 1.0).abs() < 1e-3 && red[4] - red[3] < 0.3);
    }

    #[test]
    fn a_model_gets_the_whole_picture_at_its_own_size() {
        let (doc, id) = photo(Depth::U8);
        let pic = picture(&doc, id).expect("picture");
        let small = draw_at(&pic, 40, 30);
        assert_eq!(small.len(), 40 * 30 * 3);
        let at = |x: usize, y: usize| &small[(y * 40 + x) * 3..][..3];
        assert!(at(20, 13)[0] > 0.85, "{:?}", at(20, 13));
        assert!((at(1, 1)[1] - 0.8).abs() < 0.02, "{:?}", at(1, 1));
        // bigger than the picture works too
        assert_eq!(draw_at(&pic, 300, 200).len(), 300 * 200 * 3);
    }
}
