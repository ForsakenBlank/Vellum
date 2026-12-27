//! fake portrait mode: keeps what is as far away as the focus sharp and blurs the rest
//! more the further it is from it. the second input is the depth map, grey, white nearest.
//!
//! a plain variable blur would smear a sharp subject into the blurred background around
//! it, and keep a blurred foreground hard edged. so each sample counts only if it would
//! reach the pixel: what is behind (or level with) the pixel reaches no further than the
//! pixel's own blur, and what is in front reaches as far as its own blur and lies over it.

use crate::gpu::{Dispatch, GpuError, GpuExec, GpuImage, Kernel};
use crate::graph::{InputSpec, NodeCategory, NodeCx, NodeInfo, NodeKind, Out, input_bounds};
use crate::image::CpuImage;
use crate::params::ParamSpec;
use crate::rect::{Bounds, IRect};

const GOLDEN_ANGLE: f32 = 2.399_963_2;
/// points looked at to see whether something blurred in front reaches this pixel
const SEARCH: i32 = 24;
/// points the blur is made of
const TAPS: i32 = 80;
/// depths closer together than this are the same surface
const LEVEL: f32 = 0.05;
/// how much further from the focus than the sharp range a thing is at full blur
const FALLOFF: f32 = 0.25;

pub struct DepthBlur;

static INFO: NodeInfo = NodeInfo {
    id: "effect.depth_blur",
    title: "Portrait blur",
    category: NodeCategory::Effect,
    description: "Blurs what is nearer or further than the focus, like a wide lens.",
    inputs: &[
        InputSpec {
            id: "image",
            label: "Image",
        },
        InputSpec {
            id: "depth",
            label: "Depth",
        },
    ],
    params: &[
        ParamSpec::pixels("radius", "Blur amount", 200.0, 20.0),
        ParamSpec::percent("focus", "Focus distance", 0.0, 100.0, 100.0),
        ParamSpec::percent("range", "Sharp range", 0.0, 100.0, 10.0),
        ParamSpec::point("point", "Focus point", [0.0, 0.0]).hide(),
        ParamSpec::boolean("view", "Show depth", false).hide(),
    ],
};

/// how far a pixel at depth `d` is spread, in pixels
pub fn spread(d: f32, focus: f32, half: f32, radius: f32) -> f32 {
    radius * (((d - focus).abs() - half) / FALLOFF).clamp(0.0, 1.0)
}

/// how much a sample `dist` away counts for a pixel. `own` and `other` are how far the
/// pixel and the sample are spread. returns whether it lies in front, and its weight.
pub fn weigh(depth: f32, other_depth: f32, own: f32, other: f32, dist: f32) -> (bool, f32) {
    let front = other_depth > depth + LEVEL;
    let reach = if front { other } else { own.min(other) };
    (front, (reach - dist + 0.5).clamp(0.0, 1.0))
}

#[derive(Clone, Copy)]
struct Setup {
    radius: f32,
    focus: f32,
    half: f32,
    view: bool,
}

impl Setup {
    fn of(cx: &NodeCx) -> Self {
        let p = cx.params;
        Self {
            radius: p.float("radius") * cx.scale(),
            focus: p.float("focus") / 100.0,
            half: p.float("range") / 200.0,
            view: p.bool("view"),
        }
    }

    fn idle(&self) -> bool {
        self.radius < 0.5 && !self.view
    }

    fn pixel(&self, input: &CpuImage, depth: &CpuImage, x: i32, y: i32) -> [f32; 4] {
        let at = input.get(x, y);
        let d = depth.get_clamped(x, y)[0];
        if self.view {
            let v = d * at[3];
            return [v, v, v, at[3]];
        }
        let spread_at = |d: f32| spread(d, self.focus, self.half, self.radius);
        let own = spread_at(d);
        let pos = [x as f32 + 0.5, y as f32 + 0.5];
        let spot = |i: i32, n: i32, r: f32| {
            let dist = ((i as f32 + 0.5) / n as f32).sqrt() * r;
            let (s, c) = (i as f32 * GOLDEN_ANGLE).sin_cos();
            ([pos[0] + c * dist, pos[1] + s * dist], dist)
        };
        // colour and depth come from the same pixel: a blend of two would carry the subject's
        // colour with the background's depth
        let cell = |q: [f32; 2]| (q[0].floor() as i32, q[1].floor() as i32);
        let depth_at = |q: [f32; 2]| {
            let (x, y) = cell(q);
            depth.get_clamped(x, y)[0]
        };
        // how far out to look: this pixel's own blur, or that of something in front
        let mut reach = own;
        for i in 0..SEARCH {
            let (q, dist) = spot(i, SEARCH, self.radius);
            let dq = depth_at(q);
            let other = spread_at(dq);
            if dq > d + LEVEL && other >= dist {
                reach = reach.max(other);
            }
        }
        if reach < 0.5 || at[3] <= 0.0 {
            return at;
        }
        // premultiplied sums, so each sample counts by how much of it there is: the empty
        // pixels past the edge of a photo would otherwise darken it
        let (mut back, mut front) = (at, [0.0; 4]);
        for i in 0..TAPS {
            let (q, dist) = spot(i, TAPS, reach);
            let dq = depth_at(q);
            let (ahead, w) = weigh(d, dq, own, spread_at(dq), dist);
            if w <= 0.0 {
                continue;
            }
            let (cx, cy) = cell(q);
            let c = input.get_clamped(cx, cy);
            let sum = if ahead { &mut front } else { &mut back };
            for k in 0..4 {
                sum[k] += c[k] * w;
            }
        }
        let cover = front[3] / TAPS as f32;
        // the colour is blurred, but the pixel is as see through as it was
        std::array::from_fn(|k| {
            if k == 3 {
                return at[3];
            }
            let behind = back[k] / back[3];
            let colour = if front[3] > 0.0 {
                behind + (front[k] / front[3] - behind) * cover
            } else {
                behind
            };
            colour * at[3]
        })
    }
}

const KERNEL: Kernel = Kernel {
    name: "depth_blur",
    body: r#"
fn depth_at(p: vec2<i32>) -> f32 {
    let r = F.in_rect[1];
    if (r.z <= 0 || r.w <= 0) { return 0.0; }
    return textureLoad(in1, clamp_to(r, p), 0).r;
}

fn spread_at(d: f32) -> f32 {
    let a = param(0u);
    return a.x * clamp((abs(d - a.y) - a.z) / 0.25, 0.0, 1.0);
}

fn kernel(p: vec2<i32>) -> vec4<f32> {
    let a = param(0u);
    let at = load0(p);
    let d = depth_at(p);
    if (a.w > 0.5) { return vec4<f32>(vec3<f32>(d * at.a), at.a); }
    let own = spread_at(d);
    let pos = vec2<f32>(p) + vec2<f32>(0.5);
    var reach = own;
    for (var i = 0; i < 24; i = i + 1) {
        let dist = sqrt((f32(i) + 0.5) / 24.0) * a.x;
        let th = f32(i) * 2.3999632;
        let q = pos + vec2<f32>(cos(th), sin(th)) * dist;
        let dq = depth_at(vec2<i32>(floor(q)));
        let other = spread_at(dq);
        if (dq > d + 0.05 && other >= dist) { reach = max(reach, other); }
    }
    if (reach < 0.5 || at.a <= 0.0) { return at; }
    var back = at;
    var front = vec4<f32>(0.0);
    for (var i = 0; i < 80; i = i + 1) {
        let dist = sqrt((f32(i) + 0.5) / 80.0) * reach;
        let th = f32(i) * 2.3999632;
        let q = pos + vec2<f32>(cos(th), sin(th)) * dist;
        let dq = depth_at(vec2<i32>(floor(q)));
        let ahead = dq > d + 0.05;
        var far = spread_at(dq);
        if (!ahead) { far = min(far, own); }
        let w = clamp(far - dist + 0.5, 0.0, 1.0);
        if (w <= 0.0) { continue; }
        let c = load0_clamped(vec2<i32>(floor(q)));
        if (ahead) { front = front + c * w; } else { back = back + c * w; }
    }
    var colour = back.rgb / back.a;
    if (front.a > 0.0) { colour = mix(colour, front.rgb / front.a, front.a / 80.0); }
    return vec4<f32>(colour * at.a, at.a);
}
"#,
};

impl NodeKind for DepthBlur {
    fn info(&self) -> &'static NodeInfo {
        &INFO
    }

    fn bounds(&self, _cx: &NodeCx, inputs: &[Option<Bounds>]) -> Bounds {
        input_bounds(inputs, 0)
    }

    fn input_region(&self, cx: &NodeCx, _input: usize, region: IRect) -> IRect {
        let r = Setup::of(cx).radius;
        region.expand(r.ceil() as i32 + 2)
    }

    fn cpu(&self, cx: &NodeCx, inputs: &[Option<&CpuImage>], region: IRect) -> Out<CpuImage> {
        let Some(image) = inputs.first().copied().flatten() else {
            return Out::Empty;
        };
        let s = Setup::of(cx);
        // without a depth map there is nothing to go by
        let Some(depth) = inputs.get(1).copied().flatten().filter(|_| !s.idle()) else {
            return Out::Input(0);
        };
        Out::New(CpuImage::from_fn(region, |x, y| {
            s.pixel(image, depth, x, y)
        }))
    }

    fn gpu(
        &self,
        cx: &NodeCx,
        gx: &mut GpuExec,
        inputs: &[Option<&GpuImage>],
        region: IRect,
    ) -> Result<Out<GpuImage>, GpuError> {
        let Some(image) = inputs.first().copied().flatten() else {
            return Ok(Out::Empty);
        };
        let s = Setup::of(cx);
        let Some(depth) = inputs.get(1).copied().flatten().filter(|_| !s.idle()) else {
            return Ok(Out::Input(0));
        };
        let params = [[s.radius, s.focus, s.half, f32::from(u8::from(s.view))]];
        Ok(Out::New(gx.dispatch(
            &KERNEL,
            &[Some(image), Some(depth)],
            region,
            Dispatch {
                params: &params,
                ..Default::default()
            },
        )?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_focus_is_sharp_and_blur_grows_away_from_it() {
        assert_eq!(spread(0.8, 0.8, 0.05, 20.0), 0.0);
        assert_eq!(spread(0.84, 0.8, 0.05, 20.0), 0.0);
        assert!((spread(0.625, 0.8, 0.05, 20.0) - 10.0).abs() < 1e-4);
        assert_eq!(spread(0.1, 0.8, 0.05, 20.0), 20.0);
        // nearer than the focus blurs as well
        assert_eq!(spread(1.0, 0.2, 0.05, 20.0), 20.0);
    }

    #[test]
    fn samples_reach_only_as_far_as_they_should() {
        // a sharp subject in front of a blurred pixel does not smear into it
        assert_eq!(weigh(0.1, 0.9, 20.0, 0.0, 3.0), (true, 0.0));
        // blurred things in front lie over a sharp pixel
        assert_eq!(weigh(0.5, 0.9, 0.0, 10.0, 3.0), (true, 1.0));
        // the background does not spread over a sharp subject
        assert_eq!(weigh(0.9, 0.1, 0.0, 20.0, 3.0), (false, 0.0));
        // the same surface blurs itself, fading at the rim
        assert_eq!(weigh(0.3, 0.3, 10.0, 10.0, 10.0), (false, 0.5));
        assert_eq!(weigh(0.3, 0.3, 10.0, 10.0, 11.0), (false, 0.0));
    }

    /// stripes left of the middle, far away, and a red square of subject on the right
    fn scene() -> (CpuImage, CpuImage) {
        let rect = IRect::new(0, 0, 64, 64);
        let subject = |x: i32, y: i32| (32..64).contains(&x) && (16..48).contains(&y);
        let image = CpuImage::from_fn(rect, |x, y| {
            if subject(x, y) {
                [1.0, 0.0, 0.0, 1.0]
            } else {
                let v = f32::from(u8::from(x / 2 % 2 == 0));
                [0.0, v, v, 1.0]
            }
        });
        let depth = CpuImage::from_fn(rect, |x, y| {
            let v = if subject(x, y) { 0.9 } else { 0.1 };
            [v, v, v, 1.0]
        });
        (image, depth)
    }

    #[test]
    fn the_subject_stays_sharp_without_a_halo_around_it() {
        let (image, depth) = scene();
        let s = Setup {
            radius: 8.0,
            focus: 0.9,
            half: 0.05,
            view: false,
        };
        // inside the subject, right up to its edge, nothing changes
        for (x, y) in [(33, 32), (48, 17), (60, 40)] {
            assert_eq!(s.pixel(&image, &depth, x, y), image.get(x, y));
        }
        // the stripes blur, and pick up no red from the subject beside them
        let beside = s.pixel(&image, &depth, 30, 32);
        assert!(beside[0] < 0.001, "{beside:?}");
        assert!(beside[1] > 0.2 && beside[1] < 0.8, "{beside:?}");
    }

    #[test]
    fn a_blurred_foreground_has_a_soft_edge() {
        let (image, depth) = scene();
        let s = Setup {
            radius: 8.0,
            focus: 0.1,
            half: 0.05,
            view: false,
        };
        // the sharp stripes just outside the square now get some of its red
        let outside = s.pixel(&image, &depth, 29, 32);
        assert!(outside[0] > 0.1 && outside[0] < 0.6, "{outside:?}");
        // and far from it they are untouched
        assert_eq!(s.pixel(&image, &depth, 8, 32), image.get(8, 32));
    }

    #[test]
    fn the_empty_pixels_past_a_photo_do_not_darken_its_edge() {
        let rect = IRect::new(0, 0, 32, 32);
        let image = CpuImage::from_fn(rect, |x, _| {
            if x < 20 {
                [0.8, 0.8, 0.8, 1.0]
            } else {
                [0.0; 4]
            }
        });
        let depth = CpuImage::from_fn(rect, |_, _| [0.0, 0.0, 0.0, 1.0]);
        let s = Setup {
            radius: 8.0,
            focus: 1.0,
            half: 0.0,
            view: false,
        };
        let edge = s.pixel(&image, &depth, 19, 16);
        assert!((edge[0] - 0.8).abs() < 1e-5 && edge[3] == 1.0, "{edge:?}");
        assert_eq!(s.pixel(&image, &depth, 25, 16), [0.0; 4]);
    }

    #[test]
    fn a_flat_colour_stays_as_it_is() {
        let rect = IRect::new(0, 0, 16, 16);
        let image = CpuImage::from_fn(rect, |_, _| [0.2, 0.4, 0.6, 1.0]);
        let depth = CpuImage::from_fn(rect, |x, _| {
            let v = x as f32 / 15.0;
            [v, v, v, 1.0]
        });
        let s = Setup {
            radius: 6.0,
            focus: 1.0,
            half: 0.0,
            view: false,
        };
        for x in 0..16 {
            let got = s.pixel(&image, &depth, x, 8);
            for (k, want) in [0.2, 0.4, 0.6, 1.0].into_iter().enumerate() {
                assert!((got[k] - want).abs() < 1e-5, "{got:?}");
            }
        }
    }
}
