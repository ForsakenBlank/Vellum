//! ai upscaling: the model redraws every picture layer two or four times bigger, tile by
//! tile, and everything else in the document (masks, text, shapes, guides) grows with it.

use serde::{Deserialize, Serialize};
use vellum_ai::{Enlarge, PhotoRepair, UpscaleModel};
use vellum_core::jobs::{JobContext, JobError};
use vellum_gpu::{IRect, WorkingSpace};

use crate::canvas::ImageSize;
use crate::commands::Edit;
use crate::cutout::{content_stamp, from_view, to_view};
use crate::document::{Content, ImageDocument, Layer, LayerId};
use crate::raster::{Depth, Raster};
use crate::selection::ColorBuf;
use crate::transform::{Interpolation, TransformSpec, transform_raster};

/// the most pixels an upscaled canvas or layer may have. at 8 bits that is 1.6 gigabytes.
const MOST_PIXELS: u64 = 400_000_000;

/// colours for the pixels of a tile that has see through parts, whose own colours are
/// black or stale: they take on the colours around them, so that no dark rim is drawn into
/// the edge. none when the whole tile is see through.
pub(crate) fn spread_colors(pixels: &[[f32; 4]], w: usize, h: usize) -> Option<Vec<f32>> {
    if pixels.iter().all(|p| p[3] >= 1.0) {
        return Some(pixels.iter().flat_map(|p| [p[0], p[1], p[2]]).collect());
    }
    if pixels.iter().all(|p| p[3] <= 0.0) {
        return None;
    }
    // smaller and smaller averages, each weighed by how solid its pixels are
    let mut levels = vec![(
        w,
        h,
        pixels
            .iter()
            .map(|p| [p[0] * p[3], p[1] * p[3], p[2] * p[3], p[3]])
            .collect::<Vec<_>>(),
    )];
    while let Some((lw, lh, last)) = levels.last()
        && (*lw > 1 || *lh > 1)
    {
        let (nw, nh) = (lw.div_ceil(2), lh.div_ceil(2));
        let mut next = vec![[0.0f32; 4]; nw * nh];
        for (i, p) in last.iter().enumerate() {
            let to = &mut next[i / lw / 2 * nw + i % lw / 2];
            for k in 0..4 {
                to[k] += p[k];
            }
        }
        levels.push((nw, nh, next));
    }
    // back up: what a level does not know well comes from the one below it
    let mut known: Vec<[f32; 3]> = Vec::new();
    let mut below = 1;
    for (lw, _, level) in levels.iter().rev() {
        known = level
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let sure = p[3].min(1.0);
                let own = if p[3] > 0.0 {
                    [p[0] / p[3], p[1] / p[3], p[2] / p[3]]
                } else {
                    [0.0; 3]
                };
                let wide = known
                    .get(i / lw / 2 * below + i % lw / 2)
                    .copied()
                    .unwrap_or(own);
                std::array::from_fn(|k| own[k] * sure + wide[k] * (1.0 - sure))
            })
            .collect();
        below = *lw;
    }
    Some(known.into_iter().flatten().collect())
}

/// the colours of one tile of a layer, as the model wants them
fn tile_of(raster: &Raster, rect: IRect) -> Option<Vec<f32>> {
    let mut px = raster.read(rect);
    if raster.depth() == Depth::F32 {
        for p in px.as_chunks_mut::<4>().0 {
            for v in &mut p[..3] {
                *v = to_view(*v, Depth::F32).clamp(0.0, 1.0);
            }
        }
    }
    spread_colors(px.as_chunks::<4>().0, rect.w as usize, rect.h as usize)
}

/// the same, from a picture already drawn
pub(crate) fn tile_in(pic: &ColorBuf, rect: IRect) -> Option<Vec<f32>> {
    let px: Vec<[f32; 4]> = (rect.y..rect.bottom())
        .flat_map(|y| (rect.x..rect.right()).map(move |x| pic.get(x, y)))
        .collect();
    spread_colors(&px, rect.w as usize, rect.h as usize)
}

/// true if some pixel in `rect` is not solid
fn see_through(raster: &Raster, rect: IRect) -> bool {
    (rect.y..rect.bottom()).step_by(64).any(|y| {
        let strip = IRect::new(rect.x, y, rect.w, 64).intersect(&rect);
        raster
            .read(strip)
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] < 1.0)
    })
}

/// a layer's pixels `by` times bigger
pub fn bigger(
    raster: &Raster,
    by: u32,
    model: UpscaleModel,
    working: WorkingSpace,
    repair: &dyn PhotoRepair,
    progress: [f32; 2],
    ctx: &JobContext,
) -> Result<Raster, JobError> {
    let rect = raster.content_bounds();
    let depth = raster.depth();
    let mut out = Raster::rgba(depth);
    if rect.is_empty() {
        return Ok(out);
    }
    // the model knows only colours up to white. where the layer is see through, or brighter
    // than white, the plain way of making it bigger says the rest.
    let plain = if depth == Depth::F32 || see_through(raster, rect) {
        ctx.set_message("Growing the edges");
        let mut spec = TransformSpec::identity(rect);
        spec.interpolation = Interpolation::Bicubic;
        for c in &mut spec.corners {
            *c = c.map(|v| v * by as f32);
        }
        Some(transform_raster(raster, &spec, None, working, None).map_err(JobError::fatal)?)
    } else {
        None
    };
    let grown = IRect::new(
        rect.x * by as i32,
        rect.y * by as i32,
        rect.w * by,
        rect.h * by,
    );
    repair.enlarge(
        model,
        Enlarge {
            width: rect.w,
            height: rect.h,
            by,
            cut: &|t| {
                let part = IRect::new(rect.x + t.x as i32, rect.y + t.y as i32, t.width, t.height);
                tile_of(raster, part)
            },
            rows: &mut |y, rows| {
                let high = (rows.len() / 3) as u32 / grown.w;
                let band = IRect::new(grown.x, grown.y + y as i32, grown.w, high);
                let mut px: Vec<f32> = rows
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .flat_map(|p| {
                        let [r, g, b] = p.map(|v| from_view(v, depth));
                        [r, g, b, 1.0]
                    })
                    .collect();
                if let Some(plain) = &plain {
                    let old = plain.read(band);
                    let pairs = px
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(old.as_chunks::<4>().0);
                    for (p, o) in pairs {
                        p[3] = o[3];
                        if depth == Depth::F32 {
                            for k in 0..3 {
                                p[k] += o[k] - o[k].clamp(0.0, 1.0);
                            }
                        }
                        if o[3] <= 0.0 {
                            *p = [0.0; 4];
                        }
                    }
                }
                out.write(band, &px);
            },
        },
        progress,
        ctx,
    )?;
    Ok(out)
}

/// one layer after the model redrew it
#[derive(Debug, Clone)]
pub struct Bigger {
    pub layer: LayerId,
    /// the stamp of the pixels it was made from
    pub stamp: u64,
    pub raster: Raster,
}

/// the layers the model redraws: pixels, with something in them
fn pictures(doc: &ImageDocument) -> Vec<&Layer> {
    doc.all_layers()
        .into_iter()
        .filter(|l| matches!(&l.content, Content::Pixels(r) if !r.content_bounds().is_empty()))
        .collect()
}

/// says no to what cannot work, before anything is downloaded or run
pub fn check(doc: &ImageDocument, by: u32) -> Result<(), String> {
    if ![2, 4].contains(&by) {
        return Err("Pictures can be upscaled two or four times.".into());
    }
    let pictures = pictures(doc);
    if pictures.is_empty() {
        return Err(
            "There is no photo layer to upscale. Text and shapes stay sharp with Image size; rasterize a smart object first."
                .into(),
        );
    }
    let grow = u64::from(by) * u64::from(by);
    let largest = pictures
        .iter()
        .map(|l| l.bounds().area())
        .fold(doc.canvas().area(), u64::max);
    if largest * grow > MOST_PIXELS {
        let half = largest * 4 <= MOST_PIXELS && by == 4;
        return Err(format!(
            "The result would be {} megapixels, more than Vellum can hold. {}",
            largest * grow / 1_000_000,
            if half {
                "Upscale two times instead."
            } else {
                "Make the picture smaller or crop it first."
            }
        ));
    }
    Ok(())
}

/// has the model redraw every picture layer
pub fn redraw(
    doc: &ImageDocument,
    by: u32,
    model: UpscaleModel,
    repair: &dyn PhotoRepair,
    ctx: &JobContext,
) -> Result<Vec<Bigger>, JobError> {
    let layers = pictures(doc);
    let area = |l: &Layer| l.bounds().area() as f32;
    let all: f32 = layers.iter().map(|l| area(l)).sum();
    let mut done = 0.0;
    let mut out = Vec::with_capacity(layers.len());
    for layer in layers {
        let Content::Pixels(raster) = &layer.content else {
            continue;
        };
        let next = done + area(layer) / all;
        let raster = bigger(raster, by, model, doc.working(), repair, [done, next], ctx)?;
        done = next;
        out.push(Bigger {
            layer: layer.id,
            stamp: content_stamp(layer),
            raster,
        });
    }
    Ok(out)
}

/// makes the whole document bigger, with the picture layers as the model redrew them
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Upscale {
    /// 2 or 4
    pub by: u32,
    #[serde(default)]
    pub model: UpscaleModel,
    /// what the model drew. it runs in a job before the command does.
    #[serde(skip)]
    pub drawn: Option<Vec<Bigger>>,
}

impl Edit for Upscale {
    const KIND: &'static str = "image.image.upscale";
    const MOVES_CANVAS: bool = true;
    const TITLE: &'static str = "Upscale";
    const DESCRIPTION: &'static str = "Make the picture two or four times bigger with AI.";

    fn name(&self) -> String {
        format!("Upscale {}x", self.by)
    }

    fn run(&mut self, doc: &mut ImageDocument) -> Result<(), String> {
        let drawn = self
            .drawn
            .as_ref()
            .ok_or("Upscale needs the AI model, so run it from the Image menu.")?;
        check(doc, self.by)?;
        let mut ready = Vec::new();
        for layer in pictures(doc) {
            let made = drawn
                .iter()
                .find(|b| b.layer == layer.id && b.stamp == content_stamp(layer))
                .ok_or("The picture changed while the model worked on it. Run Upscale again.")?;
            ready.push(made);
        }
        // no need to grow pixels that are about to be replaced
        let depth = doc.depth;
        for made in &ready {
            if let Some(r) = doc.layer_mut(made.layer).and_then(Layer::raster_mut) {
                *r = Raster::rgba(depth);
            }
        }
        ImageSize {
            width: doc.width * self.by,
            height: doc.height * self.by,
            interpolation: Interpolation::Bicubic,
            resolution: None,
        }
        .run(doc)?;
        for made in ready {
            if let Some(r) = doc.layer_mut(made.layer).and_then(Layer::raster_mut) {
                *r = made.raster.clone();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn see_through_pixels_take_the_colours_beside_them() {
        // a red left half, half solid at its edge, and nothing on the right
        let (w, h) = (16usize, 8usize);
        let px: Vec<[f32; 4]> = (0..w * h)
            .map(|i| match i % w {
                0..6 => [1.0, 0.2, 0.1, 1.0],
                6 => [1.0, 0.2, 0.1, 0.5],
                _ => [0.0; 4],
            })
            .collect();
        let out = spread_colors(&px, w, h).unwrap();
        for p in out.as_chunks::<3>().0 {
            assert!(
                (p[0] - 1.0).abs() < 1e-4 && (p[1] - 0.2).abs() < 1e-4,
                "{p:?}"
            );
        }
        assert!(spread_colors(&[[0.3, 0.3, 0.3, 0.0]; 4], 2, 2).is_none());
        let solid = [[0.1, 0.2, 0.3, 1.0]; 4];
        assert_eq!(spread_colors(&solid, 2, 2).unwrap()[..3], [0.1, 0.2, 0.3]);
    }

    #[test]
    fn sizes_that_do_not_fit_are_refused_with_a_way_out() {
        let doc = |w, h| {
            let mut d = ImageDocument::empty("test", w, h, Depth::U8);
            let mut r = Raster::rgba(Depth::U8);
            r.write(IRect::of_size(1, 1), &[1.0; 4]);
            d.layers = vec![Layer::pixels(LayerId(1), "photo", r)];
            d
        };
        assert!(check(&doc(4000, 3000), 4).is_ok());
        assert!(
            check(&doc(8000, 6000), 4)
                .unwrap_err()
                .contains("two times")
        );
        assert!(check(&doc(20_000, 10_000), 2).unwrap_err().contains("crop"));
        assert!(check(&doc(100, 100), 3).is_err());
        let empty = ImageDocument::empty("test", 10, 10, Depth::U8);
        assert!(check(&empty, 2).unwrap_err().contains("no photo"));
    }
}
