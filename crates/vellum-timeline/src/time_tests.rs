//! tests for the time maths. a small seeded generator stands in for a property testing
//! crate, so failures repeat.

use crate::time::*;

/// splitmix64
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// a number from `low` up to, not including, `high`
    pub fn range(&mut self, low: i64, high: i64) -> i64 {
        low + (self.next() % (high - low) as u64) as i64
    }
}

const SAMPLE_RATES: [u32; 13] = [
    8000, 11_025, 12_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400,
    192_000,
];

/// rates that do not divide the tick, like screen recordings and old webcams report
fn odd_rates() -> [FrameRate; 5] {
    [(11, 1), (23, 1), (2983, 100), (1499, 100), (359, 12)]
        .map(|(n, d)| FrameRate::new(n, d).unwrap())
}

#[test]
fn standard_rates_and_sample_rates_are_exact() {
    for rate in FrameRate::STANDARD {
        assert!(rate.is_exact(), "{rate}");
        // n frames last exactly n times one frame, a day in
        let day = 86_400 * i64::from(rate.nominal());
        assert_eq!(rate.time_of(day).ticks(), rate.frame().ticks() * day);
    }
    for hz in [240, 144, 90, 75, 72, 20, 18, 8, 6, 5, 1] {
        assert!(FrameRate::new(hz, 1).unwrap().is_exact(), "{hz}");
    }
    assert!(FrameRate::new(240_000, 1001).unwrap().is_exact());
    for hz in SAMPLE_RATES {
        assert!(SampleRate::new(hz).unwrap().is_exact(), "{hz}");
    }
    for rate in odd_rates() {
        assert!(!rate.is_exact(), "{rate}");
    }
}

#[test]
fn frame_lengths_are_the_published_ones() {
    // the flick's own reference values
    for (rate, ticks) in [
        (FrameRate::FPS_24, 29_400_000),
        (FrameRate::FPS_25, 28_224_000),
        (FrameRate::FPS_30, 23_520_000),
        (FrameRate::FPS_60, 11_760_000),
        (FrameRate::FPS_23_976, 29_429_400),
        (FrameRate::FPS_29_97, 23_543_520),
        (FrameRate::FPS_59_94, 11_771_760),
    ] {
        assert_eq!(rate.frame().ticks(), ticks);
    }
    assert_eq!(SampleRate::HZ_44100.time_of(1).ticks(), 16_000);
    assert_eq!(SampleRate::HZ_48000.time_of(1).ticks(), 14_700);
}

#[test]
fn an_hour_of_ntsc_is_not_an_hour() {
    // 108000 frames of 29.97 last 3603.6 seconds
    let t = FrameRate::FPS_29_97.time_of(108_000);
    assert_eq!(t, Time::from_millis(3_603_600));
    // and 1001 frames at 30 take as long as 1000 at 29.97
    assert_eq!(
        FrameRate::FPS_30.time_of(1001),
        FrameRate::FPS_29_97.time_of(1000)
    );
}

#[test]
fn frames_and_samples_round_trip_at_every_rate() {
    let mut rng = Rng::new(1);
    let rates = FrameRate::STANDARD.into_iter().chain(odd_rates());
    for rate in rates {
        for i in 0..2000 {
            let n = if i < 100 {
                i - 50
            } else {
                rng.range(-20_000_000, 20_000_000)
            };
            let t = rate.time_of(n);
            for r in [Rounding::Floor, Rounding::Nearest, Rounding::Ceil] {
                assert_eq!(rate.frame_at(t, r), n, "{rate} frame {n} {r:?}");
            }
            // one tick either side belongs to the neighbours
            assert_eq!(rate.frame_at(t - Time::TICK, Rounding::Floor), n - 1);
            assert_eq!(rate.frame_at(t - Time::TICK, Rounding::Nearest), n);
            assert_eq!(rate.frame_at(t + Time::TICK, Rounding::Ceil), n + 1);
            assert_eq!(rate.frame_at(t + Time::TICK, Rounding::Floor), n);
        }
    }
    for hz in SAMPLE_RATES.into_iter().chain([384_000, 47_999]) {
        let rate = SampleRate::new(hz).unwrap();
        for _ in 0..2000 {
            let n = rng.range(-10_000_000_000, 10_000_000_000);
            let t = rate.time_of(n);
            assert_eq!(rate.sample_at(t, Rounding::Floor), n);
            assert_eq!(rate.sample_at(t, Rounding::Ceil), n);
            assert_eq!(rate.sample_at(t - Time::TICK, Rounding::Floor), n - 1);
        }
    }
}

#[test]
fn odd_rates_never_drift() {
    // a day in, the frame is where the exact fraction says, to half a tick
    for rate in odd_rates() {
        let n = 86_400 * 24 + 7;
        let exact = i128::from(n) * i128::from(rate.den()) * i128::from(TICKS_PER_SECOND);
        let got = i128::from(rate.time_of(n).ticks()) * i128::from(rate.num());
        assert!((exact - got).abs() * 2 <= i128::from(rate.num()), "{rate}");
    }
}

#[test]
fn half_way_goes_to_the_later_frame() {
    let rate = FrameRate::FPS_25;
    let half = Time::from_ticks(rate.frame().ticks() / 2);
    assert_eq!(rate.frame_at(half, Rounding::Nearest), 1);
    assert_eq!(rate.frame_at(half - Time::TICK, Rounding::Nearest), 0);
    // the same direction before zero
    assert_eq!(rate.frame_at(-half, Rounding::Nearest), 0);
    assert_eq!(rate.frame_at(-half - Time::TICK, Rounding::Nearest), -1);
    assert_eq!(rate.snap(half, Rounding::Floor), Time::ZERO);
    assert!(rate.is_on_grid(rate.frame()));
    assert!(!rate.is_on_grid(half));
}

/// cuts at frame edges share out every sample exactly once, though at 29.97 a frame is
/// 1601.6 samples long
#[test]
fn cuts_never_share_or_skip_a_sample() {
    let mut rng = Rng::new(2);
    for fps in FrameRate::STANDARD {
        for hz in SAMPLE_RATES {
            let rate = SampleRate::new(hz).unwrap();
            let (mut frame, mut next) = (0, 0);
            for _ in 0..50 {
                let to = frame + rng.range(1, 200);
                let range = TimeRange::between(fps.time_of(frame), fps.time_of(to));
                let samples = rate.samples_in(range);
                assert_eq!(samples.start, next);
                for s in [samples.start, samples.end - 1] {
                    assert!(range.contains(rate.time_of(s)));
                }
                (frame, next) = (to, samples.end);
            }
            let whole = rate.samples_in(TimeRange::between(Time::ZERO, fps.time_of(frame)));
            assert_eq!(whole, 0..next);
        }
    }
    // the classic pattern: 8008 samples for every five frames
    let lengths: Vec<i64> = (0..5)
        .map(|n| {
            let r = FrameRate::FPS_29_97;
            let s = SampleRate::HZ_48000.samples_in(TimeRange::new(r.time_of(n), r.frame()));
            s.end - s.start
        })
        .collect();
    assert_eq!(lengths, [1602, 1602, 1601, 1602, 1601]);
}

#[test]
fn frames_between_rates_follow_the_floor_rule() {
    // 24 fps shown at 30: the usual 2:1:1:1 pattern
    let shown: Vec<i64> = (0..10)
        .map(|n| FrameRate::FPS_24.frame_at(FrameRate::FPS_30.time_of(n), Rounding::Floor))
        .collect();
    assert_eq!(shown, [0, 0, 1, 2, 3, 4, 4, 5, 6, 7]);
    assert_eq!(
        FrameRate::FPS_24.frames_in(TimeRange::new(Time::ZERO, Time::from_secs(2))),
        0..48
    );
}

#[test]
fn rates_are_read_the_way_other_programs_write_them() {
    let parse = |s: &str| FrameRate::parse(s).unwrap();
    assert_eq!(parse("30000/1001"), FrameRate::FPS_29_97);
    assert_eq!(parse("2997/100"), FrameRate::FPS_29_97);
    assert_eq!(parse("29.97"), FrameRate::FPS_29_97);
    assert_eq!(parse("23.98"), FrameRate::FPS_23_976);
    assert_eq!(parse("23.976"), FrameRate::FPS_23_976);
    assert_eq!(parse("24"), FrameRate::FPS_24);
    assert_eq!(parse("24000/1000"), FrameRate::FPS_24);
    assert_eq!(parse("60/1"), FrameRate::FPS_60);
    assert_eq!(parse("59.94"), FrameRate::FPS_59_94);
    assert_eq!(parse("12.5"), FrameRate::new(25, 2).unwrap());
    assert_eq!(parse("29.83"), FrameRate::new(2983, 100).unwrap());
    for text in [
        "0/0", "30/0", "0", "-25", "abc", "", "1/2/3", "90000/1", "NaN", "inf",
    ] {
        assert!(FrameRate::parse(text).is_err(), "{text:?} was accepted");
    }
    assert_eq!(FrameRate::FPS_23_976.to_string(), "23.976");
    assert_eq!(FrameRate::FPS_29_97.to_string(), "29.97");
    assert_eq!(FrameRate::FPS_30.to_string(), "30");
}

#[test]
fn a_sequence_gets_the_nearest_rate_it_can_have() {
    let near = |n, d| FrameRate::new(n, d).unwrap().nearest_exact();
    assert_eq!(near(2983, 100), FrameRate::FPS_29_97);
    assert_eq!(near(1499, 100), FrameRate::new(15, 1).unwrap());
    assert_eq!(near(59, 1), FrameRate::FPS_59_94);
    // already fine, though not on the usual list
    assert_eq!(near(144, 1), FrameRate::new(144, 1).unwrap());
}

#[test]
fn ratios_are_kept_in_lowest_terms_and_compare_exactly() {
    let r = |n, d| Ratio::new(n, d).unwrap();
    assert_eq!(r(150, 100), r(3, 2));
    assert_eq!((r(150, 100).num(), r(150, 100).den()), (3, 2));
    assert_eq!(r(0, 7), Ratio::ZERO);
    assert!(r(1, 3) < r(334, 1000));
    assert!(r(-1, 2) < Ratio::ZERO);
    assert!(Ratio::new(1, 0).is_err());
    assert!(Ratio::new(1, -2).is_err());
    assert!(Ratio::new(i64::MAX, 1).is_err());
}

#[test]
fn scaling_rounds_only_as_told() {
    let r = Ratio::new(1, 3).unwrap();
    let t = Time::from_ticks(100);
    assert_eq!(r.scale(t, Rounding::Floor).ticks(), 33);
    assert_eq!(r.scale(t, Rounding::Nearest).ticks(), 33);
    assert_eq!(r.scale(t, Rounding::Ceil).ticks(), 34);
    assert_eq!(r.scale(-t, Rounding::Floor).ticks(), -34);
    assert_eq!(r.scale(-t, Rounding::Ceil).ticks(), -33);
    assert_eq!(r.unscale(t, Rounding::Floor), Some(Time::from_ticks(300)));
    assert_eq!(Ratio::ZERO.unscale(t, Rounding::Floor), None);
    // days at an awkward speed do not overflow
    let odd = Ratio::new(9_007_199_254_740_991, 9_007_199_254_740_881).unwrap();
    assert!(odd.scale(MAX_TIME, Rounding::Floor) >= MAX_TIME);
}

#[test]
fn seconds_from_other_programs_land_on_the_right_frame() {
    // ffprobe prints six decimals, which is not enough for 29.97. nearest still finds it.
    for n in [1, 2, 299, 107_892] {
        let exact = FrameRate::FPS_29_97.time_of(n);
        let printed: f64 = format!("{:.6}", exact.as_secs_f64()).parse().unwrap();
        let t = Time::from_secs_f64(printed).unwrap();
        assert_eq!(FrameRate::FPS_29_97.frame_at(t, Rounding::Nearest), n);
        assert!((t - exact).abs() < Time::from_ticks(1000));
    }
    assert_eq!(Time::from_secs_f64(f64::NAN), None);
    assert_eq!(Time::from_secs_f64(f64::INFINITY), None);
    assert_eq!(Time::from_secs_f64(1e12), None);
    // time stamps in the bases containers use
    assert_eq!(Time::from_base(3003, 90_000), FrameRate::FPS_29_97.frame());
    assert_eq!(Time::from_base(1500, 1000), Time::from_millis(1500));
}

#[test]
fn sums_saturate_rather_than_wrap() {
    let far = Time::from_ticks(i64::MAX);
    assert_eq!(far + Time::TICK, far);
    assert!(!(far + Time::TICK).in_bounds());
    assert!((Time::from_ticks(i64::MIN) - Time::TICK).is_negative());
    assert!(MAX_TIME.in_bounds());
    // everything in bounds is a whole number in javascript
    assert!(MAX_TIME.ticks() < 1 << 53);
}

#[test]
fn ranges_are_half_open() {
    let r = |a, b| TimeRange::between(Time::from_ticks(a), Time::from_ticks(b));
    assert!(r(0, 10).contains(Time::ZERO));
    assert!(!r(0, 10).contains(Time::from_ticks(10)));
    assert!(!r(0, 10).overlaps(r(10, 20)));
    assert!(r(0, 10).overlaps(r(9, 20)));
    assert!(!r(5, 5).overlaps(r(0, 10)));
    assert_eq!(r(0, 10).intersection(r(5, 20)), Some(r(5, 10)));
    assert_eq!(r(0, 10).intersection(r(10, 20)), None);
    assert!(r(0, 10).covers(r(0, 10)));
    assert!(!r(0, 10).covers(r(0, 11)));
    assert!(r(10, 0).is_empty());
}

#[test]
fn time_and_rates_are_stored_simply_and_bad_ones_refused() {
    let json = |v: &dyn erased::Json| v.json();
    assert_eq!(json(&Time::from_secs(1)), "705600000");
    assert_eq!(json(&FrameRate::FPS_29_97), r#"{"num":30000,"den":1001}"#);
    assert_eq!(json(&SampleRate::HZ_48000), "48000");
    assert_eq!(json(&Ratio::ONE), r#"{"num":1,"den":1}"#);
    let rate: FrameRate = serde_json::from_str(r#"{"num":60,"den":2}"#).unwrap();
    assert_eq!(rate, FrameRate::FPS_30);
    assert!(serde_json::from_str::<FrameRate>(r#"{"num":30,"den":0}"#).is_err());
    assert!(serde_json::from_str::<SampleRate>("0").is_err());
    assert!(serde_json::from_str::<Ratio>(r#"{"num":1,"den":0}"#).is_err());
    // a position with a fraction of a tick is not a position
    assert!(serde_json::from_str::<Time>("1.5").is_err());
}

/// lets one closure take any serialisable value
mod erased {
    pub trait Json {
        fn json(&self) -> String;
    }
    impl<T: serde::Serialize> Json for T {
        fn json(&self) -> String {
            serde_json::to_string(self).unwrap()
        }
    }
}
