//! the rules every project keeps: each one is really checked, and no run of edits, however
//! odd, can break one.
#![allow(clippy::unwrap_used)] // a failure while setting up is a failed test

mod support;

use std::sync::Arc;

use serde_json::{Value, json};
use support::{Bench, file, frames};
use vellum_core::history::NodeId;
use vellum_timeline::*;

/// two shots that touch with a transition between them, their sound, and a second sequence
fn sample() -> Project {
    let mut b = Bench::new();
    let (one, _) = b.shot_with_sound(0, 50, 100);
    let (two, _) = b.shot_with_sound(100, 50, 100);
    b.ok(
        "transition.add",
        json!({ "kind": "transition.dissolve", "from": one, "to": two, "before": frames(10), "after": frames(10) }),
    );
    b.ok(
        "effect.add",
        json!({ "clips": [one], "kind": "effect.gaussian_blur" }),
    );
    let owner = json!({ "type": "clip", "clip": one });
    for t in [0, 50] {
        b.ok(
            "keyframe.set",
            json!({ "owner": owner, "param": "opacity", "time": frames(t) }),
        );
    }
    let seq = b.seq().id;
    b.ok("marker.add", json!({ "sequence": seq, "time": frames(5) }));
    b.ok("marker.add", json!({ "sequence": seq, "time": frames(9) }));
    b.ok("sequence.add", json!({}));
    b.project
}

fn sequence(p: &mut Project) -> &mut Sequence {
    Arc::make_mut(&mut p.sequences[0])
}

fn track(p: &mut Project) -> &mut Track {
    Arc::make_mut(&mut sequence(p).video[0])
}

fn clip(p: &mut Project, i: usize) -> &mut Clip {
    Arc::make_mut(&mut track(p).clips[i])
}

fn sound(p: &mut Project) -> &mut Clip {
    Arc::make_mut(&mut Arc::make_mut(&mut sequence(p).audio[0]).clips[0])
}

#[test]
fn every_broken_rule_is_caught() {
    type Break = fn(&mut Project);
    let cases: &[(&str, Break)] = &[
        ("overlaps", |p| clip(p, 0).duration = frames(101)),
        ("overlaps", |p| track(p).clips.swap(0, 1)),
        ("before the beginning", |p| clip(p, 0).start = frames(-1)),
        ("has no length", |p| clip(p, 0).duration = Time::ZERO),
        ("has no length", |p| clip(p, 1).duration = frames(-5)),
        ("too far away", |p| {
            clip(p, 1).start = Time::from_ticks(i64::MAX)
        }),
        ("not on a frame edge", |p| clip(p, 0).start += Time::TICK),
        ("not on a frame edge", |p| clip(p, 1).duration -= Time::TICK),
        // one tick outside either end of the source
        ("more than its source has", |p| {
            sound(p).origin = -Time::TICK
        }),
        ("more than its source has", |p| {
            sound(p).origin = frames(200) + Time::TICK
        }),
        ("more than its source has", |p| {
            clip(p, 1).origin = frames(201)
        }),
        ("more than its source has", |p| {
            let c = clip(p, 1);
            c.speed.reverse = true;
            c.origin = frames(99);
        }),
        ("speed", |p| {
            clip(p, 0).speed.rate = Ratio::new(-1, 1).unwrap()
        }),
        ("speed", |p| {
            clip(p, 0).speed.rate = Ratio::new(1000, 1).unwrap()
        }),
        ("not in the project", |p| p.media.clear()),
        ("not in the project", |p| {
            clip(p, 0).source = ClipSource::Sequence {
                sequence: SequenceId(999),
            }
        }),
        ("has no picture", |p| {
            let song = p.media[2].id;
            clip(p, 0).source = ClipSource::Media {
                media: song,
                stream: 0,
            };
        }),
        ("has no such sound", |p| {
            let shot = p.media[0].id;
            sound(p).source = ClipSource::Media {
                media: shot,
                stream: 1,
            };
        }),
        ("only work on video tracks", |p| {
            sound(p).source = ClipSource::Adjustment
        }),
        ("inside itself", |p| {
            let id = p.sequences[0].id;
            clip(p, 0).source = ClipSource::Sequence { sequence: id };
        }),
        ("used twice", |p| clip(p, 1).id = clip(p, 0).id),
        ("used twice", |p| {
            track(p).transitions[0].id = TransitionId(1)
        }),
        ("never given out", |p| p.next_id = 5),
        ("wrong kind", |p| track(p).kind = TrackKind::Audio),
        ("reaches past its clip", |p| {
            track(p).transitions[0].from = None
        }),
        ("do not touch", |p| {
            track(p).transitions[0].to = Some(ClipId(999))
        }),
        ("needs more than their sources have", |p| {
            track(p).transitions[0].before = frames(51);
        }),
        ("not on a frame edge", |p| {
            track(p).transitions[0].after += Time::TICK
        }),
        ("has no length", |p| {
            let t = &mut track(p).transitions[0];
            (t.before, t.after) = (Time::ZERO, Time::ZERO);
        }),
        ("out of order", |p| sequence(p).markers.swap(0, 1)),
        ("out of range", |p| {
            sequence(p).markers[0].time = -Time::TICK
        }),
        ("out of order", |p| {
            clip(p, 0)
                .params
                .get_mut("opacity")
                .unwrap()
                .keys
                .swap(0, 1);
        }),
        ("runs backwards", |p| {
            clip(p, 0).params.get_mut("opacity").unwrap().keys[0].easing =
                Easing::bezier(1.5, 0.0, 1.0, 1.0);
        }),
        ("Each side must be", |p| sequence(p).settings.width = 0),
        ("frames a second", |p| {
            sequence(p).settings.frame_rate = FrameRate::new(23, 1).unwrap();
        }),
        ("no length", |p| {
            let shot = Arc::make_mut(&mut p.media[2]);
            shot.file.duration = None;
        }),
        ("cannot use", |p| {
            Arc::make_mut(&mut p.media[0]).file.duration = Some(Time::ZERO);
        }),
    ];
    let good = sample();
    assert_eq!(good.check(), Ok(()));
    for (i, (what, breaks)) in cases.iter().enumerate() {
        let mut p = good.clone();
        breaks(&mut p);
        match p.check() {
            Ok(()) => panic!("case {i} ({what}) was not caught"),
            Err(err) => {
                assert!(
                    err.contains(what),
                    "case {i}: \"{err}\" does not say \"{what}\""
                );
            }
        }
    }
}

#[test]
fn two_transitions_on_one_clip_may_not_overlap() {
    let mut p = sample();
    let first = track(&mut p).clips[0].id;
    let id = TransitionId(p.next_id);
    p.next_id += 1;
    let fade = |after| Transition {
        id,
        kind: "transition.dip".into(),
        from: None,
        to: Some(first),
        before: Time::ZERO,
        after,
        params: Default::default(),
    };
    track(&mut p).transitions.insert(0, fade(frames(90)));
    assert_eq!(p.check(), Ok(()));
    track(&mut p).transitions[0] = fade(frames(91));
    assert!(p.check().unwrap_err().contains("overlap"));
}

/// splitmix64, so a failure can be run again from its seed
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    fn pick<T: Clone>(&mut self, from: &[T]) -> Option<T> {
        (!from.is_empty()).then(|| from[self.below(from.len() as u64) as usize].clone())
    }
}

/// some time around the busy part of the sequence, usually on a frame, often on a cut
fn moment(rng: &mut Rng, p: &Project) -> Time {
    let cuts: Vec<Time> = p
        .clips()
        .flat_map(|f| [f.clip.start, f.clip.end()])
        .collect();
    match rng.below(4) {
        0 => rng.pick(&cuts).unwrap_or_default(),
        1 => Time::from_ticks((rng.next() % 9_000_000_000) as i64),
        _ => frames(rng.below(400) as i64),
    }
}

/// any command at all, with parameters that are often sensible and sometimes not
fn anything(rng: &mut Rng, p: &Project) -> (&'static str, Value) {
    // mostly from one sequence, since clips of two are never edited together
    let home = rng.pick(&p.sequences).map(|s| s.id);
    let mixed = rng.chance(5);
    let clips: Vec<ClipId> = p
        .clips()
        .filter(|f| mixed || Some(f.sequence.id) == home)
        .map(|f| f.clip.id)
        .collect();
    let tracks: Vec<TrackId> = p
        .sequences
        .iter()
        .flat_map(|s| s.tracks())
        .map(|t| t.id)
        .collect();
    let sequences: Vec<SequenceId> = p.sequences.iter().map(|s| s.id).collect();
    let some: Vec<ClipId> = (0..=rng.below(3))
        .filter_map(|_| rng.pick(&clips))
        .collect();
    let alone = rng.chance(30);
    let rate = json!({ "num": rng.below(500), "den": 1 + rng.below(300) });
    let signed = |rng: &mut Rng, t: Time| if rng.chance(50) { -t } else { t };
    match rng.below(20) {
        0..=4 => {
            let source = match rng.below(6) {
                0 => json!({ "type": "adjustment" }),
                1 => json!({ "type": "sequence", "sequence": rng.pick(&sequences) }),
                _ => json!({ "type": "media", "media": rng.pick(&p.media).map(|m| m.id) }),
            };
            let clip = |rng: &mut Rng, start: Time, source: &Value| {
                let mut c = json!({
                    "track": rng.pick(&tracks), "start": start, "source": source,
                    "sourceIn": Time::from_ticks((rng.next() % 5_000_000_000) as i64),
                    "speed": { "rate": rate.clone(), "reverse": rng.chance(30) },
                });
                if rng.chance(80) {
                    c["duration"] = json!(moment(rng, p));
                }
                c
            };
            let start = moment(rng, p);
            let list: Vec<Value> = (0..=rng.below(2))
                .map(|_| clip(rng, start, &source))
                .collect();
            (
                "clip.add",
                json!({ "clips": list, "linked": rng.chance(70) }),
            )
        }
        5..=7 => {
            let by = moment(rng, p);
            let by = signed(rng, by);
            (
                "clip.move",
                json!({ "clips": some, "by": by, "alone": alone,
                        "videoTracks": rng.below(3) as i64 - 1, "audioTracks": rng.below(3) as i64 - 1 }),
            )
        }
        8..=10 => {
            let edge = if rng.chance(50) { "start" } else { "end" };
            (
                "clip.trim",
                json!({ "clip": some.first(), "edge": edge, "to": moment(rng, p), "alone": alone }),
            )
        }
        11 | 12 => (
            "clip.split",
            json!({ "clips": clips, "at": moment(rng, p), "alone": alone }),
        ),
        13 => (
            "clip.set_speed",
            json!({ "clips": some, "rate": rate, "reverse": rng.chance(40), "alone": alone }),
        ),
        14 => ("clip.remove", json!({ "clips": some, "alone": alone })),
        15 => {
            // the two sides of a cut, or a fade
            let pairs: Vec<(ClipId, ClipId)> = p
                .sequences
                .iter()
                .flat_map(|s| s.tracks())
                .flat_map(|t| t.clips.windows(2))
                .filter(|w| w[0].end() == w[1].start)
                .map(|w| (w[0].id, w[1].id))
                .collect();
            let (from, to) = match rng.pick(&pairs) {
                Some((a, b)) => (Some(a), Some(b)),
                None => (some.first().copied(), None),
            };
            let (before, after) = (frames(rng.below(40) as i64), frames(rng.below(40) as i64));
            (
                "transition.add",
                json!({ "kind": "transition.x", "from": from, "to": to, "before": before, "after": after }),
            )
        }
        16 => {
            let owner = json!({ "type": "clip", "clip": some.first() });
            let time = moment(rng, p);
            (
                "keyframe.set",
                json!({ "owner": owner, "param": "opacity", "time": signed(rng, time) }),
            )
        }
        17 => ("effect.add", json!({ "clips": some, "kind": "plugin.any" })),
        18 => match rng.below(4) {
            0 => (
                "track.add",
                json!({ "sequence": rng.pick(&sequences), "kind": "video" }),
            ),
            1 => (
                "track.remove",
                json!({ "tracks": rng.pick(&tracks) .into_iter().collect::<Vec<_>>() }),
            ),
            2 => (
                "track.set",
                json!({ "track": rng.pick(&tracks), "locked": rng.chance(30) }),
            ),
            _ => ("clip.link", json!({ "clips": some })),
        },
        _ => ("clip.nest", json!({ "clips": some })),
    }
}

/// the two rules that matter most, worked out again from scratch with whole numbers only
fn overlaps_or_overruns(p: &Project) -> Option<String> {
    for s in &p.sequences {
        for t in s.tracks() {
            let mut ranges: Vec<(i128, i128)> = Vec::new();
            for c in &t.clips {
                let (start, len) = (i128::from(c.start.ticks()), i128::from(c.duration.ticks()));
                if ranges.iter().any(|(a, b)| start < *b && *a < start + len)
                    || len <= 0
                    || start < 0
                {
                    return Some(format!("{} overlaps or is empty", c.id.0));
                }
                ranges.push((start, start + len));
                let ClipSource::Media { media, .. } = c.source else {
                    continue;
                };
                let Some(length) = p.media(media)?.file.duration else {
                    continue;
                };
                // origin + head x rate and origin + tail x rate, times the denominator
                let (num, den) = (
                    i128::from(c.speed.rate.num()),
                    i128::from(c.speed.rate.den()),
                );
                let sign = if c.speed.reverse { -1 } else { 1 };
                let at = |t: Time| {
                    i128::from(c.origin.ticks()) * den + sign * i128::from(t.ticks()) * num
                };
                for edge in [at(c.head), at(c.tail())] {
                    if edge < 0 || edge > i128::from(length.ticks()) * den {
                        return Some(format!("{} reads outside its source", c.id.0));
                    }
                }
            }
        }
    }
    None
}

#[test]
fn no_run_of_edits_breaks_a_rule_and_undo_goes_all_the_way_back() {
    let (mut done, mut refused) = (0, 0);
    let mut kinds = std::collections::BTreeMap::new();
    for seed in 0..60 {
        let mut rng = Rng(seed);
        let mut b = Bench::new();
        // a length that is on no grid at all
        let odd = file("/m/odd.mp4", Some(Time::from_ticks(3_456_789_011)), true, 2);
        b.ok("media.add", json!({ "files": [odd] }));
        b.history.seal();
        let mut states: Vec<(NodeId, Project)> = vec![(b.history.current(), b.project.clone())];
        for step in 0..150 {
            let (kind, params) = anything(&mut rng, &b.project);
            // an id that could not be picked shows up as null, which is not a command
            if kind != "transition.add" && params.to_string().contains(":null") {
                continue;
            }
            let before = b.project.clone();
            let result = b.run(kind, params.clone());
            b.history.seal();
            let what = format!("seed {seed}, step {step}: {kind} {params}");
            assert_eq!(b.project.check(), Ok(()), "{what}");
            assert_eq!(overlaps_or_overruns(&b.project), None, "{what}");
            match result {
                Ok(_) => {
                    done += 1;
                    *kinds.entry(kind).or_insert(0) += 1;
                    states.push((b.history.current(), b.project.clone()));
                }
                Err(err) => {
                    refused += 1;
                    assert_eq!(b.project, before, "{what}: {err}");
                    // a refusal has to come from the edit itself, in words for people. the
                    // check is only there to catch mistakes.
                    let slip = [
                        "overlaps",
                        "frame edge",
                        "used twice",
                        "never given out",
                        "needs more",
                    ];
                    assert!(!slip.iter().any(|s| err.contains(s)), "{what}: {err}");
                }
            }
        }
        // back to the start one step at a time, forward again, and a few jumps
        for (_, state) in states.iter().rev().skip(1) {
            assert!(b.undo());
            assert_eq!(&b.project, state);
        }
        for (_, state) in &states[1..] {
            assert!(b.redo());
            assert_eq!(&b.project, state);
        }
        for _ in 0..5 {
            let (node, state) = rng.pick(&states).unwrap();
            b.history.checkout(node, &mut b.project).unwrap();
            assert_eq!(b.project, state);
        }
    }
    // the run is only worth something if most edits really happened
    assert!(done > 2000, "{done} done, {refused} refused");
    assert!(
        kinds.len() > 13 && kinds.values().all(|n| *n > 20),
        "{kinds:?}"
    );
    println!("{done} done, {refused} refused, {kinds:?}");
}

#[test]
fn a_big_project_stays_quick() {
    let mut b = Bench::new();
    let (track, media) = (b.v(0).id, b.media(1));
    let clips: Vec<Value> = (0..5000)
        .map(|i| {
            json!({ "track": track, "start": frames(i * 10), "duration": frames(10),
                    "source": { "type": "media", "media": media } })
        })
        .collect();
    b.ok("clip.add", json!({ "clips": clips }));
    let id = b.v(0).clips[2500].id;
    let snapshot = b.project.clone();
    let started = std::time::Instant::now();
    for i in 0..20 {
        let to = frames(25_000 + i % 9);
        b.ok(
            "clip.trim",
            json!({ "clip": id, "edge": "start", "to": to }),
        );
    }
    // debug builds are slow and so are busy machines: this only catches a wrong turn, like
    // copying every clip or looking through all of them for each one
    assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
    // everything that did not change is still shared
    let shared = snapshot.sequences[0].video[0]
        .clips
        .iter()
        .zip(&b.v(0).clips)
        .filter(|(a, b)| Arc::ptr_eq(a, b))
        .count();
    assert_eq!(shared, 4999);
}
