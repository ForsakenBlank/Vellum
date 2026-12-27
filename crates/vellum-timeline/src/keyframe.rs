//! keyframes for any parameter.
//!
//! an [`Animated`] value is either fixed or follows its keyframes. it works for every type
//! that can be mixed ([`Animatable`]): node parameters here, and later things like the
//! paths of a shape layer.
//!
//! the easing belongs to the keyframe a segment starts at and shapes the progress from its
//! value to the next one, from 0 to 1. working on progress rather than on values is what
//! lets one curve ease a number, a colour or a position alike.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vellum_gpu::ParamValue;
use vellum_gpu::params::GradientStop;

use crate::time::Time;

/// a value keyframes can animate
pub trait Animatable: Clone {
    /// the value `f` of the way to `next`. an easing can overshoot, so `f` may lie a little
    /// outside 0 to 1.
    fn mix(&self, next: &Self, f: f64) -> Self;
}

/// how a value moves from one keyframe to the next
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", tag = "type")]
#[ts(export)]
pub enum Easing {
    #[default]
    Linear,
    /// stays put, then jumps at the next keyframe
    Hold,
    /// a curve from (0, 0) to (1, 1) with two handles, time across and progress up, like
    /// css `cubic-bezier`. `x1` and `x2` stay within 0 and 1 so time never runs backwards.
    Bezier { x1: f32, y1: f32, x2: f32, y2: f32 },
}

impl Easing {
    pub const EASE_IN: Easing = Easing::bezier(0.42, 0.0, 1.0, 1.0);
    pub const EASE_OUT: Easing = Easing::bezier(0.0, 0.0, 0.58, 1.0);
    pub const EASE_IN_OUT: Easing = Easing::bezier(0.42, 0.0, 0.58, 1.0);

    pub const fn bezier(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Easing::Bezier { x1, y1, x2, y2 }
    }

    pub fn is_valid(self) -> bool {
        match self {
            Easing::Linear | Easing::Hold => true,
            Easing::Bezier { x1, y1, x2, y2 } => {
                (0.0..=1.0).contains(&x1)
                    && (0.0..=1.0).contains(&x2)
                    && y1.is_finite()
                    && y2.is_finite()
            }
        }
    }

    /// how far the value has moved when `x` of the time has passed
    pub fn progress(self, x: f64) -> f64 {
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        match self {
            Easing::Linear => x,
            Easing::Hold => 0.0,
            Easing::Bezier { x1, y1, x2, y2 } => {
                let s = solve(f64::from(x1), f64::from(x2), x);
                cubic(f64::from(y1), f64::from(y2), s)
            }
        }
    }
}

/// one axis of the curve: a cubic bezier from 0 to 1 with handles at `a` and `b`
fn cubic(a: f64, b: f64, s: f64) -> f64 {
    let r = 1.0 - s;
    3.0 * r * r * s * a + 3.0 * r * s * s * b + s * s * s
}

/// where on the curve the time is `x`. newton's method, kept inside a shrinking bracket so
/// curves that go flat or straight up still settle.
fn solve(a: f64, b: f64, x: f64) -> f64 {
    let (mut low, mut high, mut s) = (0.0, 1.0, x);
    for _ in 0..60 {
        let off = cubic(a, b, s) - x;
        if off.abs() < 1e-13 {
            break;
        }
        if off > 0.0 {
            high = s;
        } else {
            low = s;
        }
        let r = 1.0 - s;
        let slope = 3.0 * r * r * a + 6.0 * r * s * (b - a) + 3.0 * s * s * (1.0 - b);
        let step = s - off / slope;
        s = if step > low && step < high {
            step
        } else {
            (low + high) / 2.0
        };
    }
    s
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Keyframe<V> {
    /// on the clip's own clock (see `Clip::content_time`)
    pub time: Time,
    pub value: V,
    /// the way to the next keyframe
    #[serde(default)]
    pub easing: Easing,
}

impl<V> Keyframe<V> {
    pub fn new(time: Time, value: V, easing: Easing) -> Self {
        Self {
            time,
            value,
            easing,
        }
    }
}

/// a value that is fixed, or animated by keyframes
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Animated<V> {
    /// what it is while there are no keyframes
    pub value: V,
    /// in order of time, never two at once
    #[serde(default = "Vec::new")]
    pub keys: Vec<Keyframe<V>>,
}

impl<V: Animatable> Animated<V> {
    pub fn fixed(value: V) -> Self {
        Self {
            value,
            keys: Vec::new(),
        }
    }

    pub fn is_animated(&self) -> bool {
        !self.keys.is_empty()
    }

    /// the value at a time. it holds still before the first keyframe and after the last.
    pub fn at(&self, t: Time) -> V {
        let after = self.keys.partition_point(|k| k.time <= t);
        let Some(from) = after.checked_sub(1).and_then(|i| self.keys.get(i)) else {
            return self
                .keys
                .first()
                .map_or_else(|| self.value.clone(), |k| k.value.clone());
        };
        let Some(to) = self.keys.get(after) else {
            return from.value.clone();
        };
        if from.time == t || from.easing == Easing::Hold {
            return from.value.clone();
        }
        let x = (t - from.time).ticks() as f64 / (to.time - from.time).ticks() as f64;
        from.value.mix(&to.value, from.easing.progress(x))
    }

    pub fn key_at(&self, t: Time) -> Option<&Keyframe<V>> {
        self.keys
            .binary_search_by_key(&t, |k| k.time)
            .ok()
            .map(|i| &self.keys[i])
    }

    /// adds a keyframe, replacing one at the same time
    pub fn set_key(&mut self, key: Keyframe<V>) {
        match self.keys.binary_search_by_key(&key.time, |k| k.time) {
            Ok(i) => self.keys[i] = key,
            Err(i) => self.keys.insert(i, key),
        }
    }

    /// takes a keyframe out. the value stays what the last one said once none are left.
    pub fn remove_key(&mut self, t: Time) -> Option<Keyframe<V>> {
        let i = self.keys.binary_search_by_key(&t, |k| k.time).ok()?;
        let key = self.keys.remove(i);
        if self.keys.is_empty() {
            self.value = key.value.clone();
        }
        Some(key)
    }

    /// moves every keyframe
    pub fn shift(&mut self, by: Time) {
        for key in &mut self.keys {
            key.time += by;
        }
    }

    /// what is wrong with the keyframes, if anything
    pub fn check(&self) -> Result<(), String> {
        if self.keys.iter().any(|k| !k.time.in_bounds()) {
            return Err("a keyframe is too far away".into());
        }
        if self.keys.windows(2).any(|w| w[0].time >= w[1].time) {
            return Err("keyframes are out of order".into());
        }
        if self.keys.iter().any(|k| !k.easing.is_valid()) {
            return Err("a keyframe has an easing curve that runs backwards in time".into());
        }
        Ok(())
    }
}

impl Animatable for f32 {
    fn mix(&self, next: &Self, f: f64) -> Self {
        (f64::from(*self) + (f64::from(*next) - f64::from(*self)) * f) as f32
    }
}

impl Animatable for f64 {
    fn mix(&self, next: &Self, f: f64) -> Self {
        self + (next - self) * f
    }
}

impl<const N: usize> Animatable for [f32; N] {
    fn mix(&self, next: &Self, f: f64) -> Self {
        std::array::from_fn(|i| self[i].mix(&next[i], f))
    }
}

/// values without anything between them (switches, choices, gradients and curves with a
/// different number of points) stay as they are until the next keyframe
impl Animatable for ParamValue {
    fn mix(&self, next: &Self, f: f64) -> Self {
        match (self, next) {
            (ParamValue::Float(a), ParamValue::Float(b)) => ParamValue::Float(a.mix(b, f)),
            (ParamValue::Int(a), ParamValue::Int(b)) => {
                ParamValue::Int(f64::from(*a).mix(&f64::from(*b), f).round() as i32)
            }
            (ParamValue::Color(a), ParamValue::Color(b)) => ParamValue::Color(a.mix(b, f)),
            (ParamValue::Point(a), ParamValue::Point(b)) => ParamValue::Point(a.mix(b, f)),
            (ParamValue::Matrix(a), ParamValue::Matrix(b)) => ParamValue::Matrix(a.mix(b, f)),
            (ParamValue::Gradient(a), ParamValue::Gradient(b)) if a.len() == b.len() => {
                ParamValue::Gradient(
                    a.iter()
                        .zip(b)
                        .map(|(a, b)| GradientStop {
                            offset: a.offset.mix(&b.offset, f),
                            color: a.color.mix(&b.color, f),
                        })
                        .collect(),
                )
            }
            (ParamValue::Curve(a), ParamValue::Curve(b)) if a.len() == b.len() => {
                ParamValue::Curve(a.iter().zip(b).map(|(a, b)| a.mix(b, f)).collect())
            }
            _ => self.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(ms: i64) -> Time {
        Time::from_millis(ms)
    }

    fn ramp(easing: Easing) -> Animated<f32> {
        let mut a = Animated::fixed(5.0);
        a.set_key(Keyframe::new(t(1000), 0.0, easing));
        a.set_key(Keyframe::new(t(2000), 10.0, Easing::Linear));
        a
    }

    #[test]
    fn a_fixed_value_never_changes() {
        let a = Animated::fixed(3.0f32);
        assert!(!a.is_animated());
        assert_eq!(a.at(t(-500)), 3.0);
        assert_eq!(a.at(t(99_000)), 3.0);
    }

    #[test]
    fn linear_keyframes_hold_outside_and_move_evenly_inside() {
        let a = ramp(Easing::Linear);
        assert_eq!(a.at(t(0)), 0.0);
        assert_eq!(a.at(t(1000)), 0.0);
        assert_eq!(a.at(t(1250)), 2.5);
        assert_eq!(a.at(t(1500)), 5.0);
        assert_eq!(a.at(t(2000)), 10.0);
        assert_eq!(a.at(t(5000)), 10.0);
    }

    #[test]
    fn hold_jumps_exactly_at_the_next_keyframe() {
        let a = ramp(Easing::Hold);
        assert_eq!(a.at(t(1999)), 0.0);
        assert_eq!(a.at(t(2000) - Time::TICK), 0.0);
        assert_eq!(a.at(t(2000)), 10.0);
    }

    #[test]
    fn bezier_matches_css_timing_functions() {
        // reference values worked out from the curve's own equation at given points
        for (easing, x1, y1, x2, y2) in [
            (Easing::EASE_IN_OUT, 0.42f64, 0.0f64, 0.58f64, 1.0f64),
            (Easing::EASE_IN, 0.42, 0.0, 1.0, 1.0),
            (Easing::EASE_OUT, 0.0, 0.0, 0.58, 1.0),
            (Easing::bezier(0.25, 0.1, 0.25, 1.0), 0.25, 0.1, 0.25, 1.0),
            // overshoots at both ends
            (
                Easing::bezier(0.68, -0.55, 0.27, 1.55),
                0.68,
                -0.55,
                0.27,
                1.55,
            ),
        ] {
            for i in 1..100 {
                let s = f64::from(i) / 100.0;
                let on = |a: f64, b: f64| {
                    3.0 * (1.0 - s).powi(2) * s * a + 3.0 * (1.0 - s) * s * s * b + s.powi(3)
                };
                let (x, y) = (on(x1, x2), on(y1, y2));
                let got = easing.progress(x);
                assert!((got - y).abs() < 1e-6, "{easing:?} at {x}: {got}, not {y}");
            }
            assert_eq!(easing.progress(0.0), 0.0);
            assert_eq!(easing.progress(1.0), 1.0);
        }
        assert!((Easing::EASE_IN_OUT.progress(0.5) - 0.5).abs() < 1e-6);
        // `ease` at a quarter of the way, as browsers give it
        let ease = Easing::bezier(0.25, 0.1, 0.25, 1.0);
        assert!((ease.progress(0.25) - 0.408_511).abs() < 1e-4);
    }

    #[test]
    fn extreme_handles_still_settle() {
        for easing in [
            Easing::bezier(1.0, 0.0, 0.0, 1.0),
            Easing::bezier(0.0, 1.0, 1.0, 0.0),
            Easing::bezier(0.0, 0.0, 0.0, 1.0),
            Easing::bezier(1.0, 0.0, 1.0, 1.0),
        ] {
            let mut last = 0.0;
            for i in 0..=1000 {
                let y = easing.progress(f64::from(i) / 1000.0);
                assert!(y.is_finite());
                // none of these overshoot, so progress only goes up
                assert!(y >= last - 1e-9, "{easing:?} went back at {i}");
                last = y;
            }
            assert_eq!(last, 1.0);
        }
        // straight handles are the same as no handles
        let straight = Easing::bezier(1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0);
        for i in 0..=10 {
            let x = f64::from(i) / 10.0;
            assert!((straight.progress(x) - x).abs() < 1e-6);
        }
    }

    #[test]
    fn keyframes_stay_sorted_and_unique() {
        let mut a = Animated::fixed(0.0f32);
        for ms in [500, 100, 300, 100] {
            a.set_key(Keyframe::new(t(ms), ms as f32, Easing::Linear));
        }
        let times: Vec<_> = a.keys.iter().map(|k| k.time).collect();
        assert_eq!(times, [t(100), t(300), t(500)]);
        assert!(a.check().is_ok());
        assert_eq!(a.key_at(t(300)).unwrap().value, 300.0);
        assert!(a.key_at(t(301)).is_none());
        a.keys.swap(0, 1);
        assert!(a.check().is_err());
    }

    #[test]
    fn removing_the_last_keyframe_keeps_its_value() {
        let mut a = ramp(Easing::Linear);
        assert!(a.remove_key(t(1234)).is_none());
        a.remove_key(t(1000));
        assert_eq!(a.at(t(0)), 10.0);
        a.remove_key(t(2000));
        assert!(!a.is_animated());
        assert_eq!(a.at(t(0)), 10.0);
    }

    #[test]
    fn shifting_moves_the_whole_curve_exactly() {
        let a = ramp(Easing::EASE_IN_OUT);
        let mut b = a.clone();
        b.shift(t(-1500));
        for ms in 900..2100 {
            assert_eq!(a.at(t(ms)).to_bits(), b.at(t(ms - 1500)).to_bits());
        }
    }

    #[test]
    fn curves_that_run_backwards_are_refused() {
        for bad in [
            Easing::bezier(-0.1, 0.0, 1.0, 1.0),
            Easing::bezier(0.0, 0.0, 1.1, 1.0),
            Easing::bezier(f32::NAN, 0.0, 1.0, 1.0),
            Easing::bezier(0.0, f32::INFINITY, 1.0, 1.0),
        ] {
            assert!(ramp(bad).check().is_err());
        }
    }

    #[test]
    fn every_kind_of_parameter_animates() {
        let half = |a: ParamValue, b: ParamValue| a.mix(&b, 0.5);
        assert_eq!(half(10.0.into(), 20.0.into()), 15.0.into());
        assert_eq!(half(1.into(), 4.into()), ParamValue::Int(3));
        assert_eq!(
            half([0.0, 10.0].into(), [4.0, 0.0].into()),
            [2.0, 5.0].into()
        );
        assert_eq!(
            half([0.0, 0.0, 0.0, 1.0].into(), [1.0, 0.5, 0.0, 0.0].into()),
            [0.5, 0.25, 0.0, 0.5].into()
        );
        assert_eq!(half([0.0; 9].into(), [2.0; 9].into()), [1.0; 9].into());
        let stops = |at: f32, c: f32| {
            ParamValue::Gradient(vec![GradientStop {
                offset: at,
                color: [c; 4],
            }])
        };
        assert_eq!(half(stops(0.0, 0.0), stops(1.0, 0.5)), stops(0.5, 0.25));
        // nothing lies between these, so they wait for the next keyframe
        assert_eq!(half(true.into(), false.into()), true.into());
        assert_eq!(half("screen".into(), "normal".into()), "screen".into());
        let two = ParamValue::Curve(vec![[0.0, 0.0], [1.0, 1.0]]);
        let three = ParamValue::Curve(vec![[0.0, 0.0], [0.5, 0.2], [1.0, 1.0]]);
        assert_eq!(half(two.clone(), three), two);
    }

    #[test]
    fn keyframes_are_stored_simply() {
        let a = ramp(Easing::EASE_IN_OUT);
        let json = serde_json::to_value(&a).unwrap();
        assert_eq!(json["keys"][0]["time"], 705_600_000);
        assert_eq!(json["keys"][0]["easing"]["type"], "bezier");
        assert_eq!(json["keys"][1]["easing"]["type"], "linear");
        assert_eq!(serde_json::from_value::<Animated<f32>>(json).unwrap(), a);
        let short: Animated<f32> = serde_json::from_str(r#"{"value":2.0}"#).unwrap();
        assert_eq!(short, Animated::fixed(2.0));
    }
}
