//! the object remover: turning brush marks or a selection into a hole, choosing the
//! windows the model looks at, and putting what it draws back into the picture.
//!
//! lama always sees 512 by 512 pixels. a small object is filled at the photo's own size; a
//! big one is seen shrunk, with as much around it as the object is wide; and a long thin
//! one, like a wire across the sky, is worked along at full size rather than shrunk away.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vellum_ai::HoleFiller;
use vellum_ai::repair::WINDOW;
use vellum_core::jobs::JobError;
use vellum_gpu::IRect;

use crate::cutout::{between, draw_part};
use crate::selection::{ColorBuf, GrayBuf, MAX_DENSE, distance_squared};

/// one stroke of the object remover's brush, in document pixels
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct RemoveMark {
    pub points: Vec<[f32; 2]>,
    /// the brush's diameter
    pub size: f32,
}

/// a pixel counts as marked from this much coverage on
const MARKED: f32 = 0.05;
/// holes are measured and grouped in squares of this many pixels
const CELL: i32 = 32;
/// marks closer together than this many cells are filled as one
const NEAR: i32 = 2;
/// a window that is more hole than this leaves the model too little to go by
const MOST_HOLE: f32 = 0.35;
/// more windows than this for one object take too long
const MOST_WINDOWS: usize = 40;

const TOO_BIG: &str = "That area is too big to fill at once. Mark a smaller part.";

/// how far a point is from the line between two others, squared
fn off_line([px, py]: [f32; 2], [ax, ay]: [f32; 2], [bx, by]: [f32; 2]) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let long = dx * dx + dy * dy;
    let t = if long > 0.0 {
        (((px - ax) * dx + (py - ay) * dy) / long).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (ex, ey) = (px - ax - dx * t, py - ay - dy * t);
    ex * ex + ey * ey
}

/// what the brush marks cover, or none if they miss the canvas
pub fn marked(marks: &[RemoveMark], canvas: IRect) -> Result<Option<GrayBuf>, String> {
    let usable = |m: &&RemoveMark| {
        m.size.is_finite() && m.size > 0.0 && m.points.iter().flatten().all(|v| v.is_finite())
    };
    // each piece of each stroke, with the pixels it can reach
    let mut pieces = Vec::new();
    for m in marks.iter().filter(usable) {
        let r = m.size / 2.0;
        let mut add = |a: [f32; 2], b: [f32; 2]| {
            let (x0, y0) = (
                (a[0].min(b[0]) - r).floor() as i32,
                (a[1].min(b[1]) - r).floor() as i32,
            );
            let (x1, y1) = (
                (a[0].max(b[0]) + r).ceil() as i32,
                (a[1].max(b[1]) + r).ceil() as i32,
            );
            let reach = IRect::new(
                x0,
                y0,
                x1.saturating_sub(x0).max(0) as u32,
                y1.saturating_sub(y0).max(0) as u32,
            )
            .intersect(&canvas);
            if !reach.is_empty() {
                pieces.push((a, b, r * r, reach));
            }
        };
        if let [only] = m.points[..] {
            add(only, only);
        }
        for pair in m.points.windows(2) {
            add(pair[0], pair[1]);
        }
    }
    let rect = pieces
        .iter()
        .fold(IRect::EMPTY, |all, (_, _, _, r)| all.union(r));
    if rect.is_empty() {
        return Ok(None);
    }
    if rect.area() > MAX_DENSE {
        return Err(TOO_BIG.into());
    }
    let mut out = GrayBuf::new(rect);
    let w = rect.w as usize;
    out.data.par_chunks_mut(w).enumerate().for_each(|(i, row)| {
        let y = rect.y + i as i32;
        for (a, b, rr, reach) in &pieces {
            if y < reach.y || y >= reach.bottom() {
                continue;
            }
            for x in reach.x..reach.right() {
                let at = [x as f32 + 0.5, y as f32 + 0.5];
                if off_line(at, *a, *b) <= *rr {
                    row[(x - rect.x) as usize] = 1.0;
                }
            }
        }
    });
    Ok(Some(out))
}

/// the pixels to replace
#[derive(Debug, Clone)]
pub struct Hole {
    pub rect: IRect,
    /// true where the model draws
    pub open: Vec<bool>,
    /// how much of what it draws shows: 1 over everything that was marked, fading out in
    /// the few pixels around it
    pub alpha: Vec<f32>,
}

impl Hole {
    /// the marked pixels and a little more, because a brush or a selection seldom reaches
    /// the very edge of a thing, and what is left of the edge would be drawn on
    pub fn new(cover: &GrayBuf, canvas: IRect) -> Result<Self, String> {
        const NOTHING: &str = "Paint over what should go first, or select it.";
        let bounds = marked_bounds(cover).intersect(&canvas);
        if bounds.is_empty() {
            return Err(NOTHING.into());
        }
        let grow = (bounds.w.max(bounds.h) as f32 / 128.0).clamp(4.0, 24.0);
        let rect = bounds.expand(grow.ceil() as i32 + 2).intersect(&canvas);
        if rect.area() > MAX_DENSE {
            return Err(TOO_BIG.into());
        }
        let (w, h) = (rect.w as usize, rect.h as usize);
        let place = |i: usize| (rect.x + (i % w) as i32, rect.y + (i / w) as i32);
        let inside: Vec<bool> = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (x, y) = place(i);
                cover.get(x, y) > MARKED
            })
            .collect();
        let away = distance_squared(&inside, w, h);
        let open: Vec<bool> = away.iter().map(|d| *d <= grow * grow).collect();
        let fade = grow / 2.0;
        let alpha: Vec<f32> = away
            .iter()
            .map(|d| ((grow - d.sqrt()) / fade + 1.0 / fade).clamp(0.0, 1.0))
            .zip(&open)
            .map(|(a, open)| if *open { a } else { 0.0 })
            .collect();
        let count = open.iter().filter(|o| **o).count() as u64;
        if count * 10 > canvas.area() * 9 {
            return Err(
                "Nearly the whole picture is marked, so there is nothing to fill it from. Mark only what should go."
                    .into(),
            );
        }
        Ok(Self { rect, open, alpha })
    }

    fn index(&self, x: i32, y: i32) -> usize {
        ((y - self.rect.y) as u32 * self.rect.w + (x - self.rect.x) as u32) as usize
    }

    fn is_open(&self, x: i32, y: i32) -> bool {
        self.rect.contains(x, y) && self.open[self.index(x, y)]
    }

    /// how much of the fill shows at a pixel
    pub fn alpha_at(&self, x: i32, y: i32) -> f32 {
        if self.rect.contains(x, y) {
            self.alpha[self.index(x, y)]
        } else {
            0.0
        }
    }
}

fn marked_bounds(cover: &GrayBuf) -> IRect {
    let w = cover.rect.w as usize;
    let mut all = IRect::EMPTY;
    for (i, row) in cover.data.chunks(w.max(1)).enumerate() {
        let first = row.iter().position(|v| *v > MARKED);
        let last = row.iter().rposition(|v| *v > MARKED);
        if let (Some(a), Some(b)) = (first, last) {
            all = all.union(&IRect::new(
                cover.rect.x + a as i32,
                cover.rect.y + i as i32,
                (b - a + 1) as u32,
                1,
            ));
        }
    }
    all
}

/// one look of the model
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    /// the square it sees. on a small picture it can reach past the edges.
    pub sees: IRect,
    /// the part whose hole it fills
    pub fills: IRect,
}

/// how many hole pixels are in each cell, to tell quickly how full a window is
struct Cells {
    rect: IRect,
    cols: i32,
    rows: i32,
    count: Vec<u32>,
}

impl Cells {
    fn new(hole: &Hole) -> Self {
        let rect = hole.rect;
        let cols = (rect.w as i32 + CELL - 1) / CELL;
        let rows = (rect.h as i32 + CELL - 1) / CELL;
        let mut count = vec![0u32; (cols * rows) as usize];
        for (y, row) in hole.open.chunks(rect.w as usize).enumerate() {
            let cells = &mut count[(y as i32 / CELL * cols) as usize..][..cols as usize];
            for (x, open) in row.iter().enumerate() {
                cells[x / CELL as usize] += u32::from(*open);
            }
        }
        Self {
            rect,
            cols,
            rows,
            count,
        }
    }

    fn cell(&self, c: i32, r: i32) -> IRect {
        IRect::new(
            self.rect.x + c * CELL,
            self.rect.y + r * CELL,
            CELL as u32,
            CELL as u32,
        )
    }

    /// about how many hole pixels are inside `area`
    fn holes_in(&self, area: IRect) -> f32 {
        let mut sum = 0.0;
        for r in 0..self.rows {
            for c in 0..self.cols {
                let n = self.count[(r * self.cols + c) as usize];
                if n > 0 {
                    let part = self.cell(c, r).intersect(&area).area();
                    sum += n as f32 * part as f32 / (CELL * CELL) as f32;
                }
            }
        }
        sum
    }

    /// boxes around the marks that belong together
    fn groups(&self) -> Vec<IRect> {
        let mut seen = vec![false; self.count.len()];
        let mut out = Vec::new();
        for start in 0..self.count.len() {
            if seen[start] || self.count[start] == 0 {
                continue;
            }
            seen[start] = true;
            let mut todo = vec![start as i32];
            let mut all = IRect::EMPTY;
            while let Some(i) = todo.pop() {
                let (c, r) = (i % self.cols, i / self.cols);
                all = all.union(&self.cell(c, r));
                for nr in (r - NEAR).max(0)..=(r + NEAR).min(self.rows - 1) {
                    for nc in (c - NEAR).max(0)..=(c + NEAR).min(self.cols - 1) {
                        let n = (nr * self.cols + nc) as usize;
                        if !seen[n] && self.count[n] > 0 {
                            seen[n] = true;
                            todo.push(n as i32);
                        }
                    }
                }
            }
            out.push(all.intersect(&self.rect));
        }
        out
    }
}

/// a square of `side` around the middle of `core`, moved to stay on the canvas where it can
fn square(core: IRect, side: u32, canvas: IRect) -> IRect {
    let along = |from: i32, len: u32, edge: i32, room: u32| {
        let start = from + (len as i32 - side as i32) / 2;
        if side >= room {
            // it cannot fit, so what is past the edges is shared between both sides
            edge - (side - room) as i32 / 2
        } else {
            start.clamp(edge, edge + (room - side) as i32)
        }
    };
    IRect::new(
        along(core.x, core.w, canvas.x, canvas.w),
        along(core.y, core.h, canvas.y, canvas.h),
        side,
        side,
    )
}

/// the windows that fill a hole, in the order they should run: later ones build on what
/// earlier ones drew
pub fn windows(hole: &Hole, canvas: IRect) -> Vec<Window> {
    let cells = Cells::new(hole);
    let mut out = Vec::new();
    for group in cells.groups() {
        let longest = group.w.max(group.h);
        // as much around it as it is wide itself
        let whole = (longest * 2).max(WINDOW);
        let along = std::iter::successors(Some(WINDOW), |s| Some(s * 3 / 2))
            .take_while(|side| *side < whole * 3 / 4)
            .find_map(|side| walk(&cells, group, side, canvas));
        match along {
            Some(steps) => out.extend(steps),
            None => out.push(Window {
                sees: square(group, whole, canvas),
                fills: group,
            }),
        }
    }
    out
}

/// covers a group with windows of one size, or none when one of them would be mostly hole
fn walk(cells: &Cells, group: IRect, side: u32, canvas: IRect) -> Option<Vec<Window>> {
    // each one only fills its middle, where it can see around what it draws
    let step = side * 5 / 8;
    let mut out = Vec::new();
    for y in (group.y..group.bottom()).step_by(step as usize) {
        for x in (group.x..group.right()).step_by(step as usize) {
            let fills = IRect::new(x, y, step, step).intersect(&group);
            if cells.holes_in(fills) <= 0.0 {
                continue;
            }
            let sees = square(IRect::new(x, y, step, step), side, canvas);
            if cells.holes_in(sees) > MOST_HOLE * sees.area() as f32 {
                return None;
            }
            out.push(Window { sees, fills });
            if out.len() > MOST_WINDOWS {
                return None;
            }
        }
    }
    Some(out)
}

/// everything the windows look at, so only that part of the picture has to be drawn
pub fn looked_at(windows: &[Window], canvas: IRect) -> IRect {
    windows
        .iter()
        .fold(IRect::EMPTY, |all, w| all.union(&w.sees))
        .intersect(&canvas)
}

/// a place past the edge of `len` pixels, folded back in as if there were a mirror
fn mirrored(at: i32, start: i32, len: u32) -> i32 {
    let len = len as i32;
    if len <= 1 {
        return start;
    }
    let p = (at - start).rem_euclid(2 * len);
    start + if p < len { p } else { 2 * len - 1 - p }
}

/// fills the hole in `pic`, window by window. `step` is told how many windows are done and
/// can stop it.
pub fn fill(
    pic: &mut ColorBuf,
    hole: &Hole,
    windows: &[Window],
    filler: &mut dyn HoleFiller,
    mut step: impl FnMut(usize) -> Result<(), JobError>,
) -> Result<(), JobError> {
    // what is still to be drawn: once filled, a pixel is something to go by
    let mut left = Hole {
        rect: hole.rect,
        open: hole.open.clone(),
        alpha: Vec::new(),
    };
    for (i, win) in windows.iter().enumerate() {
        step(i)?;
        let (sees, fills) = (win.sees, win.fills.intersect(&hole.rect));
        let todo =
            (fills.y..fills.bottom()).any(|y| (fills.x..fills.right()).any(|x| left.is_open(x, y)));
        if !todo {
            continue;
        }
        let area = [sees.x as f32, sees.y as f32, sees.w as f32, sees.h as f32];
        let on = pic.rect;
        let fold = |x: i32, y: i32| (mirrored(x, on.x, on.w), mirrored(y, on.y, on.h));
        let seen = draw_part(area, WINDOW, WINDOW, |x, y| -> [f32; 3] {
            let (x, y) = fold(x, y);
            let c = pic.get(x, y);
            [0, 1, 2].map(|k| c[k] * c[3] + 1.0 - c[3])
        });
        let mut mask = draw_part(area, WINDOW, WINDOW, |x, y| {
            let (x, y) = fold(x, y);
            [f32::from(u8::from(left.is_open(x, y)))]
        });
        // a pixel with any of the object in it is no use to the model
        mask.iter_mut()
            .for_each(|v| *v = f32::from(u8::from(*v > 0.001)));
        let drawn = filler.fill(&seen, &mask)?;
        let n = WINDOW as i32;
        let at = |x: i32, y: i32| -> [f32; 3] {
            let i = (y.clamp(0, n - 1) * n + x.clamp(0, n - 1)) as usize * 3;
            [drawn[i], drawn[i + 1], drawn[i + 2]]
        };
        let scale = WINDOW as f32 / sees.w as f32;
        for y in fills.y..fills.bottom() {
            for x in fills.x..fills.right() {
                if !left.is_open(x, y) {
                    continue;
                }
                let c = between(
                    (x as f32 + 0.5 - area[0]) * scale,
                    (y as f32 + 0.5 - area[1]) * scale,
                    at,
                );
                let i = ((y - on.y) as u32 * on.w + (x - on.x) as u32) as usize;
                for (to, v) in pic.data[i].iter_mut().zip(c) {
                    *to = (v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
                }
                let done = left.index(x, y);
                left.open[done] = false;
            }
        }
    }
    step(windows.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANVAS: IRect = IRect {
        x: 0,
        y: 0,
        w: 4000,
        h: 3000,
    };

    fn stroke(points: &[[f32; 2]], size: f32) -> RemoveMark {
        RemoveMark {
            points: points.to_vec(),
            size,
        }
    }

    fn hole(marks: &[RemoveMark], canvas: IRect) -> Hole {
        Hole::new(&marked(marks, canvas).unwrap().unwrap(), canvas).unwrap()
    }

    /// every open pixel is filled by some window, and windows stay on the canvas
    fn check(hole: &Hole, windows: &[Window], canvas: IRect) {
        for (i, open) in hole.open.iter().enumerate() {
            let (x, y) = (
                hole.rect.x + (i as u32 % hole.rect.w) as i32,
                hole.rect.y + (i as u32 / hole.rect.w) as i32,
            );
            assert!(
                !open || windows.iter().any(|w| w.fills.contains(x, y)),
                "{x},{y} is never filled"
            );
        }
        for w in windows {
            assert_eq!(w.sees.w, w.sees.h);
            if w.sees.w <= canvas.w && w.sees.h <= canvas.h {
                assert!(canvas.contains_rect(&w.sees), "{w:?}");
            }
            assert!(w.sees.contains_rect(&w.fills), "{w:?}");
        }
    }

    #[test]
    fn a_stroke_covers_its_brush_and_no_more() {
        let m = marked(&[stroke(&[[100.0, 100.0], [200.0, 100.0]], 20.0)], CANVAS)
            .unwrap()
            .unwrap();
        assert_eq!(m.get(150, 100), 1.0);
        assert_eq!(m.get(150, 108), 1.0);
        assert_eq!(m.get(150, 112), 0.0);
        assert_eq!(m.get(208, 100), 1.0, "the end is round");
        assert_eq!(m.get(208, 108), 0.0);
        // a click is a dot, and marks off the canvas are nothing
        let dot = marked(&[stroke(&[[5.0, 5.0]], 10.0)], CANVAS).unwrap();
        assert_eq!(dot.unwrap().get(5, 5), 1.0);
        let off = [
            stroke(&[[-50.0, 5.0]], 10.0),
            stroke(&[[f32::NAN, 5.0]], 10.0),
        ];
        assert!(marked(&off, CANVAS).unwrap().is_none());
    }

    #[test]
    fn the_hole_reaches_past_the_marks_and_fades_there() {
        let h = hole(&[stroke(&[[500.0, 500.0]], 100.0)], CANVAS);
        assert_eq!(h.alpha_at(500, 500), 1.0);
        assert_eq!(h.alpha_at(548, 500), 1.0, "all that was marked is replaced");
        let edge: Vec<f32> = (548..558).map(|x| h.alpha_at(x, 500)).collect();
        assert!(edge.windows(2).all(|p| p[0] >= p[1]), "{edge:?}");
        assert!(edge.iter().any(|a| *a > 0.0 && *a < 1.0), "{edge:?}");
        assert_eq!(edge[9], 0.0);
        // it never fades towards the edge of the canvas, where nothing is beside it
        let corner = hole(&[stroke(&[[0.0, 0.0]], 100.0)], CANVAS);
        assert_eq!(corner.alpha_at(0, 0), 1.0);
    }

    #[test]
    fn a_small_thing_is_filled_at_full_size() {
        let h = hole(&[stroke(&[[1000.0, 1000.0]], 120.0)], CANVAS);
        let w = windows(&h, CANVAS);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].sees.w, WINDOW);
        check(&h, &w, CANVAS);
        // also in a corner
        let h = hole(&[stroke(&[[3990.0, 10.0]], 120.0)], CANVAS);
        check(&h, &windows(&h, CANVAS), CANVAS);
    }

    #[test]
    fn a_big_thing_is_seen_whole() {
        let h = hole(&[stroke(&[[2000.0, 1500.0]], 900.0)], CANVAS);
        let w = windows(&h, CANVAS);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!((1800..2100).contains(&w[0].sees.w), "{w:?}");
        check(&h, &w, CANVAS);
    }

    #[test]
    fn a_wire_is_followed_at_full_size() {
        let h = hole(&[stroke(&[[100.0, 400.0], [3900.0, 900.0]], 14.0)], CANVAS);
        let w = windows(&h, CANVAS);
        assert!(w.len() > 8, "{}", w.len());
        assert!(w.iter().all(|w| w.sees.w == WINDOW));
        check(&h, &w, CANVAS);
    }

    #[test]
    fn things_far_apart_are_filled_on_their_own() {
        let dots = [
            stroke(&[[300.0, 300.0]], 60.0),
            stroke(&[[3500.0, 2500.0]], 60.0),
            stroke(&[[3560.0, 2540.0]], 60.0),
        ];
        let h = hole(&dots, CANVAS);
        let w = windows(&h, CANVAS);
        assert_eq!(w.len(), 2, "{w:?}");
        assert!(w.iter().all(|w| w.sees.w == WINDOW));
        check(&h, &w, CANVAS);
    }

    #[test]
    fn a_picture_smaller_than_a_window_still_works() {
        let small = IRect::of_size(200, 120);
        let h = hole(&[stroke(&[[100.0, 60.0]], 30.0)], small);
        let w = windows(&h, small);
        assert_eq!(w.len(), 1);
        assert!(w[0].sees.contains_rect(&small));
        assert_eq!(looked_at(&w, small), small);
        assert_eq!(mirrored(-1, 0, 200), 0);
        assert_eq!(mirrored(200, 0, 200), 199);
        assert_eq!(mirrored(-201, 0, 200), 199);
        assert_eq!(mirrored(57, 0, 200), 57);
    }

    #[test]
    fn marking_nothing_or_everything_is_refused() {
        let nothing = GrayBuf::new(IRect::new(10, 10, 50, 50));
        assert!(Hole::new(&nothing, CANVAS).unwrap_err().contains("Paint"));
        let small = IRect::of_size(100, 100);
        let all = marked(&[stroke(&[[50.0, 50.0]], 400.0)], small).unwrap();
        assert!(
            Hole::new(&all.unwrap(), small)
                .unwrap_err()
                .contains("whole")
        );
    }

    /// fills with the average of what is not hole, and never sees the object
    struct Average {
        looks: usize,
    }

    impl HoleFiller for Average {
        fn fill(&mut self, picture: &[f32], hole: &[f32]) -> Result<Vec<f32>, JobError> {
            self.looks += 1;
            let px = picture.as_chunks::<3>().0;
            let known: Vec<&[f32; 3]> = px
                .iter()
                .zip(hole)
                .filter(|(_, m)| **m == 0.0)
                .map(|(p, _)| p)
                .collect();
            assert!(
                known.iter().all(|p| p[0] < 0.9),
                "part of the object was left in view"
            );
            let mean: [f32; 3] =
                [0, 1, 2].map(|k| known.iter().map(|p| p[k]).sum::<f32>() / known.len() as f32);
            Ok(px
                .iter()
                .zip(hole)
                .flat_map(|(p, m)| if *m > 0.0 { mean } else { *p })
                .collect())
        }
    }

    #[test]
    fn filling_replaces_the_object_and_nothing_else() {
        // red wires and a red disc on green
        let canvas = IRect::of_size(1500, 900);
        for marks in [
            vec![stroke(&[[60.0, 100.0], [1400.0, 200.0]], 12.0)],
            vec![stroke(&[[700.0, 450.0]], 420.0)],
        ] {
            let red = marked(&marks, canvas).unwrap().unwrap();
            let (green, red_px) = ([6_000u16, 40_000, 9_000, 65_535], [65_535, 0, 0, 65_535]);
            let mut pic = ColorBuf {
                rect: canvas,
                data: (0..canvas.area())
                    .map(|i| {
                        let (x, y) = ((i % 1500) as i32, (i / 1500) as i32);
                        if red.get(x, y) > 0.0 { red_px } else { green }
                    })
                    .collect(),
            };
            let h = Hole::new(&red, canvas).unwrap();
            let w = windows(&h, canvas);
            let mut filler = Average { looks: 0 };
            let mut last = 0;
            fill(&mut pic, &h, &w, &mut filler, |n| {
                last = n;
                Ok(())
            })
            .unwrap();
            assert_eq!(filler.looks, w.len());
            assert_eq!(last, w.len());
            for (i, p) in pic.data.iter().enumerate() {
                for k in 0..3 {
                    assert!(p[k].abs_diff(green[k]) < 100, "pixel {i}: {p:?}");
                }
            }
        }
    }
}
