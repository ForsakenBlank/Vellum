//! a clip's own clock: which moment of its source it shows, checked against the exact
//! fractions, a tick either side of every source frame edge.
#![allow(clippy::unwrap_used)] // a failure while setting up is a failed test

use vellum_timeline::*;

fn clip(origin: i64, num: i64, den: i64, reverse: bool) -> Clip {
    Clip {
        id: ClipId(1),
        name: "clip".into(),
        start: Time::ZERO,
        duration: Time::from_secs(10),
        head: Time::ZERO,
        source: ClipSource::Adjustment,
        origin: Time::from_ticks(origin),
        speed: Speed {
            rate: Ratio::new(num, den).unwrap(),
            reverse,
        },
        enabled: true,
        link: None,
        params: Default::default(),
        effects: Vec::new(),
    }
}

const SPEEDS: [(i64, i64); 9] = [
    (1, 1),
    (1, 3),
    (2, 3),
    (7, 3),
    (137, 100),
    (999, 1000),
    (24_000, 25_025),
    (1, 1000),
    (100, 1),
];

#[test]
fn the_source_frame_is_the_exact_one_at_any_speed() {
    let mut tried = 0;
    for rate in [
        FrameRate::FPS_23_976,
        FrameRate::FPS_29_97,
        FrameRate::FPS_60,
    ] {
        let frame = i128::from(rate.frame().ticks());
        for (num, den) in SPEEDS {
            for origin in [0, 1, 12_345_678_901] {
                for reverse in [false, true] {
                    let c = clip(origin, num, den, reverse);
                    let (n, d) = (i128::from(num), i128::from(den));
                    for edge in (-40..40).map(|m| m * 7 * frame) {
                        // the content times around the one that lands on this edge
                        let way = if reverse { -1 } else { 1 };
                        let near = way * (edge - i128::from(origin)) * d / n;
                        for u in near - 3..=near + 3 {
                            // the exact position, times `d`
                            let at = i128::from(origin) * d + way * u * n;
                            // backwards, the moment belongs to the frame that ends there
                            let exact = if reverse {
                                -(-at).div_euclid(d * frame) - 1
                            } else {
                                at.div_euclid(d * frame)
                            };
                            let u = Time::from_ticks(i64::try_from(u).unwrap());
                            let got = rate.frame_at(c.source_time(u), Rounding::Floor);
                            assert_eq!(i128::from(got), exact, "{num}/{den} {reverse} at {u:?}");
                            tried += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(tried > 80_000);
}

#[test]
fn the_part_used_is_rounded_outwards() {
    let t = Time::from_ticks;
    let span = |c: &Clip, a, b| {
        let r = c.source_span(t(a), t(b));
        (r.start.ticks(), r.end().ticks())
    };
    let forward = clip(100, 1, 3, false);
    assert_eq!(span(&forward, 1, 2), (100, 101));
    assert_eq!(span(&forward, 3, 6), (101, 102));
    let back = clip(100, 1, 3, true);
    assert_eq!(span(&back, 1, 2), (99, 100));
    assert_eq!(span(&back, 3, 6), (98, 99));
    // a freeze frame uses the one moment it shows
    assert_eq!(span(&clip(100, 0, 1, false), 0, 9000), (100, 101));
}

#[test]
fn limits_are_as_far_as_the_source_goes_and_no_further() {
    let source = TimeRange::new(Time::ZERO, Time::from_ticks(1000));
    for (num, den) in SPEEDS {
        for reverse in [false, true] {
            let c = clip(400, num, den, reverse);
            let limits = c.content_limits(Some(source));
            assert!(source.covers(c.source_span(limits.start, limits.end())));
            let wider = [
                (limits.start - Time::TICK, limits.end()),
                (limits.start, limits.end() + Time::TICK),
            ];
            for (a, b) in wider {
                assert!(!source.covers(c.source_span(a, b)), "{num}/{den} {reverse}");
            }
        }
    }
    let endless = clip(400, 1, 1, false).content_limits(None);
    assert!(endless.duration > Time::from_secs(1_000_000));
}
