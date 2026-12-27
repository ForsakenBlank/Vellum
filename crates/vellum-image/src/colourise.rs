//! putting a model's colours onto a photo. the model works on a small grey copy, so only
//! its colour is taken: lightness and detail stay the photo's own.

use vellum_ai::{Chroma, lab};

/// lab's a and b at (u, v), 0 to 1 across the picture, blended between the model's cells
pub fn colour_at(chroma: &Chroma, u: f32, v: f32) -> [f32; 2] {
    let (w, h) = (chroma.width as usize, chroma.height as usize);
    let split = |t: f32, n: usize| {
        let at = (t * n as f32 - 0.5).clamp(0.0, (n - 1) as f32);
        (at as usize, (at as usize + 1).min(n - 1), at.fract())
    };
    let (x0, x1, fx) = split(u, w);
    let (y0, y1, fy) = split(v, h);
    std::array::from_fn(|k| {
        let row = |y: usize| {
            let (a, b) = (chroma.ab[y * w + x0][k], chroma.ab[y * w + x1][k]);
            a + (b - a) * fx
        };
        let (top, low) = (row(y0), row(y1));
        top + (low - top) * fy
    })
}

/// a straight srgb pixel given the colour `ab`, keeping how light it is
pub fn recolour(rgb: [f32; 3], [a, b]: [f32; 2]) -> [f32; 3] {
    let [l, ..] = lab::from_srgb(rgb);
    lab::to_srgb([l, a, b])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chroma() -> Chroma {
        Chroma {
            width: 2,
            height: 2,
            ab: vec![[0.0, 0.0], [20.0, 0.0], [0.0, 40.0], [20.0, 40.0]],
        }
    }

    #[test]
    fn colours_blend_between_the_cells() {
        let c = chroma();
        assert_eq!(colour_at(&c, 0.0, 0.0), [0.0, 0.0]);
        assert_eq!(colour_at(&c, 1.0, 1.0), [20.0, 40.0]);
        assert_eq!(colour_at(&c, 0.5, 0.5), [10.0, 20.0]);
        assert_eq!(colour_at(&c, 0.25, 0.75), [0.0, 40.0]);
    }

    #[test]
    fn a_grey_takes_the_colour_and_keeps_its_light() {
        let grey = [0.5, 0.5, 0.5];
        let out = recolour(grey, [30.0, 10.0]);
        assert!(out[0] > out[1] && out[0] > out[2], "{out:?}");
        let (was, now) = (lab::from_srgb(grey)[0], lab::from_srgb(out)[0]);
        assert!((was - now).abs() < 0.5);
        // no colour asked for, so it stays the grey it was
        for v in recolour(grey, [0.0, 0.0]) {
            assert!((v - 0.5).abs() < 0.002);
        }
    }
}
