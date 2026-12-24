//! finding the sky. sam 2 picks whatever it is pointed at, but does not know what a sky
//! is, so this works out where to point: smooth blue, pale or sunset coloured parts that
//! grow down from the top of the picture. it then checks the model's answer against them,
//! and adds the bits of sky seen through branches and behind poles.
//!
//! all of it works on a small copy of the picture. fitting the edge to the full size
//! picture is [`crate::matte`]'s job.

use std::collections::VecDeque;

use vellum_ai::{Click, ObjectMask};

/// the longest side of the small copy
pub const GRID: u32 = 256;

/// neighbouring cells further apart in colour than this are a border, not a gradient
const STEP: f32 = 0.045;
/// a cell whose brightness differs more than this from a neighbour is busy, not sky
const BUSY: f32 = 0.08;
/// a sky smaller than this share of the picture is not worth selecting
const SMALLEST: f32 = 0.015;

/// the size of the small copy of a `w` by `h` picture
pub fn grid_size(w: u32, h: u32) -> (u32, u32) {
    let k = GRID as f32 / w.max(h).max(1) as f32;
    let side = |v: u32| ((v as f32 * k).round() as u32).clamp(1, GRID);
    (side(w), side(h))
}

/// the small copy: rgb, 0 to 1, row by row
pub struct Grid {
    w: usize,
    h: usize,
    rgb: Vec<[f32; 3]>,
    busy: Vec<f32>,
    /// there is clear blue along the top, so this is no overcast or sunset sky
    clear: bool,
}

fn light(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d: f32 = (0..3).map(|k| (a[k] - b[k]).powi(2)).sum();
    (d / 3.0).sqrt()
}

impl Grid {
    /// `data` is what a model would be given: `w * h * 3` values
    pub fn new(data: &[f32], w: u32, h: u32) -> Self {
        let (w, h) = (w as usize, h as usize);
        let rgb: Vec<[f32; 3]> = data
            .as_chunks::<3>()
            .0
            .iter()
            .copied()
            .take(w * h)
            .collect();
        let mut grid = Self {
            w,
            h,
            busy: Vec::new(),
            clear: false,
            rgb,
        };
        grid.busy = (0..w * h)
            .map(|i| {
                let here = light(grid.rgb[i]);
                grid.around(i)
                    .map(|j| (light(grid.rgb[j]) - here).abs())
                    .fold(0.0, f32::max)
            })
            .collect();
        let top = w * (h / 4).max(1);
        let blue = (0..top.min(grid.rgb.len()))
            .filter(|&i| grid.blue(i) && grid.busy[i] < BUSY)
            .count();
        grid.clear = blue * 20 > top;
        grid
    }

    fn around(&self, i: usize) -> impl Iterator<Item = usize> + use<> {
        let (w, h) = (self.w, self.h);
        let (x, y) = (i % w, i / w);
        [
            (x > 0).then(|| i - 1),
            (x + 1 < w).then(|| i + 1),
            (y > 0).then(|| i - w),
            (y + 1 < h).then(|| i + w),
        ]
        .into_iter()
        .flatten()
    }

    fn blue(&self, i: usize) -> bool {
        let [r, g, b] = self.rgb[i];
        let lum = light(self.rgb[i]);
        // dark blues only count when they are strongly blue, like high up on a clear day
        b > r + 0.03 && b >= g * 0.93 && lum > 0.2 && (lum > 0.35 || b - r > 0.2)
    }

    /// whether a cell could be sky by its colour alone
    fn skyish(&self, i: usize) -> bool {
        let [r, g, b] = self.rgb[i];
        let lum = light(self.rgb[i]);
        let chroma = r.max(g).max(b) - r.min(g).min(b);
        // cloud and overcast. beside a blue sky, clouds are white or cool, so a warm white
        // is a wall
        let pale = chroma < 0.16 && lum > 0.55 && (!self.clear || r - b < 0.012);
        // sunsets, only high up, where a warm wall is less likely
        let warm = !self.clear && r > b && r >= g && lum > 0.4 && i / self.w < self.h * 2 / 5;
        self.blue(i) || pale || warm
    }

    /// the sky as far as colour and smoothness can tell, or none when there is hardly any
    pub fn coarse(&self) -> Option<Vec<bool>> {
        let mut sky = vec![false; self.w * self.h];
        let mut queue: VecDeque<usize> = (0..self.w * (self.h / 8).max(1))
            .filter(|&i| self.skyish(i) && self.busy[i] < BUSY)
            .collect();
        for &i in &queue {
            sky[i] = true;
        }
        while let Some(i) = queue.pop_front() {
            for j in self.around(i) {
                if !sky[j]
                    && self.busy[j] < BUSY
                    && apart(self.rgb[i], self.rgb[j]) < STEP
                    && self.skyish(j)
                {
                    sky[j] = true;
                    queue.push_back(j);
                }
            }
        }
        self.believable(&sky).then_some(sky)
    }

    /// whether what grew is likely a sky. a crowd or foliage out of focus grows into
    /// something full of holes, and a pale wall indoors reaches little of the top edge,
    /// which an overcast sky would cross.
    fn believable(&self, sky: &[bool]) -> bool {
        let found = sky.iter().filter(|s| **s).count();
        let solid = (0..sky.len())
            .filter(|&i| sky[i] && self.around(i).all(|j| sky[j]))
            .count();
        let along_top = sky.iter().take(self.w).filter(|s| **s).count();
        found as f32 >= sky.len() as f32 * SMALLEST
            && solid * 10 >= found * 6
            && (self.clear || along_top * 3 >= self.w)
    }

    /// how far each cell in `of` is from the nearest cell outside it, in steps
    fn depth(&self, of: &[bool]) -> Vec<u32> {
        let mut depth = vec![u32::MAX; of.len()];
        let mut queue = VecDeque::new();
        for (i, inside) in of.iter().enumerate() {
            if !inside {
                depth[i] = 0;
                queue.push_back(i);
            }
        }
        while let Some(i) = queue.pop_front() {
            for j in self.around(i) {
                if depth[j] == u32::MAX {
                    depth[j] = depth[i] + 1;
                    queue.push_back(j);
                }
            }
        }
        depth
    }

    /// where to point the model: deep inside the sky in each third of the picture, and
    /// clear of it in the lower parts that are not sky
    pub fn clicks(&self, sky: &[bool]) -> Vec<Click> {
        let not: Vec<bool> = sky.iter().map(|s| !s).collect();
        let (inside, outside) = (self.depth(sky), self.depth(&not));
        let at = |i: usize| {
            [
                ((i % self.w) as f32 + 0.5) / self.w as f32,
                ((i / self.w) as f32 + 0.5) / self.h as f32,
            ]
        };
        let deepest = |depth: &[u32], third: usize, from_row: usize| {
            (from_row * self.w..self.w * self.h)
                .filter(|i| (i % self.w) * 3 / self.w == third)
                .max_by_key(|&i| (depth[i], usize::MAX - i))
                .filter(|&i| depth[i] >= 2)
        };
        let mut clicks: Vec<Click> = (0..3)
            .filter_map(|third| deepest(&inside, third, 0))
            .map(|i| Click::keep(at(i)))
            .collect();
        clicks.extend(
            (0..3)
                .filter_map(|third| deepest(&outside, third, self.h / 2))
                .map(|i| Click {
                    at: at(i),
                    keep: false,
                }),
        );
        clicks
    }

    /// the model's answer checked against what the colours say, 0 or 1 for each cell
    pub fn settle(&self, sky: &[bool], model: Option<&ObjectMask>) -> Vec<f32> {
        let mut out: Vec<bool> = match model.and_then(|m| self.accept(sky, m)) {
            Some(answer) => answer,
            None => sky.to_vec(),
        };
        self.fill_gaps(&mut out);
        out.into_iter().map(|v| f32::from(u8::from(v))).collect()
    }

    /// the model's mask, if it looks like a sky: mostly sky coloured and covering much of
    /// what the colours found. it knows better than colour where a white wall starts.
    fn accept(&self, sky: &[bool], model: &ObjectMask) -> Option<Vec<bool>> {
        if model.width == 0 || model.height == 0 {
            return None;
        }
        let (mw, mh) = (model.width as usize, model.height as usize);
        let picked: Vec<bool> = (0..self.w * self.h)
            .map(|i| {
                let x = (i % self.w) * mw / self.w;
                let y = (i / self.w) * mh / self.h;
                model.logits.get(y * mw + x).is_some_and(|v| *v > 0.0)
            })
            .collect();
        let count = |f: &dyn Fn(usize) -> bool| (0..picked.len()).filter(|&i| f(i)).count();
        let size = count(&|i| picked[i]);
        let skyish = count(&|i| picked[i] && self.skyish(i));
        let both = count(&|i| picked[i] && sky[i]);
        let found = count(&|i| sky[i]);
        if size == 0 || skyish * 10 < size * 6 || both * 10 < found * 4 {
            return None;
        }
        Some(
            (0..picked.len())
                .map(|i| picked[i] && (sky[i] || self.skyish(i)))
                .collect(),
        )
    }

    /// adds cells the growing could not reach, behind branches and poles: the same colour
    /// as the sky level with them
    fn fill_gaps(&self, sky: &mut [bool]) {
        let mut rows: Vec<Option<[f32; 3]>> = sky
            .chunks(self.w)
            .enumerate()
            .map(|(y, row)| {
                let mut sum = [0.0; 3];
                let mut n = 0.0;
                for (x, _) in row.iter().enumerate().filter(|(_, s)| **s) {
                    for (s, v) in sum.iter_mut().zip(self.rgb[y * self.w + x]) {
                        *s += v;
                    }
                    n += 1.0;
                }
                (n > 0.0).then(|| sum.map(|s| s / n))
            })
            .collect();
        let Some(lowest) = rows.iter().rposition(Option::is_some) else {
            return;
        };
        // rows with no sky of their own borrow from the nearest above, then below
        let mut last = None;
        for row in &mut rows {
            last = row.or(last);
            *row = last;
        }
        let mut last = None;
        for row in rows.iter_mut().rev() {
            last = row.or(last);
            *row = last;
        }
        for (i, s) in sky.iter_mut().enumerate() {
            let y = i / self.w;
            if y <= lowest
                && !*s
                && self.skyish(i)
                && rows[y].is_some_and(|c| apart(c, self.rgb[i]) < STEP)
            {
                *s = true;
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const W: u32 = 128;
    pub(crate) const H: u32 = 96;

    /// a blue sky that pales towards the horizon, a brown trunk up the middle and busy
    /// green ground, with one small hole of sky inside the trunk
    pub(crate) fn landscape(x: u32, y: u32) -> [f32; 3] {
        let trunk = (60..70).contains(&x) && y >= 10;
        let hole = (63..67).contains(&x) && (20..24).contains(&y);
        if y >= 60 {
            let speckle = if (x / 2 + y / 2).is_multiple_of(2) {
                0.2
            } else {
                -0.1
            };
            [0.2 + speckle * 0.5, 0.45 + speckle, 0.15]
        } else if trunk && !hole {
            [0.35, 0.22, 0.12]
        } else {
            let t = y as f32 / 60.0;
            [0.3 + 0.35 * t, 0.55 + 0.25 * t, 0.9 + 0.05 * t]
        }
    }

    fn grid(f: impl Fn(u32, u32) -> [f32; 3]) -> Grid {
        let data: Vec<f32> = (0..H)
            .flat_map(|y| (0..W).map(move |x| (x, y)))
            .flat_map(|(x, y)| f(x, y))
            .collect();
        Grid::new(&data, W, H)
    }

    fn at(v: &[f32], x: u32, y: u32) -> f32 {
        v[(y * W + x) as usize]
    }

    #[test]
    fn the_small_copy_keeps_the_shape() {
        assert_eq!(grid_size(4000, 3000), (256, 192));
        assert_eq!(grid_size(300, 3000), (26, 256));
        assert_eq!(grid_size(1, 100_000), (1, 256));
    }

    #[test]
    fn the_sky_grows_down_from_the_top_and_shows_through_holes() {
        let g = grid(landscape);
        let sky = g.coarse().unwrap();
        let out = g.settle(&sky, None);
        assert_eq!(at(&out, 10, 2), 1.0);
        assert_eq!(at(&out, 120, 55), 1.0, "down to the horizon");
        assert_eq!(at(&out, 65, 40), 0.0, "not the trunk");
        assert_eq!(at(&out, 10, 80), 0.0, "not the ground");
        assert_eq!(at(&out, 65, 22), 1.0, "the hole in the trunk");
    }

    #[test]
    fn pictures_without_a_sky_find_none() {
        let forest = grid(|x, y| {
            let v = if (x / 3 + y / 3).is_multiple_of(2) {
                0.5
            } else {
                0.1
            };
            [v * 0.5, v, v * 0.3]
        });
        assert!(forest.coarse().is_none());
        let night_wall = grid(|_, _| [0.25, 0.12, 0.08]);
        assert!(night_wall.coarse().is_none());
    }

    #[test]
    fn clicks_point_into_the_sky_and_away_from_the_rest() {
        let g = grid(landscape);
        let sky = g.coarse().unwrap();
        let clicks = g.clicks(&sky);
        let kept: Vec<_> = clicks.iter().filter(|c| c.keep).collect();
        let cleared: Vec<_> = clicks.iter().filter(|c| !c.keep).collect();
        assert!(kept.len() >= 2 && !cleared.is_empty(), "{clicks:?}");
        assert!(kept.iter().all(|c| c.at[1] < 0.625));
        assert!(cleared.iter().all(|c| c.at[1] >= 0.5));
    }

    fn model(f: impl Fn(u32, u32) -> bool) -> ObjectMask {
        ObjectMask {
            width: W,
            height: H,
            logits: (0..H)
                .flat_map(|y| (0..W).map(move |x| (x, y)))
                .map(|(x, y)| if f(x, y) { 5.0 } else { -5.0 })
                .collect(),
            score: 0.9,
        }
    }

    #[test]
    fn a_model_that_knows_better_trims_a_white_wall() {
        // an overcast sky running straight into a white building of the same colour
        let g = grid(|x, y| {
            if y >= 70 {
                [0.2, 0.3, 0.1]
            } else if x >= 90 && y >= 20 {
                [0.78, 0.78, 0.78]
            } else {
                [0.8, 0.8, 0.8]
            }
        });
        let sky = g.coarse().unwrap();
        assert!(
            sky[50 * W as usize + 100],
            "colour alone takes the wall too"
        );
        let told = model(|x, y| y < 70 && !(x >= 90 && y >= 20));
        let out = g.settle(&sky, Some(&told));
        assert_eq!(at(&out, 10, 10), 1.0);
        // the gaps step may not put the wall back where there is no sky level with it
        assert_eq!(at(&out, 10, 65), 1.0);
    }

    #[test]
    fn a_model_answer_that_is_not_a_sky_is_ignored() {
        let g = grid(landscape);
        let sky = g.coarse().unwrap();
        let ground = model(|_, y| y >= 60);
        let out = g.settle(&sky, Some(&ground));
        assert_eq!(at(&out, 10, 80), 0.0);
        assert_eq!(at(&out, 10, 2), 1.0);
    }
}
