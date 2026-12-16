//! cutting big images into overlapping tiles and stitching the model's output back
//! together without seams.
//!
//! tiles are all the same size, so models with a fixed input (lama takes 512 by 512) can
//! use them as they are. the last tile on each axis is moved back to end at the edge, so
//! it may overlap its neighbour by more than asked; that is fine because stitching divides
//! by the total weight. each tile's weight ramps up from its edge over the overlap on the
//! sides that meet another tile, and stays at 1 on the image's own edges, so neighbouring
//! tiles fade into each other instead of meeting at a hard line.

use crate::error::AiError;

/// one tile, in input pixels
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tile {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// where tiles start along one axis of `len` pixels. tiles are `tile` long and overlap by
/// at least `overlap`; the last one ends exactly at `len`.
pub fn axis_starts(len: u32, tile: u32, overlap: u32) -> Vec<u32> {
    if len == 0 {
        return Vec::new();
    }
    if tile >= len {
        return vec![0];
    }
    let step = tile.saturating_sub(overlap).max(1);
    let mut out = Vec::new();
    let mut at = 0u32;
    loop {
        if at + tile >= len {
            out.push(len - tile);
            break;
        }
        out.push(at);
        at += step;
    }
    out.dedup();
    out
}

/// the tiles that cover an image, row by row
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TilePlan {
    pub width: u32,
    pub height: u32,
    /// the side of a full tile; images smaller than this are one tile of their own size
    pub tile: u32,
    pub overlap: u32,
    pub tiles: Vec<Tile>,
}

impl TilePlan {
    /// plans square tiles of `tile` pixels overlapping by `overlap`. the overlap must be
    /// under half a tile, or a tile could be covered entirely by its neighbours.
    pub fn new(width: u32, height: u32, tile: u32, overlap: u32) -> Result<Self, AiError> {
        if width == 0 || height == 0 {
            return Err(AiError::Inference("the image is empty".into()));
        }
        if tile == 0 || overlap * 2 >= tile {
            return Err(AiError::Inference(format!(
                "a {tile} pixel tile cannot overlap by {overlap}"
            )));
        }
        let xs = axis_starts(width, tile, overlap);
        let ys = axis_starts(height, tile, overlap);
        let tiles = ys
            .iter()
            .flat_map(|&y| {
                xs.iter().map(move |&x| Tile {
                    x,
                    y,
                    width: tile.min(width),
                    height: tile.min(height),
                })
            })
            .collect();
        Ok(Self {
            width,
            height,
            tile,
            overlap,
            tiles,
        })
    }

    pub fn len(&self) -> usize {
        self.tiles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// the blend weight of one output pixel of a tile, at local output position `(px, py)`
    /// when the output is `scale` times the input
    pub fn weight(&self, tile: &Tile, px: u32, py: u32, scale: u32) -> f32 {
        let ramp = (self.overlap * scale) as f32;
        let along = |pos: u32, start: u32, len: u32, full: u32| -> f32 {
            if ramp <= 0.0 {
                return 1.0;
            }
            let len_out = len * scale;
            let t = pos as f32 + 0.5;
            let mut w = 1.0f32;
            if start > 0 {
                w = w.min(t / ramp);
            }
            if start + len < full {
                w = w.min((len_out as f32 - t) / ramp);
            }
            w.clamp(0.0, 1.0)
        };
        along(px, tile.x, tile.width, self.width) * along(py, tile.y, tile.height, self.height)
    }

    /// copies one tile out of an interleaved image with `channels` values per pixel
    pub fn cut(&self, tile: &Tile, image: &[f32], channels: usize) -> Vec<f32> {
        let row = self.width as usize * channels;
        let mut out = Vec::with_capacity(tile.width as usize * tile.height as usize * channels);
        for y in tile.y..tile.y + tile.height {
            let start = y as usize * row + tile.x as usize * channels;
            out.extend_from_slice(&image[start..start + tile.width as usize * channels]);
        }
        out
    }
}

/// adds up weighted tile outputs and divides at the end
pub struct Stitcher<'a> {
    plan: &'a TilePlan,
    channels: usize,
    scale: u32,
    sum: Vec<f32>,
    weights: Vec<f32>,
}

impl<'a> Stitcher<'a> {
    /// an output `scale` times the planned image, with `channels` values per pixel
    pub fn new(plan: &'a TilePlan, channels: usize, scale: u32) -> Self {
        let pixels = (plan.width * scale) as usize * (plan.height * scale) as usize;
        Self {
            plan,
            channels,
            scale,
            sum: vec![0.0; pixels * channels],
            weights: vec![0.0; pixels],
        }
    }

    /// adds a tile's output: `tile.width * scale` by `tile.height * scale` pixels,
    /// interleaved
    pub fn add(&mut self, tile: &Tile, output: &[f32]) -> Result<(), AiError> {
        let (tw, th) = (
            (tile.width * self.scale) as usize,
            (tile.height * self.scale) as usize,
        );
        if output.len() != tw * th * self.channels {
            return Err(AiError::Inference(format!(
                "a tile came back with {} values instead of {}",
                output.len(),
                tw * th * self.channels
            )));
        }
        let out_w = (self.plan.width * self.scale) as usize;
        let (ox, oy) = (
            (tile.x * self.scale) as usize,
            (tile.y * self.scale) as usize,
        );
        for py in 0..th {
            for px in 0..tw {
                let w = self.plan.weight(tile, px as u32, py as u32, self.scale);
                let dst = (oy + py) * out_w + ox + px;
                self.weights[dst] += w;
                let src = (py * tw + px) * self.channels;
                for c in 0..self.channels {
                    self.sum[dst * self.channels + c] += output[src + c] * w;
                }
            }
        }
        Ok(())
    }

    /// the stitched image. a pixel no tile reached (which a valid plan never leaves) is 0.
    pub fn finish(self) -> Vec<f32> {
        let channels = self.channels;
        let mut out = self.sum;
        for (i, w) in self.weights.iter().enumerate() {
            let px = &mut out[i * channels..(i + 1) * channels];
            if *w > 0.0 {
                px.iter_mut().for_each(|v| *v /= w);
            }
        }
        out
    }
}

/// runs `model` on every tile of `image` and stitches the result. `keep_going` is told how
/// many tiles are done and returns false to cancel.
pub fn run_tiled(
    plan: &TilePlan,
    image: &[f32],
    channels_in: usize,
    channels_out: usize,
    scale: u32,
    mut model: impl FnMut(&Tile, Vec<f32>) -> Result<Vec<f32>, AiError>,
    mut keep_going: impl FnMut(usize, usize) -> bool,
) -> Result<Vec<f32>, AiError> {
    let mut stitch = Stitcher::new(plan, channels_out, scale);
    for (i, tile) in plan.tiles.iter().enumerate() {
        if !keep_going(i, plan.len()) {
            return Err(AiError::Cancelled);
        }
        let output = model(tile, plan.cut(tile, image, channels_in))?;
        stitch.add(tile, &output)?;
    }
    keep_going(plan.len(), plan.len());
    Ok(stitch.finish())
}

/// the next smaller tile to try after running out of memory: half the size, kept a
/// multiple of `align` (models often need multiples of 8 or 32), and none below `min`
pub fn smaller_tile(tile: u32, align: u32, min: u32) -> Option<u32> {
    let align = align.max(1);
    let half = (tile / 2) / align * align;
    (half >= min.max(align) && half < tile).then_some(half)
}

/// the tile sizes to try in turn, largest first, starting below the image's longer side
pub fn tile_ladder(width: u32, height: u32, start: u32, align: u32, min: u32) -> Vec<u32> {
    let longest = width.max(height);
    let mut out = Vec::new();
    let mut tile = Some(start);
    while let Some(t) = tile {
        if t < longest {
            out.push(t);
        }
        tile = smaller_tile(t, align, min);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_starts_cover_the_line_and_end_at_the_edge() {
        assert_eq!(axis_starts(100, 200, 16), vec![0]);
        assert_eq!(axis_starts(100, 100, 16), vec![0]);
        assert_eq!(axis_starts(0, 64, 8), Vec::<u32>::new());
        // step 48: 0, 48, then the last tile moves back to end at 160
        assert_eq!(axis_starts(160, 64, 16), vec![0, 48, 96]);
        assert_eq!(axis_starts(170, 64, 16), vec![0, 48, 96, 106]);
        for len in [65u32, 127, 500, 1001, 4000] {
            for (tile, overlap) in [(64u32, 8u32), (512, 32), (256, 0)] {
                let starts = axis_starts(len, tile, overlap);
                let tile = tile.min(len);
                assert_eq!(starts[0], 0);
                assert_eq!(starts.last().copied().unwrap() + tile, len);
                for pair in starts.windows(2) {
                    // neighbours overlap by at least what was asked, and never leave a gap
                    assert!(
                        pair[0] + tile >= pair[1] + overlap,
                        "{len} {tile} {overlap}: {starts:?}"
                    );
                    assert!(pair[1] > pair[0]);
                }
            }
        }
    }

    #[test]
    fn plans_rows_of_same_sized_tiles() {
        let plan = TilePlan::new(1000, 600, 512, 32).unwrap();
        // x: 0, 480 (+512 = 992 < 1000), then 488; y: 0, then 88
        assert_eq!(plan.len(), 6);
        assert!(plan.tiles.iter().all(|t| t.width == 512 && t.height == 512));
        assert!(
            plan.tiles
                .iter()
                .all(|t| t.x + t.width <= 1000 && t.y + t.height <= 600)
        );
        let small = TilePlan::new(300, 200, 512, 32).unwrap();
        assert_eq!(
            small.tiles,
            vec![Tile {
                x: 0,
                y: 0,
                width: 300,
                height: 200
            }]
        );
        assert!(TilePlan::new(100, 100, 64, 32).is_err());
        assert!(TilePlan::new(0, 100, 64, 8).is_err());
    }

    #[test]
    fn weights_fade_only_where_tiles_meet() {
        let plan = TilePlan::new(200, 100, 100, 20).unwrap();
        let left = plan.tiles[0];
        let right = *plan.tiles.last().unwrap();
        // the image edges keep full weight
        assert_eq!(plan.weight(&left, 0, 0, 1), 1.0);
        assert_eq!(plan.weight(&right, 99, 99, 1), 1.0);
        // inner edges fade out
        assert!(plan.weight(&left, 99, 50, 1) < 0.05);
        assert!(plan.weight(&right, 0, 50, 1) < 0.05);
        assert_eq!(plan.weight(&left, 50, 50, 1), 1.0);
        // where exactly two tiles overlap by the ramp, the weights add up to one
        let plan = TilePlan::new(180, 100, 100, 20).unwrap();
        assert_eq!(plan.tiles.len(), 2);
        let (a, b) = (plan.tiles[0], plan.tiles[1]);
        assert_eq!(b.x, 80);
        for x in 80..100u32 {
            let sum = plan.weight(&a, x, 10, 1) + plan.weight(&b, x - 80, 10, 1);
            assert!((sum - 1.0).abs() < 1e-5, "{x}: {sum}");
        }
    }

    fn gradient(w: u32, h: u32, channels: usize) -> Vec<f32> {
        (0..h)
            .flat_map(|y| {
                (0..w).flat_map(move |x| {
                    (0..channels).map(move |c| (x * 3 + y * 7 + c as u32) as f32)
                })
            })
            .collect()
    }

    #[test]
    fn stitching_an_identity_model_gives_back_the_image() {
        let (w, h) = (333u32, 211u32);
        let image = gradient(w, h, 3);
        for (tile, overlap) in [(64u32, 16u32), (100, 0), (128, 40), (512, 32)] {
            let plan = TilePlan::new(w, h, tile, overlap).unwrap();
            let out = run_tiled(&plan, &image, 3, 3, 1, |_, t| Ok(t), |_, _| true).unwrap();
            let worst = out
                .iter()
                .zip(&image)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max);
            assert!(
                worst < 1e-3,
                "tile {tile} overlap {overlap}: off by {worst}"
            );
        }
    }

    #[test]
    fn stitching_a_scaled_output_lines_up() {
        // a 2x nearest neighbour "upscaler" stitched from tiles equals the whole image upscaled
        let (w, h) = (90u32, 70u32);
        let image = gradient(w, h, 1);
        let upscale = |src: &[f32], sw: u32, sh: u32| -> Vec<f32> {
            (0..sh * 2)
                .flat_map(|y| (0..sw * 2).map(move |x| (x / 2, y / 2)))
                .map(|(x, y)| src[(y * sw + x) as usize])
                .collect()
        };
        let plan = TilePlan::new(w, h, 32, 8).unwrap();
        let out = run_tiled(
            &plan,
            &image,
            1,
            1,
            2,
            |t, data| Ok(upscale(&data, t.width, t.height)),
            |_, _| true,
        )
        .unwrap();
        let whole = upscale(&image, w, h);
        let worst = out
            .iter()
            .zip(&whole)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(worst < 1e-3, "off by {worst}");
    }

    #[test]
    fn overlapping_tiles_hide_a_seam() {
        // each tile is shifted by a different amount, like a model that sees a little less
        // context at its edges. with overlap, the change across a tile border is spread
        // over the ramp instead of jumping in one pixel.
        let (w, h) = (200u32, 40u32);
        let image = vec![0.5f32; (w * h) as usize];
        let jump = |overlap: u32| {
            let plan = TilePlan::new(w, h, 100, overlap).unwrap();
            let out = run_tiled(
                &plan,
                &image,
                1,
                1,
                1,
                |t, mut d| {
                    let shift = if t.x == 0 { 0.0 } else { 0.2 };
                    d.iter_mut().for_each(|v| *v += shift);
                    Ok(d)
                },
                |_, _| true,
            )
            .unwrap();
            let row = &out[(20 * w) as usize..(21 * w) as usize];
            row.windows(2)
                .map(|p| (p[1] - p[0]).abs())
                .fold(0.0, f32::max)
        };
        assert!((jump(0) - 0.2).abs() < 1e-5);
        assert!(jump(24) < 0.02, "{}", jump(24));
    }

    #[test]
    fn a_tile_of_the_wrong_size_is_refused() {
        let plan = TilePlan::new(64, 64, 32, 8).unwrap();
        let mut stitch = Stitcher::new(&plan, 3, 1);
        assert!(stitch.add(&plan.tiles[0], &[0.0; 10]).is_err());
    }

    #[test]
    fn cancel_stops_between_tiles() {
        let plan = TilePlan::new(256, 256, 64, 8).unwrap();
        let image = vec![0.0; 256 * 256];
        let mut ran = 0;
        let err = run_tiled(
            &plan,
            &image,
            1,
            1,
            1,
            |_, d| {
                ran += 1;
                Ok(d)
            },
            |done, _| done < 3,
        )
        .unwrap_err();
        assert_eq!(err, AiError::Cancelled);
        assert_eq!(ran, 3);
    }

    #[test]
    fn tile_ladders_halve_and_stay_aligned() {
        assert_eq!(smaller_tile(1024, 32, 128), Some(512));
        assert_eq!(smaller_tile(200, 32, 64), Some(96));
        assert_eq!(smaller_tile(128, 32, 128), None);
        assert_eq!(smaller_tile(48, 64, 1), None);
        assert_eq!(
            tile_ladder(4000, 3000, 1024, 32, 128),
            vec![1024, 512, 256, 128]
        );
        // tiles as big as the image are no help, so they are skipped
        assert_eq!(tile_ladder(600, 400, 1024, 32, 128), vec![512, 256, 128]);
        assert_eq!(tile_ladder(100, 100, 1024, 32, 128), Vec::<u32>::new());
    }
}
