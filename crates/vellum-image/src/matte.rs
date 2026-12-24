//! the maths behind the background remover: fitting a coarse mask to the picture's own
//! edges, softening or sharpening it, taking the old background's colour out of the edge,
//! and telling a cast shadow from the background it falls on.
//!
//! nothing here knows about documents. slow parts work on a grid of cells averaged from
//! the picture, small enough to be quick on any size, and only the last step looks at
//! every pixel. that is the "fast guided filter" idea: how the mask follows the picture's
//! colours changes slowly, so it can be worked out small, while the picture itself gives
//! the detail.

use rayon::prelude::*;
use vellum_gpu::IRect;

use crate::selection::{ColorBuf, GrayBuf};

/// the most cells a grid may have, about what a slider can redo while it is dragged
const MAX_CELLS: f32 = 1_500_000.0;

/// values averaged over square cells of a rectangle of the document
#[derive(Debug, Clone)]
pub struct Grid<const N: usize> {
    pub rect: IRect,
    /// pixels along the side of a cell
    pub step: u32,
    pub w: usize,
    pub h: usize,
    pub data: Vec<[f32; N]>,
}

impl<const N: usize> Grid<N> {
    /// averages `f` over each cell
    pub fn average(rect: IRect, step: u32, f: impl Fn(i32, i32) -> [f32; N] + Sync) -> Self {
        Self::average_unless(rect, step, |_, _| None, f)
    }

    /// like [`Grid::average`], but a cell takes the value `known` gives for its first
    /// pixel when there is one, without looking at the rest
    fn average_unless(
        rect: IRect,
        step: u32,
        known: impl Fn(i32, i32) -> Option<[f32; N]> + Sync,
        f: impl Fn(i32, i32) -> [f32; N] + Sync,
    ) -> Self {
        let step = step.max(1);
        let (w, h) = (
            rect.w.div_ceil(step).max(1) as usize,
            rect.h.div_ceil(step).max(1) as usize,
        );
        let mut data = vec![[0.0; N]; w * h];
        data.par_chunks_mut(w).enumerate().for_each(|(cy, row)| {
            let y0 = rect.y + (cy as u32 * step) as i32;
            let y1 = (y0 + step as i32).min(rect.bottom());
            for (cx, out) in row.iter_mut().enumerate() {
                let x0 = rect.x + (cx as u32 * step) as i32;
                let x1 = (x0 + step as i32).min(rect.right());
                if let Some(v) = known(x0, y0) {
                    *out = v;
                    continue;
                }
                for y in y0..y1 {
                    for x in x0..x1 {
                        let v = f(x, y);
                        for c in 0..N {
                            out[c] += v[c];
                        }
                    }
                }
                let n = ((x1 - x0).max(0) * (y1 - y0).max(0)).max(1) as f32;
                out.iter_mut().for_each(|v| *v /= n);
            }
        });
        Self {
            rect,
            step,
            w,
            h,
            data,
        }
    }

    /// the same grid holding something else
    fn with<const M: usize>(&self, data: Vec<[f32; M]>) -> Grid<M> {
        Grid {
            rect: self.rect,
            step: self.step,
            w: self.w,
            h: self.h,
            data,
        }
    }

    /// where a pixel falls between cell centres: the four cells and how far along it is
    #[inline]
    fn place(&self, x: i32, y: i32) -> ([usize; 4], f32, f32) {
        let s = self.step as f32;
        let u = (((x - self.rect.x) as f32 + 0.5) / s - 0.5).clamp(0.0, (self.w - 1) as f32);
        let v = (((y - self.rect.y) as f32 + 0.5) / s - 0.5).clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (u as usize, v as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        (
            [
                y0 * self.w + x0,
                y0 * self.w + x1,
                y1 * self.w + x0,
                y1 * self.w + x1,
            ],
            u - x0 as f32,
            v - y0 as f32,
        )
    }

    /// the value at a document pixel, blended between the cells around it
    #[inline]
    pub fn at(&self, x: i32, y: i32) -> [f32; N] {
        let ([a, b, c, d], fx, fy) = self.place(x, y);
        let (a, b, c, d) = (&self.data[a], &self.data[b], &self.data[c], &self.data[d]);
        std::array::from_fn(|i| {
            let top = a[i] + (b[i] - a[i]) * fx;
            let low = c[i] + (d[i] - c[i]) * fx;
            top + (low - top) * fy
        })
    }

    fn blurred(&self, radius: usize) -> Self {
        self.with(soften(&self.data, self.w, self.h, radius))
    }
}

/// the cell size that keeps `rect` under the cell limit, at least `least` pixels
fn step_for(rect: IRect, least: f32) -> u32 {
    let area = rect.w as f32 * rect.h as f32;
    least.max((area / MAX_CELLS).sqrt()).ceil().max(1.0) as u32
}

fn short_side(rect: IRect) -> f32 {
    rect.w.min(rect.h) as f32
}

/// the mean over a square window of `radius` cells each way. the window shrinks at the
/// edges, so a subject that touches the picture's edge does not fade there.
pub fn box_mean<const N: usize>(
    src: &[[f32; N]],
    w: usize,
    h: usize,
    radius: usize,
) -> Vec<[f32; N]> {
    if radius == 0 || w == 0 || h == 0 {
        return src.to_vec();
    }
    let mut rows = vec![[0.0f32; N]; w * h];
    rows.par_chunks_mut(w).enumerate().for_each(|(y, out)| {
        let line = &src[y * w..(y + 1) * w];
        let mut sum = [0.0f64; N];
        for v in &line[..radius.min(w)] {
            for c in 0..N {
                sum[c] += f64::from(v[c]);
            }
        }
        for (x, o) in out.iter_mut().enumerate() {
            if x + radius < w {
                for c in 0..N {
                    sum[c] += f64::from(line[x + radius][c]);
                }
            }
            if x > radius {
                for c in 0..N {
                    sum[c] -= f64::from(line[x - radius - 1][c]);
                }
            }
            let n = ((x + radius).min(w - 1) - x.saturating_sub(radius) + 1) as f64;
            *o = sum.map(|v| (v / n) as f32);
        }
    });
    let mut out = vec![[0.0f32; N]; w * h];
    // bands of rows run side by side, each starting its own running sum
    let band = h.div_ceil(rayon::current_num_threads()).max(16);
    out.par_chunks_mut(w * band)
        .enumerate()
        .for_each(|(b, part)| {
            let first = b * band;
            let row = |y: usize| &rows[y * w..(y + 1) * w];
            let mut sum = vec![[0.0f64; N]; w];
            for y in first.saturating_sub(radius)..(first + radius).min(h) {
                add_row(&mut sum, row(y), 1.0);
            }
            for (i, line) in part.chunks_mut(w).enumerate() {
                let y = first + i;
                if y + radius < h {
                    add_row(&mut sum, row(y + radius), 1.0);
                }
                if i > 0 && y > radius {
                    add_row(&mut sum, row(y - radius - 1), -1.0);
                }
                let n = ((y + radius).min(h - 1) - y.saturating_sub(radius) + 1) as f64;
                for (o, s) in line.iter_mut().zip(&sum) {
                    *o = s.map(|v| (v / n) as f32);
                }
            }
        });
    out
}

fn add_row<const N: usize>(sum: &mut [[f64; N]], row: &[[f32; N]], sign: f64) {
    for (s, v) in sum.iter_mut().zip(row) {
        for c in 0..N {
            s[c] += sign * f64::from(v[c]);
        }
    }
}

/// three box means, which come close to a gaussian and cost the same at any radius
fn soften<const N: usize>(src: &[[f32; N]], w: usize, h: usize, radius: usize) -> Vec<[f32; N]> {
    let a = box_mean(src, w, h, radius);
    let b = box_mean(&a, w, h, radius);
    box_mean(&b, w, h, radius)
}

/// a model's small mask stretched over `rect`
pub fn stretch(data: &[f32], w: u32, h: u32, rect: IRect) -> GrayBuf {
    stretch_part(data, w, h, rect, rect)
}

/// the piece of a mask stretched over `rect` that lies in `part`
pub fn stretch_part(data: &[f32], w: u32, h: u32, rect: IRect, part: IRect) -> GrayBuf {
    let part = part.intersect(&rect);
    let mut out = GrayBuf::new(part);
    if part.is_empty() || w == 0 || h == 0 || data.len() < (w * h) as usize {
        return out;
    }
    let (wu, hu) = (w as usize, h as usize);
    let (kx, ky) = (w as f32 / rect.w as f32, h as f32 / rect.h as f32);
    let split = |i: usize, k: f32, n: usize| {
        let u = ((i as f32 + 0.5) * k - 0.5).clamp(0.0, (n - 1) as f32);
        (u as usize, (u as usize + 1).min(n - 1), u.fract())
    };
    let (left, top) = ((part.x - rect.x) as usize, (part.y - rect.y) as usize);
    let across: Vec<_> = (0..part.w as usize)
        .map(|x| split(left + x, kx, wu))
        .collect();
    out.data
        .par_chunks_mut(part.w as usize)
        .enumerate()
        .for_each(|(y, row)| {
            let (y0, y1, fy) = split(top + y, ky, hu);
            for (o, &(x0, x1, fx)) in row.iter_mut().zip(&across) {
                let line = |y: usize| {
                    let (a, b) = (data[y * wu + x0], data[y * wu + x1]);
                    a + (b - a) * fx
                };
                let (top, low) = (line(y0), line(y1));
                *o = top + (low - top) * fy;
            }
        });
    out
}

/// how to turn the found mask into the one the layer gets
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Refine {
    /// -1 cuts a hard edge, 0 leaves it as found, 1 fades it out
    pub edge: f32,
    /// 0 to 1, how far from the edge to look for hair and fur
    pub hair: f32,
    /// pixels covered by one pixel of the mask as it was found, 1 when it was drawn at
    /// full size
    pub scale: f32,
}

/// fits the found mask to the picture: snaps it to the picture's edges, reaches out for
/// hair and fur, then softens or sharpens it. with every setting at rest and a full size
/// mask, the mask comes back unchanged.
pub fn refine(found: &GrayBuf, picture: &ColorBuf, how: Refine) -> GrayBuf {
    let short = short_side(found.rect);
    let hair = how.hair.clamp(0.0, 1.0);
    // a stretched mask is blurry by about its own pixel size, so always look that far
    let blurry = if how.scale > 1.0 {
        how.scale * 1.5
    } else {
        0.0
    };
    let reach = blurry + hair * (short * 0.02).max(4.0);
    let mut out = if reach >= 0.5 {
        follow(found, picture, reach)
    } else {
        found.clone()
    };
    let edge = how.edge.clamp(-1.0, 1.0);
    if edge > 0.0 {
        let radius = 0.5 + edge * edge * (short * 0.008).max(3.0);
        out = blur_gray(&out, radius);
    } else if edge < 0.0 {
        // steeper and steeper around the half way point, up to a clean cut
        let k = 1.0 / (1.0 + edge * 0.97);
        out.data
            .par_iter_mut()
            .for_each(|v| *v = ((*v - 0.5) * k + 0.5).clamp(0.0, 1.0));
    }
    out
}

/// about a gaussian of this radius. fractions of a pixel fade in, so a slider moves
/// smoothly. only the parts near an edge are worked out; flat parts would not change.
fn blur_gray(buf: &GrayBuf, radius: f32) -> GrayBuf {
    let step = (radius / 4.0).floor().max(1.0) as u32;
    let near = Near::edges(buf, radius * 3.0 + 3.0 + step as f32);
    let mut out = buf.clone();
    let mixed = |src: &Grid<1>, radius: f32| {
        let a = src.blurred(radius.floor() as usize);
        let part = radius.fract();
        if part <= 0.0 {
            return a;
        }
        let b = src.blurred(radius.floor() as usize + 1);
        let data = a
            .data
            .iter()
            .zip(&b.data)
            .map(|(a, b)| [a[0] + (b[0] - a[0]) * part])
            .collect();
        src.with(data)
    };
    if step > 1 {
        // a wide blur has no fine detail, so a smaller copy holds all of it
        let small = Grid::<1>::average(buf.rect, step, |x, y| [buf.get(x, y)]);
        // a window of 2r + 1 pixels, counted in cells
        let small = mixed(&small, ((2.0 * radius + 1.0) / step as f32 - 1.0) / 2.0);
        near.fill(&mut out, |x, y| small.at(x, y)[0]);
        return out;
    }
    let margin = (radius * 3.0).ceil() as i32 + 3;
    near.fill_blocks(&mut out, |block| {
        let around = block.expand(margin).intersect(&buf.rect);
        let part = Grid {
            rect: around,
            step: 1,
            w: around.w as usize,
            h: around.h as usize,
            data: (around.y..around.bottom())
                .flat_map(|y| (around.x..around.right()).map(move |x| [buf.get(x, y)]))
                .collect(),
        };
        let part = mixed(&part, radius);
        (block.y..block.bottom())
            .flat_map(|y| (block.x..block.right()).map(move |x| (x, y)))
            .map(|(x, y)| part.data[(y - around.y) as usize * part.w + (x - around.x) as usize][0])
            .collect()
    });
    out
}

/// the blocks of a mask that have an edge in or near them. most of a big picture is well
/// inside or well outside the subject, and nothing needs working out there.
struct Near {
    rect: IRect,
    w: usize,
    hit: Vec<bool>,
}

const BLOCK: u32 = 128;

impl Near {
    /// blocks with an edge within `reach` pixels
    fn edges(mask: &GrayBuf, reach: f32) -> Self {
        let rect = mask.rect;
        let (w, h) = (
            rect.w.div_ceil(BLOCK).max(1) as usize,
            rect.h.div_ceil(BLOCK).max(1) as usize,
        );
        let mut out = Self {
            rect,
            w,
            hit: vec![false; w * h],
        };
        // 0 all outside, 1 all inside, 2 some of both
        let kind: Vec<u8> = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let b = out.block(i);
                let (mut lo, mut hi) = (1.0f32, 0.0f32);
                for y in b.y..b.bottom() {
                    let row = (y - rect.y) as usize * rect.w as usize;
                    let from = row + (b.x - rect.x) as usize;
                    for v in &mask.data[from..from + b.w as usize] {
                        lo = lo.min(*v);
                        hi = hi.max(*v);
                    }
                }
                if hi < 0.005 {
                    0
                } else if lo > 0.995 {
                    1
                } else {
                    2
                }
            })
            .collect();
        let far = (reach / BLOCK as f32).ceil().max(1.0) as usize;
        let hit = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let own = kind[i];
                (y.saturating_sub(far)..=(y + far).min(h - 1)).any(|yy| {
                    (x.saturating_sub(far)..=(x + far).min(w - 1)).any(|xx| {
                        let k = kind[yy * w + xx];
                        k == 2 || k != own
                    })
                })
            })
            .collect();
        out.hit = hit;
        out
    }

    fn block(&self, i: usize) -> IRect {
        let (x, y) = ((i % self.w) as u32 * BLOCK, (i / self.w) as u32 * BLOCK);
        IRect::new(self.rect.x + x as i32, self.rect.y + y as i32, BLOCK, BLOCK)
            .intersect(&self.rect)
    }

    #[inline]
    fn has(&self, x: i32, y: i32) -> bool {
        let (bx, by) = (
            (x - self.rect.x) as usize / BLOCK as usize,
            (y - self.rect.y) as usize / BLOCK as usize,
        );
        self.hit[by * self.w + bx]
    }

    /// replaces the values of every near block, worked out side by side
    fn fill_blocks(&self, out: &mut GrayBuf, f: impl Fn(IRect) -> Vec<f32> + Sync) {
        let done: Vec<(IRect, Vec<f32>)> = (0..self.hit.len())
            .into_par_iter()
            .filter(|i| self.hit[*i])
            .map(|i| {
                let b = self.block(i);
                (b, f(b))
            })
            .collect();
        for (b, values) in done {
            for (n, line) in values.chunks_exact(b.w as usize).enumerate() {
                let row = (b.y - self.rect.y) as usize + n;
                let from = row * self.rect.w as usize + (b.x - self.rect.x) as usize;
                out.data[from..from + line.len()].copy_from_slice(line);
            }
        }
    }

    fn fill(&self, out: &mut GrayBuf, f: impl Fn(i32, i32) -> f32 + Sync) {
        self.fill_blocks(out, |b| {
            (b.y..b.bottom())
                .flat_map(|y| (b.x..b.right()).map(move |x| (x, y)))
                .map(|(x, y)| f(x, y))
                .collect()
        });
    }
}

/// a colour difference smaller than this (squared) counts as noise rather than an edge
const NOISE: f32 = 2e-5;

/// the guided filter (he, sun and tang) with a colour guide: in every small window the
/// mask is modelled as a straight line through the picture's colours, so it takes on the
/// picture's own edges, single hairs included. close to closed form matting for a tiny
/// part of the time.
fn follow(found: &GrayBuf, picture: &ColorBuf, reach: f32) -> GrayBuf {
    let rect = found.rect;
    let step = step_for(rect, reach / 6.0);
    let radius = (reach / step as f32).round().max(1.0) as usize;
    // colour, mask, mask times colour, colour times colour
    let near = Near::edges(found, reach * 2.0 + step as f32 * 2.0);
    let flat = |x: i32, y: i32| (!near.has(x, y)).then(|| [0.0, 0.0, 0.0, found.get(x, y)]);
    let grid = Grid::<4>::average_unless(rect, step, flat, |x, y| {
        let [r, g, b, _] = picture.get(x, y);
        [r, g, b, found.get(x, y)]
    });
    let products: Vec<[f32; 13]> = grid
        .data
        .par_iter()
        .map(|&[r, g, b, p]| {
            [
                r,
                g,
                b,
                p,
                r * p,
                g * p,
                b * p,
                r * r,
                r * g,
                r * b,
                g * g,
                g * b,
                b * b,
            ]
        })
        .collect();
    let means = box_mean(&products, grid.w, grid.h, radius);
    let line: Vec<[f32; 4]> = means.par_iter().map(fit).collect();
    let line = grid.with(box_mean(&line, grid.w, grid.h, radius));
    // away from the edge the answer is plainly in or out
    let mut out = found.clone();
    out.data.par_iter_mut().for_each(|v| *v = v.round());
    near.fill(&mut out, |x, y| {
        let [a0, a1, a2, b] = line.at(x, y);
        let [r, g, bl, _] = picture.get(x, y);
        let v = a0 * r + a1 * g + a2 * bl + b;
        // the fit leaves a faint haze over flat areas; take it off both ends
        ((v - 0.04) / 0.92).clamp(0.0, 1.0)
    });
    out
}

/// the line through one window: mask = a . colour + b
fn fit(m: &[f32; 13]) -> [f32; 4] {
    let [r, g, b, p, rp, gp, bp, rr, rg, rb, gg, gb, bb] = m.map(f64::from);
    let (cr, cg, cb) = (rp - r * p, gp - g * p, bp - b * p);
    if cr.abs() + cg.abs() + cb.abs() < 1e-9 {
        return [0.0, 0.0, 0.0, p as f32];
    }
    let e = f64::from(NOISE);
    let (s00, s01, s02) = (rr - r * r + e, rg - r * g, rb - r * b);
    let (s11, s12, s22) = (gg - g * g + e, gb - g * b, bb - b * b + e);
    // the inverse of a symmetric 3 by 3
    let (i00, i01, i02) = (
        s11 * s22 - s12 * s12,
        s02 * s12 - s01 * s22,
        s01 * s12 - s02 * s11,
    );
    let (i11, i12, i22) = (
        s00 * s22 - s02 * s02,
        s02 * s01 - s00 * s12,
        s00 * s11 - s01 * s01,
    );
    let det = s00 * i00 + s01 * i01 + s02 * i02;
    if det.abs() < 1e-18 {
        return [0.0, 0.0, 0.0, p as f32];
    }
    let a0 = (i00 * cr + i01 * cg + i02 * cb) / det;
    let a1 = (i01 * cr + i11 * cg + i12 * cb) / det;
    let a2 = (i02 * cr + i12 * cg + i22 * cb) / det;
    [
        a0 as f32,
        a1 as f32,
        a2 as f32,
        (p - a0 * r - a1 * g - a2 * b) as f32,
    ]
}

/// the subject's and the background's own colours near every point, for taking the old
/// background out of the edge
pub struct EdgeColors {
    /// subject colour, background colour, and how sure each is
    grid: Grid<8>,
}

/// true for a pixel the edge runs through, whose colour mixes subject and background
#[inline]
pub fn on_edge(alpha: f32) -> bool {
    alpha > 0.004 && alpha < 0.996
}

impl EdgeColors {
    /// how far around a point the colours are gathered, in pixels
    pub fn reach(rect: IRect) -> f32 {
        (short_side(rect) * 0.012).clamp(3.0, 60.0)
    }

    /// gathers colours over `area`, a part of the picture or all of it
    pub fn gather(
        picture: &ColorBuf,
        alpha: &(impl Fn(i32, i32) -> f32 + Sync),
        area: IRect,
        reach: f32,
    ) -> Self {
        let step = step_for(area, reach / 6.0);
        let radius = (reach / step as f32).round().max(1.0) as usize;
        let near = Grid::<8>::average(area, step, |x, y| {
            let [r, g, b, seen] = picture.get(x, y);
            let a = alpha(x, y);
            // pixels that are surely one or the other say far more than mixed ones
            let (f, k) = (a * a * a * seen, (1.0 - a).powi(3) * seen);
            [r * f, g * f, b * f, f, r * k, g * k, b * k, k]
        });
        // a wide look fills in where the close one finds nothing sure
        let (close, wide) = (near.blurred(radius), near.blurred(radius * 4));
        let mix = close
            .data
            .iter()
            .zip(&wide.data)
            .map(|(c, w)| std::array::from_fn(|i| c[i] + w[i] * 0.02))
            .collect();
        Self {
            grid: close.with(mix),
        }
    }

    /// the subject's own colour at a pixel `seen` through an edge of `alpha`
    #[inline]
    pub fn clean(&self, x: i32, y: i32, seen: [f32; 3], alpha: f32) -> [f32; 3] {
        let m = self.grid.at(x, y);
        if m[3] < 1e-6 {
            return seen;
        }
        std::array::from_fn(|c| {
            let subject = m[c] / m[3];
            let behind = if m[7] < 1e-6 {
                subject
            } else {
                m[4 + c] / m[7]
            };
            // start from the colour nearby and add back what this pixel shows of its own,
            // more of it the more the subject covers the pixel (forte's blur fusion)
            let own = seen[c] - alpha * subject - (1.0 - alpha) * behind;
            (subject + alpha * own).clamp(0.0, 1.0)
        })
    }
}

/// how dark the subject's shadow is at each point, 0 to 1, told from the background it
/// falls on. works best on plain backgrounds.
pub fn shadow(
    picture: &ColorBuf,
    alpha: &(impl Fn(i32, i32) -> f32 + Sync),
    rect: IRect,
) -> Grid<1> {
    let step = (rect.w.max(rect.h) as f32 / 512.0).ceil().max(1.0) as u32;
    let seen = Grid::<4>::average(rect, step, |x, y| {
        let [r, g, b, a] = picture.get(x, y);
        // see through pixels say nothing about the background
        let m = if a > 0.5 { alpha(x, y) } else { 1.0 };
        [r, g, b, m]
    });
    let (w, h) = (seen.w, seen.h);
    // keep clear of the subject's own edge, which would read as a dark rim
    let covered: Vec<[f32; 1]> = seen.data.iter().map(|v| [f32::from(v[3] > 0.02)]).collect();
    let covered = box_mean(&covered, w, h, 2);
    let open: Vec<bool> = covered.iter().map(|v| v[0] < 1e-4).collect();
    let nothing = seen.with(vec![[0.0]; w * h]);
    if !open.iter().any(|o| *o) {
        return nothing;
    }
    // what the background looks like lit: a wide average that learns to skip dark spots
    let radius = (w.max(h) / 9).max(2);
    let mut weight: Vec<f32> = open.iter().map(|o| f32::from(u8::from(*o))).collect();
    let mut lit: Vec<[f32; 3]> = Vec::new();
    for _ in 0..6 {
        let sums: Vec<[f32; 4]> = seen
            .data
            .iter()
            .zip(&weight)
            .map(|(v, w)| [v[0] * w, v[1] * w, v[2] * w, *w])
            .collect();
        let near = box_mean(&box_mean(&sums, w, h, radius), w, h, radius);
        let all = sums.iter().fold([0.0f64; 4], |acc, v| {
            std::array::from_fn(|i| acc[i] + f64::from(v[i]))
        });
        let all = all.map(|v| (v / (w * h) as f64) as f32 * 1e-3);
        lit = near
            .iter()
            .map(|v| std::array::from_fn(|c| (v[c] + all[c]) / (v[3] + all[3]).max(1e-9)))
            .collect();
        for (i, k) in weight.iter_mut().enumerate() {
            if open[i] {
                let dark = luma(&seen.data[i]) < luma(&lit[i]) * 0.97;
                *k = if dark { 0.01 } else { 1.0 };
            }
        }
    }
    // shadows are soft, so look past the grain of wood or cloth: compare small averages of
    // the open background, and only count what is darker than its usual ups and downs
    let sums: Vec<[f32; 4]> = seen
        .data
        .iter()
        .zip(&open)
        .map(|(v, o)| {
            if *o {
                [v[0], v[1], v[2], 1.0]
            } else {
                [0.0; 4]
            }
        })
        .collect();
    let calm = box_mean(&box_mean(&sums, w, h, 2), w, h, 2);
    let ratio: Vec<f32> = (0..w * h)
        .map(|i| {
            if open[i] {
                luma(&calm[i]) / calm[i][3].max(1e-6) / luma(&lit[i]).max(1e-3)
            } else {
                1.0
            }
        })
        .collect();
    let usual = 0.03 + 3.0 * spread_of(&ratio, &open);
    // and only near the subject, fading out within about its own size
    let covered: Vec<bool> = open.iter().map(|o| !o).collect();
    let size = (covered.iter().filter(|c| **c).count() as f32).sqrt();
    let far = crate::selection::distance_squared(&covered, w, h);
    let mut dark = vec![0.0f32; w * h];
    for i in 0..w * h {
        if !open[i] {
            continue;
        }
        // a shadow is the same colour, only darker; another colour is another thing. the
        // darker it is, the less its colour says.
        let hue: f32 = (0..3)
            .map(|c| (share(&calm[i], c) - share(&lit[i], c)).abs())
            .sum::<f32>()
            * (ratio[i] * 1.5).clamp(0.0, 1.0);
        let same = 1.0 - ((hue - 0.05) / 0.1).clamp(0.0, 1.0);
        let near = 1.0 - ((far[i].sqrt() / size.max(1.0) - 0.5) / 0.5).clamp(0.0, 1.0);
        let deep = 1.0 - ratio[i];
        // full depth once it is clearly a shadow, so its middle is not lightened
        let sure = ((deep - usual) / usual).clamp(0.0, 1.0);
        dark[i] = deep.clamp(0.0, 0.95) * sure * same * near;
    }
    // only what touches the subject is its shadow
    let touching = reached(&dark, &open, w, h);
    // carry the shadow in under the subject's edge, so a soft edge does not show a gap
    let sums: Vec<[f32; 2]> = (0..w * h)
        .map(|i| {
            if open[i] {
                [if touching[i] { dark[i] } else { 0.0 }, 1.0]
            } else {
                [0.0, 0.0]
            }
        })
        .collect();
    let spread = soften(&sums, w, h, 3);
    let data: Vec<[f32; 1]> = (0..w * h)
        .map(|i| {
            if open[i] {
                [sums[i][0]]
            } else if spread[i][1] > 1e-4 {
                [spread[i][0] / spread[i][1]]
            } else {
                [0.0]
            }
        })
        .collect();
    seen.with(box_mean(&data, w, h, 1))
}

fn luma<const N: usize>(v: &[f32; N]) -> f32 {
    0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]
}

fn share<const N: usize>(v: &[f32; N], c: usize) -> f32 {
    v[c] / (v[0] + v[1] + v[2]).max(1e-3)
}

/// how much the open cells usually differ from their middle value
fn spread_of(values: &[f32], open: &[bool]) -> f32 {
    let middle = |mut v: Vec<f32>| {
        let at = v.len() / 2;
        if v.is_empty() {
            0.0
        } else {
            *v.select_nth_unstable_by(at, f32::total_cmp).1
        }
    };
    let seen: Vec<f32> = values
        .iter()
        .zip(open)
        .filter(|(_, o)| **o)
        .map(|(v, _)| *v)
        .collect();
    let centre = middle(seen.clone());
    middle(seen.iter().map(|v| (v - centre).abs()).collect())
}

/// the dark cells joined to the subject (the cells that are not open) through dark cells
fn reached(dark: &[f32], open: &[bool], w: usize, h: usize) -> Vec<bool> {
    let mut hit: Vec<bool> = open.iter().map(|o| !o).collect();
    let mut queue: Vec<usize> = (0..w * h).filter(|&i| hit[i]).collect();
    while let Some(i) = queue.pop() {
        let (x, y) = (i % w, i / w);
        for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
            for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                let n = ny * w + nx;
                if !hit[n] && dark[n] > 0.02 {
                    hit[n] = true;
                    queue.push(n);
                }
            }
        }
    }
    hit
}

/// the background on its own, blurred: the subject is filled in from what is around it
/// first, so no trace of it glows out from behind the cut out subject. `amount` is 0 to 1.
pub fn blurred_background(
    picture: &ColorBuf,
    alpha: &(impl Fn(i32, i32) -> f32 + Sync),
    rect: IRect,
    amount: f32,
) -> Grid<3> {
    let blur = short_side(rect) * (0.002 + 0.04 * amount.clamp(0.0, 1.0));
    let step = step_for(rect, blur / 4.0);
    let cells = Grid::<4>::average(rect, step, |x, y| {
        let [r, g, b, a] = picture.get(x, y);
        let k = (1.0 - alpha(x, y)) * a;
        [r * k, g * k, b * k, k]
    });
    let (w, h) = (cells.w, cells.h);
    // stay off the subject's edge, where the background is tinted by it
    let near = (w.min(h) / 120).max(1);
    let covered: Vec<[f32; 1]> = cells.data.iter().map(|v| [1.0 - v[3]]).collect();
    let covered = box_mean(&covered, w, h, near);
    let mut fill: Vec<[f32; 4]> = cells
        .data
        .iter()
        .zip(&covered)
        .map(|(v, c)| {
            let k = (1.0 - c[0] * 4.0).clamp(0.0, 1.0);
            v.map(|x| x * k)
        })
        .collect();
    // look further and further out until every cell has a colour
    let mut radius = 2;
    while radius < w.max(h) * 2 && fill.iter().any(|v| v[3] < 0.5) {
        let around = box_mean(&fill, w, h, radius);
        for (v, a) in fill.iter_mut().zip(&around) {
            let need = 1.0 - v[3];
            if need > 0.0 && a[3] > 1e-3 {
                let k = need * (a[3] * 8.0).min(1.0) / a[3];
                for c in 0..4 {
                    v[c] += a[c] * k;
                }
            }
        }
        radius *= 2;
    }
    let radius = (blur / step as f32).round().max(1.0) as usize;
    let soft = soften(&fill, w, h, radius);
    let data = soft
        .iter()
        .map(|v| std::array::from_fn(|c| (v[c] / v[3].max(1e-4)).clamp(0.0, 1.0)))
        .collect();
    cells.with(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: u32 = 200;
    const H: u32 = 160;

    fn area() -> IRect {
        IRect::of_size(W, H)
    }

    fn gray(f: impl Fn(i32, i32) -> f32) -> GrayBuf {
        let mut out = GrayBuf::new(area());
        for y in 0..H as i32 {
            for x in 0..W as i32 {
                out.data[(y as u32 * W + x as u32) as usize] = f(x, y);
            }
        }
        out
    }

    fn picture(f: impl Fn(i32, i32) -> [f32; 3]) -> ColorBuf {
        let px: Vec<[f32; 4]> = (0..(W * H) as i32)
            .map(|i| {
                let [r, g, b] = f(i % W as i32, i / W as i32);
                [r, g, b, 1.0]
            })
            .collect();
        ColorBuf::from_premultiplied(area(), &px)
    }

    fn mix(f: [f32; 3], b: [f32; 3], a: f32) -> [f32; 3] {
        std::array::from_fn(|c| f[c] * a + b[c] * (1.0 - a))
    }

    fn error(a: &GrayBuf, b: &GrayBuf) -> f32 {
        a.data
            .iter()
            .zip(&b.data)
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>()
            / a.data.len() as f32
    }

    /// a disc with one pixel hairs standing out from it, some of them thinner than a pixel
    fn hairy(x: i32, y: i32) -> f32 {
        let (dx, dy) = (x as f32 - 100.0, y as f32 - 80.0);
        let d = dx.hypot(dy);
        let body = (40.5 - d).clamp(0.0, 1.0);
        let turn = dy.atan2(dx) * 24.0 / std::f32::consts::TAU;
        let off = (turn - turn.round()).abs() / 24.0 * std::f32::consts::TAU * d;
        let hair = if d < 52.0 {
            (1.1 - off).clamp(0.0, 0.9)
        } else {
            0.0
        };
        body.max(hair)
    }

    const DARK: [f32; 3] = [0.25, 0.12, 0.08];
    const GREEN: [f32; 3] = [0.35, 0.8, 0.4];

    /// what a model gives: the truth, shrunk to `1 / by` and stretched back
    fn coarse(truth: &GrayBuf, by: u32) -> GrayBuf {
        let small = Grid::<1>::average(area(), by, |x, y| [truth.get(x, y)]);
        let data: Vec<f32> = small.data.iter().map(|v| v[0]).collect();
        stretch(&data, small.w as u32, small.h as u32, area())
    }

    #[test]
    fn a_box_mean_matches_the_slow_way_and_keeps_the_edges() {
        let (w, h) = (23usize, 41usize);
        let src: Vec<[f32; 1]> = (0..w * h).map(|i| [((i * 37) % 101) as f32]).collect();
        for r in [1usize, 4, 30] {
            let fast = box_mean(&src, w, h, r);
            for (x, y) in [(0, 0), (22, 40), (11, 20), (3, 17), (22, 16)] {
                let (mut sum, mut n) = (0.0, 0.0);
                for yy in y.max(r) - r..=(y + r).min(h - 1) {
                    for xx in x.max(r) - r..=(x + r).min(w - 1) {
                        sum += src[yy * w + xx][0];
                        n += 1.0;
                    }
                }
                let got = fast[y * w + x][0];
                assert!((got - sum / n).abs() < 1e-3, "r {r} at {x},{y}: {got}");
            }
        }
        let flat = box_mean(&vec![[1.0f32]; w * h], w, h, 5);
        assert!(flat.iter().all(|v| (v[0] - 1.0).abs() < 1e-6));
    }

    #[test]
    fn a_full_size_mask_at_rest_is_left_alone() {
        let truth = gray(hairy);
        let pic = picture(|x, y| mix(DARK, GREEN, truth.get(x, y)));
        let rest = Refine {
            edge: 0.0,
            hair: 0.0,
            scale: 1.0,
        };
        assert_eq!(refine(&truth, &pic, rest), truth);
    }

    #[test]
    fn refining_finds_the_hair_a_small_mask_lost() {
        let truth = gray(hairy);
        let pic = picture(|x, y| mix(DARK, GREEN, truth.get(x, y)));
        let found = coarse(&truth, 5);
        let at = |hair| {
            refine(
                &found,
                &pic,
                Refine {
                    edge: 0.0,
                    hair,
                    scale: 5.0,
                },
            )
        };
        let (before, snapped, haired) = (
            error(&found, &truth),
            error(&at(0.0), &truth),
            error(&at(0.6), &truth),
        );
        assert!(snapped < before * 0.5, "snapped {snapped}, was {before}");
        assert!(haired < before * 0.35, "haired {haired}, was {before}");
        // sure areas stay sure
        let done = at(0.6);
        assert!(done.get(100, 80) > 0.99 && done.get(5, 5) < 0.01);
    }

    #[test]
    fn skipping_the_flat_parts_does_not_change_the_edge() {
        // big enough for blocks with no edge anywhere near them
        let rect = IRect::of_size(1500, 700);
        let cover = |x: i32, y: i32| {
            (0.5 + (90.0 - (x as f32 - 200.0).hypot(y as f32 - 300.0)) / 12.0).clamp(0.0, 1.0)
        };
        let mut mask = GrayBuf::new(rect);
        for (i, v) in mask.data.iter_mut().enumerate() {
            *v = cover(i as i32 % 1500, i as i32 / 1500);
        }
        let near = Near::edges(&mask, 40.0);
        assert!(near.has(200, 210) && !near.has(1400, 300));
        let skipped = near.hit.iter().filter(|h| !**h).count();
        assert!(skipped * 2 > near.hit.len(), "{skipped} skipped");
        // the narrow blur works in blocks and the wide one on a smaller copy; both must
        // come out like a blur of the whole mask
        for radius in [3.0f32, 20.0] {
            let fast = blur_gray(&mask, radius);
            let src: Vec<[f32; 1]> = mask.data.iter().map(|v| [*v]).collect();
            let whole = soften(&src, 1500, 700, radius as usize);
            let worst = fast
                .data
                .iter()
                .zip(&whole)
                .map(|(a, b)| (a - b[0]).abs())
                .fold(0.0, f32::max);
            assert!(worst < 0.02, "radius {radius}: off by {worst}");
        }
    }

    #[test]
    fn the_edge_goes_from_a_clean_cut_to_a_fade() {
        let ramp = gray(|x, _| ((x - 90) as f32 / 20.0).clamp(0.0, 1.0));
        let pic = picture(|_, _| [0.5; 3]);
        let at = |edge| {
            refine(
                &ramp,
                &pic,
                Refine {
                    edge,
                    hair: 0.0,
                    scale: 1.0,
                },
            )
        };
        // how many pixels of a row are neither in nor out
        let soft = |m: &GrayBuf| {
            (0..W as i32)
                .filter(|x| (0.02..0.98).contains(&m.get(*x, 50)))
                .count()
        };
        let widths = [-1.0, -0.5, 0.0, 0.5, 1.0].map(|e| soft(&at(e)));
        assert!(widths.windows(2).all(|w| w[0] < w[1]), "{widths:?}");
        assert!(widths[0] <= 1, "{widths:?}");
        // the middle of the edge stays where it was
        for e in [-1.0, -0.5, 0.5, 1.0] {
            assert!((at(e).get(100, 50) - 0.5).abs() < 0.05, "edge {e}");
        }
        // a subject that runs off the picture does not fade at the picture's edge
        assert!(at(1.0).get(W as i32 - 1, 50) > 0.999);
    }

    #[test]
    fn clean_colours_take_the_background_out_of_the_edge() {
        let truth = gray(hairy);
        let pic = picture(|x, y| mix(DARK, GREEN, truth.get(x, y)));
        let alpha = |x: i32, y: i32| truth.get(x, y);
        let colors = EdgeColors::gather(&pic, &alpha, area(), EdgeColors::reach(area()));
        let (mut before, mut after, mut n) = (0.0, 0.0, 0);
        for y in 0..H as i32 {
            for x in 0..W as i32 {
                let a = truth.get(x, y);
                if !on_edge(a) {
                    continue;
                }
                let [r, g, b, _] = pic.get(x, y);
                let clean = colors.clean(x, y, [r, g, b], a);
                for c in 0..3 {
                    before += ([r, g, b][c] - DARK[c]).abs() * a;
                    after += (clean[c] - DARK[c]).abs() * a;
                }
                n += 1;
            }
        }
        assert!(n > 200, "{n} edge pixels");
        assert!(after < before * 0.2, "{after} of {before} left");
        // a pixel that is all subject keeps its colour
        let own = colors.clean(100, 80, [0.9, 0.1, 0.7], 1.0);
        assert!((own[0] - 0.9).abs() < 1e-5 && (own[2] - 0.7).abs() < 1e-5);
    }

    #[test]
    fn a_shadow_is_told_from_the_background_and_from_other_things() {
        let subject = |x: i32, y: i32| f32::from((60..100).contains(&x) && (30..110).contains(&y));
        let pic = picture(|x, y| {
            if subject(x, y) > 0.0 {
                return [0.8, 0.2, 0.2];
            }
            // a backdrop that gets a little darker to the right
            let lit = 0.85 - x as f32 * 0.0005;
            if (90..140).contains(&x) && (100..125).contains(&y) {
                return [lit * 0.5, lit * 0.5, lit * 0.5];
            }
            // a blue box standing elsewhere, and a dark one that does not touch
            if (10..30).contains(&x) && (120..140).contains(&y) {
                return [0.1, 0.1, 0.6];
            }
            if (170..190).contains(&x) && (10..25).contains(&y) {
                return [0.3, 0.3, 0.3];
            }
            [lit, lit, lit]
        });
        let s = shadow(&pic, &subject, area());
        assert!(
            (s.at(125, 113)[0] - 0.5).abs() < 0.08,
            "{:?}",
            s.at(125, 113)
        );
        assert!(s.at(30, 60)[0] < 0.02, "lit backdrop {:?}", s.at(30, 60));
        assert!(s.at(160, 60)[0] < 0.02, "darker side {:?}", s.at(160, 60));
        assert!(s.at(20, 130)[0] < 0.02, "blue box {:?}", s.at(20, 130));
        assert!(s.at(180, 17)[0] < 0.02, "dark box {:?}", s.at(180, 17));
        // it reaches in under the subject's edge
        assert!(s.at(97, 105)[0] > 0.2, "{:?}", s.at(97, 105));
    }

    #[test]
    fn grain_in_the_background_is_not_a_shadow() {
        let subject = |x: i32, y: i32| f32::from((60..120).contains(&x) && (30..100).contains(&y));
        let pic = picture(|x, y| {
            if subject(x, y) > 0.0 {
                return [0.8, 0.8, 0.9];
            }
            // streaky wood, with a deep shadow under the subject
            let grain = 1.0 + 0.08 * ((y as f32 * 0.9).sin() + (x as f32 * 0.05).sin());
            let lit = if (55..125).contains(&x) && (95..115).contains(&y) {
                0.3
            } else {
                1.0
            };
            [0.6, 0.35, 0.2].map(|c| c * grain * lit)
        });
        let s = shadow(&pic, &subject, area());
        assert!(s.at(90, 107)[0] > 0.5, "{:?}", s.at(90, 107));
        let away: f32 = s
            .data
            .iter()
            .enumerate()
            .filter(|(i, _)| i / s.w < 25 || i % s.w > 150)
            .map(|(_, v)| v[0])
            .fold(0.0, f32::max);
        assert!(away < 0.12, "grain left: {away}");
    }

    #[test]
    fn the_blurred_background_has_no_trace_of_the_subject() {
        let subject = |x: i32, y: i32| f32::from((60..140).contains(&x) && (30..130).contains(&y));
        let pic = picture(|x, y| {
            if subject(x, y) > 0.0 {
                [1.0, 0.0, 0.0]
            } else {
                [0.1, 0.5, 0.6]
            }
        });
        let b = blurred_background(&pic, &subject, area(), 0.5);
        for (x, y) in [(100, 80), (62, 40), (5, 5), (150, 80)] {
            let [r, g, bl] = b.at(x, y);
            let near = (r - 0.1).abs() + (g - 0.5).abs() + (bl - 0.6).abs();
            assert!(near < 0.03, "at {x},{y}: {r} {g} {bl}");
        }
    }

    #[test]
    fn a_subject_that_fills_the_picture_is_not_a_problem() {
        let pic = picture(|_, _| [0.4, 0.5, 0.6]);
        let all = |_: i32, _: i32| 1.0;
        assert!(shadow(&pic, &all, area()).data.iter().all(|v| v[0] == 0.0));
        let b = blurred_background(&pic, &all, area(), 1.0);
        assert!(b.data.iter().all(|v| v.iter().all(|c| c.is_finite())));
        let colors = EdgeColors::gather(&pic, &all, area(), 3.0);
        assert!(
            colors
                .clean(5, 5, [0.4; 3], 0.5)
                .iter()
                .all(|c| c.is_finite())
        );
    }
}
