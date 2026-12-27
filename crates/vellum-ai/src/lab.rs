//! cie lab colour, as the colourisers see it: lightness from 0 to 100, then green to red
//! and blue to yellow. d65 white, from and to straight srgb.

const WHITE: [f32; 3] = [0.950_47, 1.0, 1.088_83];
const E: f32 = 216.0 / 24_389.0;
const K: f32 = 24_389.0 / 27.0;

pub fn to_linear(v: f32) -> f32 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub fn from_linear(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

pub fn from_srgb(rgb: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = rgb.map(to_linear);
    let x = 0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b;
    let y = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175 * b;
    let z = 0.019_333_9 * r + 0.119_192 * g + 0.950_304_1 * b;
    let f = |v: f32| {
        if v > E {
            v.cbrt()
        } else {
            (K * v + 16.0) / 116.0
        }
    };
    let (fx, fy, fz) = (f(x / WHITE[0]), f(y / WHITE[1]), f(z / WHITE[2]));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// colours srgb cannot show are pulled into range
pub fn to_srgb([l, a, b]: [f32; 3]) -> [f32; 3] {
    let fy = (l + 16.0) / 116.0;
    let (fx, fz) = (fy + a / 500.0, fy - b / 200.0);
    let back = |f: f32| {
        let cube = f * f * f;
        if cube > E {
            cube
        } else {
            (116.0 * f - 16.0) / K
        }
    };
    let x = back(fx) * WHITE[0];
    let y = back(fy) * WHITE[1];
    let z = back(fz) * WHITE[2];
    let r = 3.240_454_2 * x - 1.537_138_5 * y - 0.498_531_4 * z;
    let g = -0.969_266 * x + 1.876_010_8 * y + 0.041_556 * z;
    let b = 0.055_643_4 * x - 0.204_025_9 * y + 1.057_225_2 * z;
    [r, g, b].map(|v| from_linear(v.clamp(0.0, 1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 3], b: [f32; 3], by: f32) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() <= by)
    }

    #[test]
    fn known_colours_land_where_the_tables_say() {
        assert!(close(from_srgb([1.0; 3]), [100.0, 0.0, 0.0], 0.02));
        assert!(close(from_srgb([0.0; 3]), [0.0; 3], 0.02));
        assert!(close(
            from_srgb([1.0, 0.0, 0.0]),
            [53.24, 80.09, 67.2],
            0.05
        ));
        assert!(close(
            from_srgb([0.0, 0.0, 1.0]),
            [32.3, 79.19, -107.86],
            0.05
        ));
    }

    #[test]
    fn there_and_back_again() {
        for r in 0..=4 {
            for g in 0..=4 {
                for b in 0..=4 {
                    let rgb = [r, g, b].map(|v| v as f32 / 4.0);
                    assert!(close(to_srgb(from_srgb(rgb)), rgb, 0.002), "{rgb:?}");
                }
            }
        }
    }
}
