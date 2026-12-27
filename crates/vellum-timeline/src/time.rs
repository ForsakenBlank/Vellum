//! exact time. positions and lengths are never floats.
//!
//! a [`Time`] is a whole number of ticks, and there are [`TICKS_PER_SECOND`] ticks in a
//! second. that number is a multiple of every frame rate and sample rate a sequence can
//! have, the 1000/1001 rates included, so every frame edge and every sample lands on a
//! whole tick, and adding, subtracting and comparing never round. rates and speeds are
//! true fractions ([`Ratio`]).
//!
//! rounding only happens when something that is not on the grid meets it. the rules, used
//! everywhere:
//!
//! - **which frame shows at a time:** the one that started last ([`Rounding::Floor`]). a
//!   frame owns the time from its own start up to, not including, the next frame's start.
//! - **where an edit snaps to:** the nearest frame, and exactly half way goes to the later
//!   one ([`Rounding::Nearest`]).
//! - **how many whole frames fit in a length:** floor, so a clip never outgrows its source.
//! - **which samples belong to a range:** those whose instant lies in it, so from the ceil
//!   of the start up to the ceil of the end. ranges that touch share no sample and skip
//!   none, wherever the cut falls.
//! - **a position given by a rate** is always worked out from its index, never by adding
//!   up durations, so an odd rate is off by half a tick at most and never drifts.
//! - **floats** come in only from other programs (ffprobe's seconds) through
//!   [`Time::from_secs_f64`], rounded to the nearest tick, and go out only for display.

use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Neg, Range, Sub, SubAssign};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// ticks in a second: 2^9 x 3^2 x 5^5 x 7^2, the unit known as a "flick"
pub const TICKS_PER_SECOND: i64 = 705_600_000;

/// the furthest a position may be from zero, 100 days. well inside what a javascript
/// number holds exactly (147 days of ticks), and far from overflowing here.
pub const MAX_TIME: Time = Time(TICKS_PER_SECOND * 60 * 60 * 24 * 100);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TimeError {
    #[error("{0} is not a frame rate Vellum can use")]
    FrameRate(String),
    #[error("{0} is not a sample rate Vellum can use")]
    SampleRate(u32),
    #[error("{0} is not a valid fraction")]
    Ratio(String),
    #[error("\"{0}\" is not a timecode. Type it like 00:01:30:12.")]
    Timecode(String),
}

/// how to turn a time into a whole frame or sample
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    /// the last one at or before the time
    Floor,
    /// the closest one, the later of two that are equally close
    Nearest,
    /// the first one at or after the time
    Ceil,
}

/// a position or a length, in ticks. it can be negative: a difference, or a keyframe before
/// the start of its clip.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize, TS,
)]
#[serde(transparent)]
#[ts(export)]
pub struct Time(#[ts(type = "number")] i64);

impl Time {
    pub const ZERO: Time = Time(0);
    pub const TICK: Time = Time(1);

    pub const fn from_ticks(ticks: i64) -> Self {
        Self(ticks)
    }

    pub const fn from_secs(secs: i64) -> Self {
        Self(secs.saturating_mul(TICKS_PER_SECOND))
    }

    pub const fn from_millis(ms: i64) -> Self {
        Self(ms.saturating_mul(TICKS_PER_SECOND / 1000))
    }

    /// `count / per_second` seconds, for time stamps in another program's time base. exact
    /// when the time base divides the tick, otherwise the nearest tick.
    pub fn from_base(count: i64, per_second: u32) -> Self {
        Self(grid_time(count, i64::from(per_second.max(1)), 1))
    }

    /// seconds from another program, to the nearest tick. none if it is not a sensible time.
    pub fn from_secs_f64(secs: f64) -> Option<Self> {
        let ticks = (secs * TICKS_PER_SECOND as f64).round();
        (ticks.abs() <= MAX_TIME.0 as f64).then_some(Self(ticks as i64))
    }

    pub const fn ticks(self) -> i64 {
        self.0
    }

    /// for display and for programs that want seconds. never store it.
    pub fn as_secs_f64(self) -> f64 {
        self.0 as f64 / TICKS_PER_SECOND as f64
    }

    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    pub const fn is_negative(self) -> bool {
        self.0 < 0
    }

    pub const fn is_positive(self) -> bool {
        self.0 > 0
    }

    pub const fn abs(self) -> Self {
        Self(self.0.saturating_abs())
    }

    /// inside the range positions may have
    pub const fn in_bounds(self) -> bool {
        self.0 >= -MAX_TIME.0 && self.0 <= MAX_TIME.0
    }
}

// sums saturate, so a damaged file can never wrap a position round to the other side. the
// document's checks then refuse it for being out of bounds.
impl Add for Time {
    type Output = Time;
    fn add(self, other: Time) -> Time {
        Time(self.0.saturating_add(other.0))
    }
}

impl Sub for Time {
    type Output = Time;
    fn sub(self, other: Time) -> Time {
        Time(self.0.saturating_sub(other.0))
    }
}

impl Neg for Time {
    type Output = Time;
    fn neg(self) -> Time {
        Time(self.0.saturating_neg())
    }
}

impl AddAssign for Time {
    fn add_assign(&mut self, other: Time) {
        *self = *self + other;
    }
}

impl SubAssign for Time {
    fn sub_assign(&mut self, other: Time) {
        *self = *self - other;
    }
}

impl Sum for Time {
    fn sum<I: Iterator<Item = Time>>(iter: I) -> Time {
        iter.fold(Time::ZERO, Add::add)
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.3} s", self.as_secs_f64())
    }
}

/// a half open stretch of time: `start` is in it, `end` is not
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TimeRange {
    pub start: Time,
    pub duration: Time,
}

impl TimeRange {
    pub const fn new(start: Time, duration: Time) -> Self {
        Self { start, duration }
    }

    /// from `start` up to `end`, empty if they are the wrong way round
    pub fn between(start: Time, end: Time) -> Self {
        Self::new(start, (end - start).max(Time::ZERO))
    }

    pub fn end(self) -> Time {
        self.start + self.duration
    }

    pub fn is_empty(self) -> bool {
        !self.duration.is_positive()
    }

    pub fn contains(self, t: Time) -> bool {
        t >= self.start && t < self.end()
    }

    /// true if every part of `other` lies in this range
    pub fn covers(self, other: TimeRange) -> bool {
        other.start >= self.start && other.end() <= self.end()
    }

    /// true if they share any time. ranges that only touch do not.
    pub fn overlaps(self, other: TimeRange) -> bool {
        self.start < other.end()
            && other.start < self.end()
            && !self.is_empty()
            && !other.is_empty()
    }

    pub fn intersection(self, other: TimeRange) -> Option<TimeRange> {
        self.overlaps(other)
            .then(|| TimeRange::between(self.start.max(other.start), self.end().min(other.end())))
    }
}

fn gcd(a: i64, b: i64) -> i64 {
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    // only called with a positive b that fits, so the result fits too
    i64::try_from(a).unwrap_or(1)
}

/// the largest number a fraction may hold, so it survives a trip through javascript
const MAX_PART: i64 = 1 << 53;

#[derive(Deserialize)]
struct RawRatio {
    num: i64,
    den: i64,
}

/// an exact fraction in lowest terms, for speeds
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(try_from = "RawRatio")]
#[ts(export)]
pub struct Ratio {
    #[ts(type = "number")]
    num: i64,
    #[ts(type = "number")]
    den: i64,
}

impl Ratio {
    pub const ZERO: Ratio = Ratio { num: 0, den: 1 };
    pub const ONE: Ratio = Ratio { num: 1, den: 1 };

    pub fn new(num: i64, den: i64) -> Result<Self, TimeError> {
        if den <= 0 || den > MAX_PART || !(-MAX_PART..=MAX_PART).contains(&num) {
            return Err(TimeError::Ratio(format!("{num}/{den}")));
        }
        let g = gcd(num, den);
        Ok(Self {
            num: num / g,
            den: den / g,
        })
    }

    /// the speed that plays `source` in `played`
    pub fn of_times(source: Time, played: Time) -> Result<Self, TimeError> {
        Self::new(source.0, played.0)
    }

    pub const fn num(self) -> i64 {
        self.num
    }

    pub const fn den(self) -> i64 {
        self.den
    }

    pub const fn is_zero(self) -> bool {
        self.num == 0
    }

    pub fn as_f64(self) -> f64 {
        self.num as f64 / self.den as f64
    }

    /// `t` times this fraction. the exact answer may fall between two ticks, so the caller
    /// says which way to go.
    pub fn scale(self, t: Time, rounding: Rounding) -> Time {
        Time(divide(
            i128::from(t.0) * i128::from(self.num),
            i128::from(self.den),
            rounding,
        ))
    }

    /// `t` divided by this fraction. none for zero.
    pub fn unscale(self, t: Time, rounding: Rounding) -> Option<Time> {
        let (mut n, mut d) = (i128::from(t.0) * i128::from(self.den), i128::from(self.num));
        if d == 0 {
            return None;
        }
        if d < 0 {
            (n, d) = (-n, -d);
        }
        Some(Time(divide(n, d, rounding)))
    }
}

impl PartialOrd for Ratio {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Ratio {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (i128::from(self.num) * i128::from(other.den))
            .cmp(&(i128::from(other.num) * i128::from(self.den)))
    }
}

impl Default for Ratio {
    fn default() -> Self {
        Self::ONE
    }
}

impl TryFrom<RawRatio> for Ratio {
    type Error = TimeError;
    fn try_from(raw: RawRatio) -> Result<Self, TimeError> {
        Self::new(raw.num, raw.den)
    }
}

/// `n / d` as a whole number, for a positive `d`
fn divide(n: i128, d: i128, rounding: Rounding) -> i64 {
    let q = match rounding {
        Rounding::Floor => n.div_euclid(d),
        Rounding::Nearest => (2 * n + d).div_euclid(2 * d),
        Rounding::Ceil => -(-n).div_euclid(d),
    };
    i64::try_from(q).unwrap_or(if q < 0 { i64::MIN } else { i64::MAX })
}

/// when number `index` of something that comes `num / den` times a second starts
fn grid_time(index: i64, num: i64, den: i64) -> i64 {
    divide(
        i128::from(index) * i128::from(den) * i128::from(TICKS_PER_SECOND),
        i128::from(num),
        Rounding::Nearest,
    )
}

/// the inverse of [`grid_time`]
fn grid_index(t: i64, num: i64, den: i64, rounding: Rounding) -> i64 {
    let floor = {
        let n = divide(
            i128::from(t) * i128::from(num),
            i128::from(den) * i128::from(TICKS_PER_SECOND),
            Rounding::Floor,
        );
        // a rate that does not divide the tick starts some frames half a tick early
        if grid_time(n.saturating_add(1), num, den) <= t {
            n + 1
        } else {
            n
        }
    };
    let (here, next) = (
        grid_time(floor, num, den),
        grid_time(floor.saturating_add(1), num, den),
    );
    match rounding {
        Rounding::Floor => floor,
        Rounding::Ceil if here == t => floor,
        Rounding::Ceil => floor + 1,
        Rounding::Nearest if next.saturating_sub(t) <= t.saturating_sub(here) => floor + 1,
        Rounding::Nearest => floor,
    }
}

#[derive(Deserialize)]
struct RawRate {
    num: u32,
    den: u32,
}

/// frames a second as an exact fraction, eg 30000/1001 for what people call 29.97
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(try_from = "RawRate")]
#[ts(export)]
pub struct FrameRate {
    num: u32,
    den: u32,
}

impl TryFrom<RawRate> for FrameRate {
    type Error = TimeError;
    fn try_from(raw: RawRate) -> Result<Self, TimeError> {
        Self::new(raw.num, raw.den)
    }
}

impl FrameRate {
    pub const FPS_23_976: FrameRate = FrameRate::constant(24000, 1001);
    pub const FPS_24: FrameRate = FrameRate::constant(24, 1);
    pub const FPS_25: FrameRate = FrameRate::constant(25, 1);
    pub const FPS_29_97: FrameRate = FrameRate::constant(30000, 1001);
    pub const FPS_30: FrameRate = FrameRate::constant(30, 1);
    pub const FPS_47_952: FrameRate = FrameRate::constant(48000, 1001);
    pub const FPS_48: FrameRate = FrameRate::constant(48, 1);
    pub const FPS_50: FrameRate = FrameRate::constant(50, 1);
    pub const FPS_59_94: FrameRate = FrameRate::constant(60000, 1001);
    pub const FPS_60: FrameRate = FrameRate::constant(60, 1);
    pub const FPS_119_88: FrameRate = FrameRate::constant(120_000, 1001);
    pub const FPS_120: FrameRate = FrameRate::constant(120, 1);

    /// the rates sequences are usually made in, slowest first
    pub const STANDARD: [FrameRate; 16] = [
        FrameRate::constant(10, 1),
        FrameRate::constant(12, 1),
        FrameRate::constant(12_500, 1000),
        FrameRate::constant(15, 1),
        Self::FPS_23_976,
        Self::FPS_24,
        Self::FPS_25,
        Self::FPS_29_97,
        Self::FPS_30,
        Self::FPS_47_952,
        Self::FPS_48,
        Self::FPS_50,
        Self::FPS_59_94,
        Self::FPS_60,
        Self::FPS_119_88,
        Self::FPS_120,
    ];

    const fn constant(num: u32, den: u32) -> Self {
        // lowest terms, by the same steps as `gcd`, which cannot run in a const
        let (mut a, mut b) = (num, den);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Self {
            num: num / a,
            den: den / a,
        }
    }

    /// any rate from one frame in 1000 seconds up to 1000 a second
    pub fn new(num: u32, den: u32) -> Result<Self, TimeError> {
        let sensible = num > 0
            && den > 0
            && u64::from(num) <= u64::from(den) * 1000
            && u64::from(den) <= u64::from(num) * 1000;
        if !sensible {
            return Err(TimeError::FrameRate(format!("{num}/{den}")));
        }
        Ok(Self::constant(num, den))
    }

    /// a rate as other programs write it: `30000/1001`, `25` or `29.97`. decimals close to
    /// a standard rate mean that rate, so 23.98 and 23.976 are both 24000/1001.
    pub fn parse(text: &str) -> Result<Self, TimeError> {
        let bad = || TimeError::FrameRate(text.trim().to_owned());
        let rate = match text.trim().split_once('/') {
            Some((n, d)) => Self::new(
                n.trim().parse().map_err(|_| bad())?,
                d.trim().parse().map_err(|_| bad())?,
            )
            .map_err(|_| bad())?,
            None => {
                let v: f64 = text.trim().parse().map_err(|_| bad())?;
                if !(0.001..=1000.0).contains(&v) {
                    return Err(bad());
                }
                Self::new((v * 1000.0).round() as u32, 1000).map_err(|_| bad())?
            }
        };
        Ok(rate.tidied())
    }

    /// the standard rate this one is a rounded form of (2997/100 is 30000/1001), or itself.
    /// 24 and 23.976 are three times further apart than this forgives.
    fn tidied(self) -> Self {
        Self::STANDARD
            .into_iter()
            .find(|s| (s.as_f64() / self.as_f64() - 1.0).abs() < 3e-4)
            .unwrap_or(self)
    }

    /// the closest rate a sequence can have, for making one that fits a file
    pub fn nearest_exact(self) -> Self {
        if self.is_exact() {
            return self;
        }
        let off = |r: &FrameRate| (r.as_f64() / self.as_f64()).ln().abs();
        Self::STANDARD
            .into_iter()
            .min_by(|a, b| off(a).total_cmp(&off(b)))
            .unwrap_or(Self::FPS_30)
    }

    pub const fn num(self) -> u32 {
        self.num
    }

    pub const fn den(self) -> u32 {
        self.den
    }

    pub fn as_f64(self) -> f64 {
        f64::from(self.num) / f64::from(self.den)
    }

    fn parts(self) -> (i64, i64) {
        (i64::from(self.num), i64::from(self.den))
    }

    /// true if a frame lasts a whole number of ticks. sequences need that, so that every
    /// frame has the same length and moving a clip never changes how long it is.
    pub fn is_exact(self) -> bool {
        (i64::from(self.den) * TICKS_PER_SECOND) % i64::from(self.num) == 0
    }

    /// how long a frame lasts, to the nearest tick
    pub fn frame(self) -> Time {
        self.time_of(1)
    }

    /// when a frame starts
    pub fn time_of(self, frame: i64) -> Time {
        let (num, den) = self.parts();
        Time(grid_time(frame, num, den))
    }

    pub fn frame_at(self, t: Time, rounding: Rounding) -> i64 {
        let (num, den) = self.parts();
        grid_index(t.0, num, den, rounding)
    }

    /// the frame edge that `t` rounds to
    pub fn snap(self, t: Time, rounding: Rounding) -> Time {
        self.time_of(self.frame_at(t, rounding))
    }

    pub fn is_on_grid(self, t: Time) -> bool {
        self.snap(t, Rounding::Floor) == t
    }

    /// the frames that start inside a range
    pub fn frames_in(self, range: TimeRange) -> Range<i64> {
        self.frame_at(range.start, Rounding::Ceil)..self.frame_at(range.end(), Rounding::Ceil)
    }

    /// frames counted in a second of timecode: 30 for 29.97
    pub fn nominal(self) -> u32 {
        self.num.div_ceil(self.den)
    }

    /// drop frame timecode exists for 29.97 and its multiples
    pub fn has_drop_frame(self) -> bool {
        self.den == 1001 && self.num.is_multiple_of(30_000)
    }
}

impl fmt::Display for FrameRate {
    /// `25`, `29.97`, `23.976`
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = format!("{:.3}", self.as_f64());
        write!(f, "{}", text.trim_end_matches('0').trim_end_matches('.'))
    }
}

/// samples a second
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(try_from = "u32", into = "u32")]
#[ts(export)]
pub struct SampleRate(u32);

impl TryFrom<u32> for SampleRate {
    type Error = TimeError;
    fn try_from(hz: u32) -> Result<Self, TimeError> {
        Self::new(hz)
    }
}

impl From<SampleRate> for u32 {
    fn from(rate: SampleRate) -> u32 {
        rate.0
    }
}

impl SampleRate {
    pub const HZ_44100: SampleRate = SampleRate(44_100);
    pub const HZ_48000: SampleRate = SampleRate(48_000);
    pub const HZ_96000: SampleRate = SampleRate(96_000);

    pub fn new(hz: u32) -> Result<Self, TimeError> {
        if (1000..=1_000_000).contains(&hz) {
            Ok(Self(hz))
        } else {
            Err(TimeError::SampleRate(hz))
        }
    }

    pub const fn hz(self) -> u32 {
        self.0
    }

    /// true if a sample lasts a whole number of ticks, as every rate from 8 to 192 khz in
    /// common use does
    pub fn is_exact(self) -> bool {
        TICKS_PER_SECOND % i64::from(self.0) == 0
    }

    /// when a sample is taken
    pub fn time_of(self, sample: i64) -> Time {
        Time(grid_time(sample, i64::from(self.0), 1))
    }

    pub fn sample_at(self, t: Time, rounding: Rounding) -> i64 {
        grid_index(t.0, i64::from(self.0), 1, rounding)
    }

    /// the samples taken inside a range. ranges that touch share none and skip none.
    pub fn samples_in(self, range: TimeRange) -> Range<i64> {
        self.sample_at(range.start, Rounding::Ceil)..self.sample_at(range.end(), Rounding::Ceil)
    }
}
