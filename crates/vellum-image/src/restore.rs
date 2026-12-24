//! face restore: turning each face upright the way gfpgan expects it, and laying what it
//! draws back over the face without a visible edge.

use rayon::prelude::*;
use vellum_ai::repair::{FACE_POINTS, WINDOW};
use vellum_ai::{Face, FaceRestorer};
use vellum_core::jobs::JobError;
use vellum_gpu::IRect;

use crate::cutout::{between, draw_part};
use crate::selection::ColorBuf;

/// the oval of the upright face that is laid back: around brows, cheeks and chin, leaving
/// out most of the hair and all of the background, which the model only guesses at
const OVAL_AT: [f32; 2] = [256.0, 290.0];
const OVAL: [f32; 2] = [195.0, 215.0];
/// the oval is solid up to here and gone at its rim
const SOLID: f32 = 0.72;
/// colours are matched over areas about this wide, in the upright face's pixels
const TONE: usize = 40;

/// turns, scales and moves: `x' = a x - b y + c`, `y' = b x + a y + d`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placing {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
}

impl Placing {
    /// the one that brings `from` closest to `to`, without stretching or mirroring
    fn fit(from: &[[f32; 2]; 5], to: &[[f32; 2]; 5]) -> Option<Self> {
        let middle = |p: &[[f32; 2]; 5]| [0, 1].map(|k| p.iter().map(|q| q[k]).sum::<f32>() / 5.0);
        let (mf, mt) = (middle(from), middle(to));
        let (mut size, mut same, mut cross) = (0.0, 0.0, 0.0);
        for (f, t) in from.iter().zip(to) {
            let (fx, fy) = (f[0] - mf[0], f[1] - mf[1]);
            let (tx, ty) = (t[0] - mt[0], t[1] - mt[1]);
            size += fx * fx + fy * fy;
            same += fx * tx + fy * ty;
            cross += fx * ty - fy * tx;
        }
        let (a, b) = (same / size, cross / size);
        let fits = a.is_finite() && b.is_finite() && a.hypot(b) > 1e-6;
        fits.then(|| Self {
            a,
            b,
            c: mt[0] - a * mf[0] + b * mf[1],
            d: mt[1] - b * mf[0] - a * mf[1],
        })
    }

    fn apply(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [
            self.a * x - self.b * y + self.c,
            self.b * x + self.a * y + self.d,
        ]
    }

    fn back(&self) -> Self {
        let long = self.a * self.a + self.b * self.b;
        let (a, b) = (self.a / long, -self.b / long);
        Self {
            a,
            b,
            c: -(a * self.c - b * self.d),
            d: -(b * self.c + a * self.d),
        }
    }

    fn scale(&self) -> f32 {
        self.a.hypot(self.b)
    }
}

/// how to turn a face upright, from the picture to the model's square
pub fn upright(face: &Face) -> Option<Placing> {
    let p = &face.points;
    if p.len() < 68 {
        return None;
    }
    let mean = |r: std::ops::Range<usize>| {
        let n = r.len() as f32;
        [0, 1].map(|k| p[r.clone()].iter().map(|q| q[k]).sum::<f32>() / n)
    };
    // of the 68 points, 36 to 47 go around the eyes, 30 is the tip of the nose, and 48 and
    // 54 are the corners of the mouth
    let five = [mean(36..42), mean(42..48), p[30], p[48], p[54]];
    Placing::fit(&five, &FACE_POINTS)
}

/// how much of the redrawn face shows at a place in the model's square
fn oval([x, y]: [f32; 2]) -> f32 {
    let d = ((x - OVAL_AT[0]) / OVAL[0]).hypot((y - OVAL_AT[1]) / OVAL[1]);
    let t = ((1.0 - d) / (1.0 - SOLID)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// a face as the model redrew it, and where it goes
pub struct Redrawn {
    placing: Placing,
    pixels: Vec<f32>,
    /// the pixels of the picture it reaches
    pub rect: IRect,
}

impl Redrawn {
    /// colour and coverage for one pixel of the picture
    pub fn at(&self, x: i32, y: i32) -> ([f32; 3], f32) {
        let here = self.placing.apply([x as f32 + 0.5, y as f32 + 0.5]);
        let share = oval(here);
        if share <= 0.0 {
            return ([0.0; 3], 0.0);
        }
        let n = WINDOW as i32;
        let pixel = |x: i32, y: i32| -> [f32; 3] {
            let i = (y.clamp(0, n - 1) * n + x.clamp(0, n - 1)) as usize * 3;
            [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2]]
        };
        // a small face in the picture covers several of the model's pixels with each of its own
        let step = self.placing.scale();
        let many = (step.ceil() as i32).clamp(1, 12);
        let mut sum = [0.0; 3];
        for j in 0..many {
            for i in 0..many {
                let off = |k: i32| ((k as f32 + 0.5) / many as f32 - 0.5) * step;
                let c = between(here[0] + off(i), here[1] + off(j), pixel);
                for k in 0..3 {
                    sum[k] += c[k];
                }
            }
        }
        (sum.map(|v| v / (many * many) as f32), share)
    }
}

/// the wide average of a square picture, three passes of a sliding box
fn tones(pixels: &mut Vec<f32>, n: usize) {
    let r = TONE / 2;
    let slide = |src: &[f32], out: &mut [f32]| {
        out.par_chunks_mut(n * 3).enumerate().for_each(|(y, row)| {
            // reads a column and writes a row, so doing it twice covers both directions
            let get = |i: usize| -> [f32; 3] {
                let at = (i.min(n - 1) * n + y) * 3;
                [src[at], src[at + 1], src[at + 2]]
            };
            let mut sum = [0.0f32; 3];
            for i in 0..=2 * r {
                let c = get(i.saturating_sub(r));
                (0..3).for_each(|k| sum[k] += c[k]);
            }
            for (x, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                *px = sum.map(|v| v / (2 * r + 1) as f32);
                let (gone, next) = (get(x.saturating_sub(r)), get(x + r + 1));
                (0..3).for_each(|k| sum[k] += next[k] - gone[k]);
            }
        });
    };
    let mut other = vec![0.0; pixels.len()];
    for _ in 0..6 {
        slide(pixels, &mut other);
        std::mem::swap(pixels, &mut other);
    }
}

/// has the model redraw one face of `pic`
pub fn redraw(
    pic: &ColorBuf,
    face: &Face,
    model: &mut dyn FaceRestorer,
) -> Result<Option<Redrawn>, JobError> {
    let Some(placing) = upright(face) else {
        return Ok(None);
    };
    let back = placing.back();
    let n = WINDOW;
    let on = pic.rect;
    let pixel = |x: i32, y: i32| -> [f32; 3] {
        // past the edge the picture goes on as it ends
        let c = pic.get(
            x.clamp(on.x, on.right() - 1),
            y.clamp(on.y, on.bottom() - 1),
        );
        [0, 1, 2].map(|k| c[k] * c[3] + 1.0 - c[3])
    };
    // the square turned in the picture, each of its pixels averaging what it covers
    let step = back.scale();
    let many = (step.ceil() as i32).clamp(1, 12);
    let seen = draw_part([0.0, 0.0, n as f32, n as f32], n, n, |x, y| -> [f32; 3] {
        let at = back.apply([x as f32 + 0.5, y as f32 + 0.5]);
        let mut sum = [0.0; 3];
        for j in 0..many {
            for i in 0..many {
                let off = |k: i32| ((k as f32 + 0.5) / many as f32 - 0.5) * step;
                let c = between(at[0] + off(i), at[1] + off(j), pixel);
                for k in 0..3 {
                    sum[k] += c[k];
                }
            }
        }
        sum.map(|v| v / (many * many) as f32)
    });
    let mut pixels = model.restore(&seen)?;
    if pixels.len() != seen.len() {
        return Err(JobError::fatal(
            "The face model answered with something unexpected.",
        ));
    }
    // it likes to change the light a little, which would show as a patch. what is wide and
    // soft comes from the photo, the detail from the model.
    let mut shift: Vec<f32> = seen.iter().zip(&pixels).map(|(s, p)| s - p).collect();
    tones(&mut shift, n as usize);
    for (p, s) in pixels.iter_mut().zip(&shift) {
        *p = (*p + s).clamp(0.0, 1.0);
    }
    // the box around the oval
    let mut reach = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let [x, y] = back.apply([OVAL_AT[0] + sx * OVAL[0], OVAL_AT[1] + sy * OVAL[1]]);
        reach = [
            reach[0].min(x),
            reach[1].min(y),
            reach[2].max(x),
            reach[3].max(y),
        ];
    }
    let rect = IRect::from_corners(
        reach[0].floor() as i32,
        reach[1].floor() as i32,
        reach[2].ceil() as i32,
        reach[3].ceil() as i32,
    )
    .intersect(&on);
    Ok((!rect.is_empty()).then_some(Redrawn {
        placing,
        pixels,
        rect,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a face whose points sit where the model wants them, then turned, scaled and moved
    fn face(turn: f32, size: f32, at: [f32; 2]) -> Face {
        let mut points = vec![[0.0; 2]; 68];
        for (i, p) in points.iter_mut().enumerate() {
            *p = match i {
                36..42 => FACE_POINTS[0],
                42..48 => FACE_POINTS[1],
                48 => FACE_POINTS[3],
                54 => FACE_POINTS[4],
                _ => FACE_POINTS[2],
            };
        }
        let (s, c) = turn.sin_cos();
        for p in &mut points {
            let [x, y] = [p[0] - 256.0, p[1] - 256.0].map(|v| v * size);
            *p = [c * x - s * y + at[0], s * x + c * y + at[1]];
        }
        Face {
            rect: [0.0; 4],
            score: 1.0,
            points,
        }
    }

    #[test]
    fn a_turned_face_is_brought_upright_and_back() {
        for (turn, size) in [(0.0, 1.0), (0.6, 0.3), (-2.0, 2.5)] {
            let f = face(turn, size, [800.0, 600.0]);
            let p = upright(&f).unwrap();
            for (i, want) in [(36, 0), (42, 1), (30, 2), (48, 3), (54, 4)] {
                let got = p.apply(f.points[i]);
                assert!(
                    (got[0] - FACE_POINTS[want][0]).hypot(got[1] - FACE_POINTS[want][1]) < 0.1,
                    "{turn} {size}: {got:?}"
                );
            }
            assert!((p.scale() * size - 1.0).abs() < 1e-3);
            let there = p.back().apply(p.apply([123.0, 45.0]));
            assert!((there[0] - 123.0).abs() < 0.05 && (there[1] - 45.0).abs() < 0.05);
        }
        // points all in one place are no face
        let mut flat = face(0.0, 1.0, [0.0; 2]);
        flat.points.fill([5.0, 5.0]);
        assert!(upright(&flat).is_none());
    }

    #[test]
    fn the_oval_is_solid_on_the_face_and_gone_before_the_edge() {
        for p in FACE_POINTS {
            assert_eq!(oval(p), 1.0, "{p:?}");
        }
        for i in 0..512 {
            let i = i as f32;
            for p in [[i, 0.0], [i, 511.0], [0.0, i], [511.0, i]] {
                assert_eq!(oval(p), 0.0, "{p:?}");
            }
        }
    }

    /// gives the face back a flat step darker, as models that change the light do
    struct Darker;

    impl FaceRestorer for Darker {
        fn restore(&mut self, face: &[f32]) -> Result<Vec<f32>, JobError> {
            Ok(face.iter().map(|v| v - 0.2).collect())
        }
    }

    #[test]
    fn a_redrawn_face_lands_where_it_was_in_its_own_light() {
        let on = IRect::new(30, 40, 500, 400);
        let color = |x: i32, y: i32| {
            [
                0.4 + 0.2 * ((x as f32) * 0.02).sin(),
                0.5,
                0.4 + 0.1 * ((y as f32) * 0.03).cos(),
            ]
        };
        let pic = ColorBuf {
            rect: on,
            data: (0..on.area() as i32)
                .map(|i| {
                    let c = color(on.x + i % 500, on.y + i / 500);
                    [c[0], c[1], c[2], 1.0].map(|v| (v * 65535.0) as u16)
                })
                .collect(),
        };
        for (turn, size) in [(0.3, 0.5), (0.0, 1.4), (0.0, 0.12)] {
            let f = face(turn, size, [280.0, 240.0]);
            let r = redraw(&pic, &f, &mut Darker).unwrap().unwrap();
            assert!(on.contains_rect(&r.rect));
            let (_, share) = r.at(280, 240);
            assert_eq!(share, 1.0);
            for (x, y) in [(280, 240), (290, 250), (270, 236)] {
                let (c, _) = r.at(x, y);
                for (got, want) in c.iter().zip(color(x, y)) {
                    assert!((got - want).abs() < 0.03, "{turn} {size}: {c:?}");
                }
            }
        }
    }
}
