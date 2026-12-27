//! every command: what it does, what it refuses, and that undo puts everything back.
#![allow(clippy::unwrap_used)] // a failure while setting up is a failed test

mod support;

use serde_json::json;
use support::{Bench, file, frames, shown};
use vellum_core::history::ExecuteOutcome;
use vellum_gpu::ParamValue;
use vellum_timeline::*;

#[test]
fn a_shot_and_its_sound_arrive_linked_at_full_length() {
    let mut b = Bench::new();
    let (v, a, media) = (b.v(0).id, b.a(0).id, b.media(0));
    let clip = |t| json!({ "track": t, "start": 5, "source": { "type": "media", "media": media } });
    b.ok(
        "clip.add",
        json!({ "linked": true, "clips": [clip(v), clip(a)] }),
    );
    // the picture snapped to its frame, the sound went where it was put
    assert_eq!(Bench::layout(b.v(0)), [(0, 300)]);
    assert_eq!(b.a(0).clips[0].start, Time::from_ticks(5));
    assert_eq!(b.a(0).clips[0].duration, frames(300));
    let (v, a) = (&b.v(0).clips[0], &b.a(0).clips[0]);
    assert_eq!(v.name, "shot.mp4");
    assert!(v.link.is_some());
    assert_eq!(v.link, a.link);
    assert_eq!(b.seq().duration(), frames(300) + Time::from_ticks(5));
}

#[test]
fn clips_of_any_rate_end_on_the_last_whole_frame_that_fits() {
    let mut b = Bench::new();
    // 100 frames at 23.976 last 125.125 frames at 30
    let film = file(
        "/m/film.mov",
        Some(FrameRate::FPS_23_976.time_of(100)),
        true,
        0,
    );
    // and one 60 fps frame is shorter than a frame of the sequence
    let blip = file("/m/blip.mov", Some(FrameRate::FPS_60.time_of(1)), true, 0);
    b.ok("media.add", json!({ "files": [film, blip] }));
    let (track, film, blip) = (b.v(0).id, b.media(3), b.media(4));
    let clip = |m| json!({ "clips": [{ "track": track, "start": 0, "source": { "type": "media", "media": m } }] });
    b.ok("clip.add", clip(film));
    assert_eq!(Bench::layout(b.v(0)), [(0, 125)]);
    assert!(
        b.refused("clip.add", clip(blip))
            .contains("less than one frame")
    );
}

#[test]
fn stills_and_adjustment_layers_last_as_long_as_you_like() {
    let mut b = Bench::new();
    let (v1, v2, a1, photo) = (b.v(0).id, b.v(1).id, b.a(0).id, b.media(1));
    b.ok(
        "clip.add",
        json!({ "clips": [
            { "track": v1, "start": 0, "source": { "type": "media", "media": photo } },
            { "track": v2, "start": 0, "source": { "type": "adjustment" }, "duration": frames(5000) },
        ]}),
    );
    assert_eq!(Bench::layout(b.v(0)), [(0, 150)]);
    assert_eq!(Bench::layout(b.v(1)), [(0, 5000)]);
    let id = b.v(0).clips[0].id;
    b.ok(
        "clip.trim",
        json!({ "clip": id, "edge": "end", "to": frames(9000) }),
    );
    assert_eq!(Bench::layout(b.v(0)), [(0, 9000)]);
    let err = b.refused(
        "clip.add",
        json!({ "clips": [{ "track": a1, "start": 0, "source": { "type": "adjustment" } }] }),
    );
    assert!(err.contains("only work on video tracks"), "{err}");
}

#[test]
fn clips_go_over_what_is_there() {
    let mut b = Bench::new();
    b.shot(0, 0, 100);
    // the middle of it, leaving a piece on each side
    b.shot(40, 200, 20);
    assert_eq!(Bench::layout(b.v(0)), [(0, 40), (40, 20), (60, 40)]);
    // the piece on the right still shows what it showed
    assert_eq!(shown(&b.v(0).clips[2], "opacity")[0], (60, 60, None));
    // over the end of one, all of the next and the start of the last
    b.shot(30, 100, 40);
    assert_eq!(Bench::layout(b.v(0)), [(0, 30), (30, 40), (70, 30)]);
    assert_eq!(shown(&b.v(0).clips[2], "opacity")[0], (70, 70, None));
    for _ in 0..2 {
        b.undo();
    }
    assert_eq!(Bench::layout(b.v(0)), [(0, 100)]);
}

#[test]
fn moving_brings_the_sound_along_unless_told_not_to() {
    let mut b = Bench::new();
    let (v, a) = b.shot_with_sound(10, 0, 50);
    b.ok(
        "clip.move",
        json!({ "clips": [v], "by": frames(20) + Time::from_ticks(9), "videoTracks": 1 }),
    );
    // to the nearest frame, and only the picture changed track
    assert_eq!(Bench::layout(b.v(0)), []);
    assert_eq!(Bench::layout(b.v(1)), [(30, 50)]);
    assert_eq!(Bench::layout(b.a(0)), [(30, 50)]);
    b.ok(
        "clip.move",
        json!({ "clips": [a], "by": Time::from_millis(-1), "alone": true }),
    );
    assert_eq!(b.clip(a).start, frames(30) - Time::from_millis(1));
    assert_eq!(b.clip(v).start, frames(30));
    // nothing goes before the beginning, and they stay in step
    b.ok("clip.move", json!({ "clips": [v], "by": frames(-500) }));
    assert_eq!(b.clip(v).start, frames(1));
    assert_eq!(b.clip(a).start, frames(1) - Time::from_millis(1));
    let err = b.refused(
        "clip.move",
        json!({ "clips": [v], "by": 0, "videoTracks": 1 }),
    );
    assert!(err.contains("no track there"), "{err}");
}

#[test]
fn a_clip_can_move_over_its_own_old_place() {
    let mut b = Bench::new();
    let one = b.shot(0, 0, 50);
    let two = b.shot(50, 100, 50);
    b.ok(
        "clip.move",
        json!({ "clips": [one, two], "by": frames(10) }),
    );
    assert_eq!(Bench::layout(b.v(0)), [(10, 50), (60, 50)]);
    // onto its neighbour, which is cut back
    b.ok("clip.move", json!({ "clips": [one], "by": frames(20) }));
    assert_eq!(Bench::layout(b.v(0)), [(30, 50), (80, 30)]);
}

#[test]
fn trims_stop_at_neighbours_and_at_the_end_of_the_source() {
    let mut b = Bench::new();
    let one = b.shot(50, 20, 50);
    let two = b.shot(120, 0, 60);
    let trim =
        |id: ClipId, edge: &str, to: i64| json!({ "clip": id, "edge": edge, "to": frames(to) });
    // 20 frames of source lie before the in point
    b.ok("clip.trim", trim(one, "start", 0));
    assert_eq!(Bench::layout(b.v(0))[0], (30, 70));
    assert_eq!(b.clip(one).source_range().start, Time::ZERO);
    b.ok("clip.trim", trim(one, "end", 500));
    assert_eq!(Bench::layout(b.v(0))[0], (30, 90));
    // at least one frame is left
    b.ok("clip.trim", trim(one, "end", 0));
    assert_eq!(Bench::layout(b.v(0))[0], (30, 1));
    b.ok("clip.trim", trim(two, "end", 5000));
    assert_eq!(Bench::layout(b.v(0))[1], (120, 300));
    b.ok("clip.trim", trim(two, "start", 0));
    // no source before frame 0, though there is room
    assert_eq!(Bench::layout(b.v(0))[1], (120, 300));
}

#[test]
fn trimming_a_shot_trims_its_sound() {
    let mut b = Bench::new();
    let (v, a) = b.shot_with_sound(0, 50, 100);
    // the sound starts later than the picture, and has only 10 frames to give
    b.ok(
        "clip.trim",
        json!({ "clip": a, "edge": "end", "to": frames(10), "alone": true }),
    );
    b.ok(
        "clip.trim",
        json!({ "clip": v, "edge": "end", "to": frames(20) }),
    );
    // both ends moved by the same 9 whole frames: one more would leave no sound
    assert_eq!(b.clip(v).duration - b.clip(a).duration, frames(90));
    assert!(b.clip(a).duration.is_positive());
    assert_eq!(b.clip(v).duration, frames(91));
}

#[test]
fn splitting_changes_nothing_that_is_seen() {
    let mut b = Bench::new();
    let (v, a) = b.shot_with_sound(7, 30, 100);
    let owner = json!({ "type": "clip", "clip": v });
    for (at, value) in [(0, 0.0), (90, 100.0)] {
        b.ok(
            "keyframe.set",
            json!({ "owner": owner, "param": "opacity", "time": frames(at),
                    "value": { "type": "float", "value": value },
                    "easing": { "type": "bezier", "x1": 0.42, "y1": 0.0, "x2": 0.58, "y2": 1.0 } }),
        );
    }
    b.ok(
        "effect.add",
        json!({ "clips": [v], "kind": "effect.gaussian_blur" }),
    );
    // thirds never land on whole ticks, so rounding would show here if there was any
    b.ok(
        "clip.set_speed",
        json!({ "clips": [v], "rate": { "num": 137, "den": 300 } }),
    );
    let before = shown(b.clip(v), "opacity");
    for at in [8, 100, 53, 54] {
        let ids: Vec<ClipId> = b.v(0).clips.iter().map(|c| c.id).collect();
        b.ok("clip.split", json!({ "clips": ids, "at": frames(at) }));
    }
    assert_eq!(b.v(0).clips.len(), 5);
    let after: Vec<_> = b
        .v(0)
        .clips
        .iter()
        .flat_map(|c| shown(c, "opacity"))
        .collect();
    assert_eq!(before, after);
    // each half of the shot is linked to its own half of the sound
    assert_ne!(b.clip(v).link, b.v(0).clips[1].link);
    assert_eq!(b.clip(a).link, b.clip(v).link);
    let (v2, a2) = (&b.v(0).clips[1], &b.a(0).clips[1]);
    assert_eq!(v2.link, a2.link);
    // effects were copied, not shared
    assert_ne!(b.clip(v).effects[0].id, v2.effects[0].id);
    let gap = b.refused("clip.split", json!({ "clips": [v], "at": frames(500) }));
    assert!(gap.contains("no clip to split"), "{gap}");
}

#[test]
fn trimming_away_and_back_restores_a_clip_exactly() {
    let mut b = Bench::new();
    let v = b.shot(10, 100, 80);
    b.ok(
        "clip.set_speed",
        json!({ "clips": [v], "rate": { "num": 7, "den": 3 }, "reverse": true }),
    );
    let before = b.clip(v).clone();
    let seen = shown(&before, "opacity");
    // backwards: the last frame of the part shows first
    assert_eq!(seen[0].1, 179);
    let (start, end) = (before.start, before.end());
    for (edge, to) in [
        ("start", start + frames(9)),
        ("end", end - frames(5)),
        ("start", start),
        ("end", end),
    ] {
        b.ok("clip.trim", json!({ "clip": v, "edge": edge, "to": to }));
    }
    assert_eq!(b.clip(v), &before);
}

#[test]
fn speed_keeps_the_same_part_of_the_source() {
    let mut b = Bench::new();
    let (v, a) = b.shot_with_sound(0, 100, 100);
    let part = b.clip(v).source_range();
    let speed = |rate: (i64, i64), reverse: bool| json!({ "clips": [v], "rate": { "num": rate.0, "den": rate.1 }, "reverse": reverse });
    b.ok("clip.set_speed", speed((2, 1), false));
    assert_eq!(b.clip(v).duration, frames(50));
    assert_eq!(b.clip(a).duration, frames(50));
    assert_eq!(b.clip(v).source_range(), part);
    b.ok("clip.set_speed", speed((1, 2), true));
    assert_eq!(b.clip(v).duration, frames(200));
    assert_eq!(b.clip(v).source_range(), part);
    let seen = shown(b.clip(v), "opacity");
    assert_eq!(
        [seen[0].1, seen[1].1, seen[2].1, seen[199].1],
        [199, 199, 198, 100]
    );
    b.ok("clip.set_speed", speed((1, 1), false));
    assert_eq!(b.clip(v).source_range(), part);
    assert_eq!(b.clip(v).duration, frames(100));
}

#[test]
fn a_slower_clip_stops_at_the_next_one() {
    let mut b = Bench::new();
    let one = b.shot(0, 0, 50);
    b.shot(60, 0, 50);
    b.ok(
        "clip.set_speed",
        json!({ "clips": [one], "rate": { "num": 1, "den": 4 } }),
    );
    assert_eq!(Bench::layout(b.v(0)), [(0, 60), (60, 50)]);
}

#[test]
fn a_freeze_frame_shows_one_frame_for_any_length() {
    let mut b = Bench::new();
    let (v, a) = b.shot_with_sound(0, 40, 50);
    b.ok(
        "clip.trim",
        json!({ "clip": v, "edge": "start", "to": frames(5) }),
    );
    b.ok(
        "clip.set_speed",
        json!({ "clips": [v], "rate": { "num": 0, "den": 1 } }),
    );
    assert_eq!(b.clip(v).duration, frames(45));
    // sound cannot be frozen, so it plays on
    assert_eq!(b.clip(a).speed, Speed::NORMAL);
    b.ok(
        "clip.trim",
        json!({ "clip": v, "edge": "end", "to": frames(900), "alone": true }),
    );
    let seen = shown(b.clip(v), "opacity");
    assert_eq!(seen.len(), 895);
    assert!(seen.iter().all(|s| s.1 == 45));
    // set going again it runs out of source after the 255 frames that are left
    b.ok(
        "clip.set_speed",
        json!({ "clips": [v], "rate": { "num": 1, "den": 1 }, "alone": true }),
    );
    assert_eq!(b.clip(v).duration, frames(255));
    let err = b.refused(
        "clip.set_speed",
        json!({ "clips": [a], "rate": { "num": 0, "den": 1 }, "alone": true }),
    );
    assert!(err.contains("no speed"), "{err}");
    for (num, den) in [(-1, 1), (101, 1), (1, 1001)] {
        b.refused(
            "clip.set_speed",
            json!({ "clips": [v], "rate": { "num": num, "den": den } }),
        );
    }
}

#[test]
fn deleting_leaves_a_gap() {
    let mut b = Bench::new();
    let (v, _) = b.shot_with_sound(0, 0, 50);
    b.shot_with_sound(50, 0, 50);
    b.ok("clip.remove", json!({ "clips": [v] }));
    assert_eq!(Bench::layout(b.v(0)), [(50, 50)]);
    assert_eq!(Bench::layout(b.a(0)), [(50, 50)]);
    let err = b.refused("clip.remove", json!({ "clips": [v] }));
    assert!(err.contains("Pick a clip"), "{err}");
}

#[test]
fn linking_and_unlinking() {
    let mut b = Bench::new();
    let (v, a) = b.shot_with_sound(0, 0, 50);
    b.ok("clip.unlink", json!({ "clips": [a] }));
    b.ok("clip.move", json!({ "clips": [v], "by": frames(100) }));
    assert_eq!(b.clip(a).start, Time::ZERO);
    b.refused("clip.link", json!({ "clips": [v] }));
    b.ok("clip.link", json!({ "clips": [v, a] }));
    b.ok("clip.set", json!({ "clips": [a], "enabled": false }));
    assert!(!b.clip(v).enabled);
    b.ok(
        "clip.set",
        json!({ "clips": [a], "name": " Voice ", "alone": true }),
    );
    assert_eq!(b.clip(a).name, "Voice");
    assert_eq!(b.clip(v).name, "shot.mp4");
}

#[test]
fn nothing_changes_on_a_locked_track() {
    let mut b = Bench::new();
    let (v, a) = b.shot_with_sound(0, 0, 50);
    let (v1, a1) = (b.v(0).id, b.a(0).id);
    b.ok("track.set", json!({ "track": a1, "locked": true }));
    // the picture is free, but its sound would have to come along
    let err = b.refused("clip.move", json!({ "clips": [v], "by": frames(1) }));
    assert_eq!(err, "A1 is locked. Unlock it first.");
    b.ok(
        "clip.move",
        json!({ "clips": [v], "by": frames(1), "alone": true }),
    );
    let owner = json!({ "type": "clip", "clip": a });
    b.refused(
        "param.set",
        json!({ "owner": owner, "param": "gain", "value": { "type": "float", "value": -6.0 } }),
    );
    b.refused("effect.add", json!({ "clips": [a], "kind": "audio.eq" }));
    b.refused("track.remove", json!({ "tracks": [a1] }));
    b.refused(
        "media.remove",
        json!({ "media": [b.media(0)], "withClips": true }),
    );
    b.ok("track.set", json!({ "track": v1, "locked": true }));
    let media = b.media(1);
    b.refused(
        "clip.add",
        json!({ "clips": [{ "track": v1, "start": frames(200), "source": { "type": "media", "media": media } }] }),
    );
}

#[test]
fn tracks_come_go_and_change_places() {
    let mut b = Bench::new();
    let seq = b.seq().id;
    let first = b.v(0).id;
    b.shot(0, 0, 10);
    b.ok(
        "track.add",
        json!({ "sequence": seq, "kind": "video", "count": 100 }),
    );
    assert_eq!(b.seq().video.len(), 102);
    b.ok(
        "track.add",
        json!({ "sequence": seq, "kind": "video", "index": 0 }),
    );
    assert_eq!(b.v(1).id, first);
    assert_eq!(b.seq().track_label(first), "V2");
    b.ok("track.move", json!({ "track": first, "index": 5 }));
    assert_eq!(b.v(5).id, first);
    b.ok("track.set", json!({ "track": first, "name": "Titles" }));
    assert_eq!(b.seq().track_label(first), "Titles");
    b.ok("track.set", json!({ "track": first, "name": " " }));
    assert_eq!(b.seq().track_label(first), "V6");
    b.ok("track.remove", json!({ "tracks": [first] }));
    assert!(b.project.clips().next().is_none());
    b.refused(
        "track.add",
        json!({ "sequence": seq, "kind": "audio", "count": 100_000 }),
    );
}

#[test]
fn solo_silences_the_others() {
    let mut b = Bench::new();
    let heard = |b: &Bench| [b.seq().is_heard(b.a(0)), b.seq().is_heard(b.a(1))];
    assert_eq!(heard(&b), [true, true]);
    b.ok("track.set", json!({ "track": b.a(1).id, "solo": true }));
    assert_eq!(heard(&b), [false, true]);
    b.ok("track.set", json!({ "track": b.a(1).id, "enabled": false }));
    assert_eq!(heard(&b), [false, false]);
}

fn cut(b: &mut Bench) -> (ClipId, ClipId) {
    // each has 50 frames to spare before it and 150 after
    (b.shot(0, 50, 100), b.shot(100, 50, 100))
}

#[test]
fn a_transition_uses_what_the_cut_hides() {
    let mut b = Bench::new();
    let (one, two) = cut(&mut b);
    b.ok(
        "transition.add",
        json!({ "kind": "transition.dissolve", "from": one, "to": two, "before": frames(10), "after": frames(15) }),
    );
    let track = b.v(0);
    let t = &track.transitions[0];
    let range = track.transition_range(t).unwrap();
    assert_eq!(range, TimeRange::between(frames(90), frames(115)));
    assert_eq!(track.transition_at(frames(114)), Some(t));
    assert_eq!(track.transition_at(frames(115)), None);
    // clips stay where they were: no overlap on the track
    assert_eq!(Bench::layout(track), [(0, 100), (100, 100)]);

    // more than there is to spare is cut back
    let id = t.id;
    b.ok(
        "transition.set",
        json!({ "transition": id, "before": frames(80), "after": frames(80) }),
    );
    let t = &b.v(0).transitions[0];
    assert_eq!((t.before, t.after), (frames(50), frames(80)));
    // adding another one there replaces it
    b.ok(
        "transition.add",
        json!({ "kind": "transition.wipe", "from": one, "to": two, "before": frames(5), "after": frames(5) }),
    );
    assert_eq!(b.v(0).transitions.len(), 1);
    assert_eq!(b.v(0).transitions[0].kind, "transition.wipe");
}

#[test]
fn a_transition_without_spare_footage_is_refused() {
    let mut b = Bench::new();
    let one = b.shot(0, 0, 300);
    let two = b.shot(300, 0, 300);
    let add = json!({ "kind": "transition.dissolve", "from": one, "to": two, "before": frames(10), "after": frames(10) });
    let err = b.refused("transition.add", add.clone());
    assert!(err.contains("not enough footage"), "{err}");
    // spare on one side only gives half of it
    b.ok(
        "clip.trim",
        json!({ "clip": one, "edge": "end", "to": frames(290) }),
    );
    let err = b.refused("transition.add", add.clone());
    assert!(err.contains("touch"), "{err}");
    b.ok("clip.move", json!({ "clips": [two], "by": frames(-10) }));
    b.ok("transition.add", add);
    let t = &b.v(0).transitions[0];
    assert_eq!((t.before, t.after), (Time::ZERO, frames(10)));
}

#[test]
fn transitions_follow_their_clips() {
    let mut b = Bench::new();
    let (one, two) = cut(&mut b);
    let add = json!({ "kind": "transition.dissolve", "from": one, "to": two, "before": frames(20), "after": frames(20) });
    b.ok("transition.add", add);
    let id = b.v(0).transitions[0].id;
    // to another track together
    b.ok(
        "clip.move",
        json!({ "clips": [one, two], "by": frames(7), "videoTracks": 1 }),
    );
    assert!(b.v(0).transitions.is_empty());
    assert_eq!(b.v(1).transitions[0].id, id);
    // split right of the cut: it still ends at the first piece
    b.ok("clip.split", json!({ "clips": [two], "at": frames(117) }));
    assert_eq!(b.v(1).transitions[0].after, frames(10));
    b.undo();
    // split left of it: the second piece takes over
    b.ok("clip.split", json!({ "clips": [one], "at": frames(97) }));
    let t = &b.v(1).transitions[0];
    assert_eq!(t.from, Some(b.v(1).clips[1].id));
    assert_eq!(t.before, frames(10));
    b.undo();
    // apart, it goes
    b.ok("clip.move", json!({ "clips": [two], "by": frames(1) }));
    assert!(b.v(1).transitions.is_empty());
    b.undo();
    assert_eq!(b.v(1).transitions[0].duration(), frames(40));
    b.ok("transition.remove", json!({ "transitions": [id] }));
    assert!(b.v(1).transitions.is_empty());
}

#[test]
fn a_transition_stays_when_the_middle_of_its_clip_is_covered() {
    let mut b = Bench::new();
    let (one, two) = cut(&mut b);
    b.ok(
        "transition.add",
        json!({ "kind": "transition.dissolve", "from": one, "to": two, "before": frames(10), "after": frames(10) }),
    );
    b.shot(30, 0, 20);
    assert_eq!(
        Bench::layout(b.v(0)),
        [(0, 30), (30, 20), (50, 50), (100, 100)]
    );
    // the piece that is left before the cut has taken it over
    let t = &b.v(0).transitions[0];
    assert_eq!((t.from, t.to), (Some(b.v(0).clips[2].id), Some(two)));
}

#[test]
fn fades_and_transitions_share_a_clip() {
    let mut b = Bench::new();
    let (one, two) = cut(&mut b);
    b.ok(
        "transition.add",
        json!({ "kind": "transition.dip", "to": one, "after": frames(60), "before": frames(9) }),
    );
    // a fade in has nothing before the clip
    assert_eq!(b.v(0).transitions[0].before, Time::ZERO);
    b.ok(
        "transition.add",
        json!({ "kind": "transition.dissolve", "from": one, "to": two, "before": frames(45), "after": frames(10) }),
    );
    // the fade in was there first
    let t = &b.v(0).transitions;
    assert_eq!((t[0].after, t[1].before), (frames(60), frames(40)));
    b.ok(
        "clip.trim",
        json!({ "clip": one, "edge": "start", "to": frames(50) }),
    );
    let t = &b.v(0).transitions;
    assert_eq!(
        (t[0].after, t[1].before, t[1].after),
        (frames(50), Time::ZERO, frames(10))
    );
}

#[test]
fn effects_stack_in_order() {
    let mut b = Bench::new();
    let (one, two) = cut(&mut b);
    b.ok(
        "effect.add",
        json!({ "clips": [one, two], "kind": "effect.gaussian_blur", "params": { "radius": { "type": "float", "value": 1e9 } } }),
    );
    // clamped to what the node takes
    let radius = b.clip(one).effects[0].params["radius"].at(Time::ZERO);
    assert!(matches!(radius, ParamValue::Float(r) if r < 1e6));
    b.ok("effect.add", json!({ "clips": [one], "kind": "plugin.sparkle", "params": { "any": { "type": "bool", "value": true } } }));
    let ids: Vec<EffectId> = b.clip(one).effects.iter().map(|e| e.id).collect();
    b.ok("effect.move", json!({ "effect": ids[1], "index": 0 }));
    assert_eq!(b.clip(one).effects[0].id, ids[1]);
    b.ok("effect.enable", json!({ "effects": ids, "enabled": false }));
    assert!(b.clip(one).effects.iter().all(|e| !e.enabled));
    assert!(b.clip(two).effects[0].enabled);
    b.ok("effect.remove", json!({ "effects": [ids[0]] }));
    assert_eq!(b.clip(one).effects.len(), 1);
    b.refused("effect.add", json!({ "clips": [one], "kind": "effect.gaussian_blur", "params": { "wobble": { "type": "float", "value": 1.0 } } }));
    let (_, a) = b.shot_with_sound(400, 0, 10);
    b.refused(
        "effect.add",
        json!({ "clips": [a], "kind": "effect.gaussian_blur" }),
    );
}

#[test]
fn any_parameter_can_have_keyframes() {
    let mut b = Bench::new();
    let (one, _) = cut(&mut b);
    b.ok(
        "effect.add",
        json!({ "clips": [one], "kind": "effect.gaussian_blur" }),
    );
    let effect = b.clip(one).effects[0].id;
    let on = json!({ "type": "effect", "effect": effect });
    let key = |t: i64, v: f32| json!({ "owner": on, "param": "radius", "time": frames(t), "value": { "type": "float", "value": v } });
    b.ok("keyframe.set", key(10, 0.0));
    b.ok("keyframe.set", key(20, 40.0));
    let value = |b: &Bench, t: i64| b.clip(one).effects[0].params["radius"].at(frames(t));
    assert_eq!(value(&b, 15), 20.0.into());
    // one more in between without a value keeps the curve
    b.ok(
        "keyframe.set",
        json!({ "owner": on, "param": "radius", "time": frames(15) }),
    );
    assert_eq!(value(&b, 15), 20.0.into());
    b.ok("keyframe.move", json!({ "owner": on, "param": "radius", "times": [frames(15), frames(20)], "by": frames(5) }));
    let times: Vec<Time> = b.clip(one).effects[0].params["radius"]
        .keys
        .iter()
        .map(|k| k.time)
        .collect();
    assert_eq!(times, [frames(10), frames(20), frames(25)]);
    // the easing stays when only the value changes
    b.ok(
        "keyframe.set",
        json!({ "owner": on, "param": "radius", "time": frames(10), "easing": { "type": "hold" } }),
    );
    b.ok("keyframe.set", key(10, 5.0));
    assert_eq!(value(&b, 19), 5.0.into());
    let err = b.refused(
        "param.set",
        json!({ "owner": on, "param": "radius", "value": { "type": "float", "value": 1.0 } }),
    );
    assert!(err.contains("has keyframes"), "{err}");
    b.ok(
        "keyframe.remove",
        json!({ "owner": on, "param": "radius", "times": [frames(20)] }),
    );
    b.refused(
        "keyframe.remove",
        json!({ "owner": on, "param": "radius", "times": [frames(20)] }),
    );
    b.ok(
        "param.stop_animating",
        json!({ "owner": on, "param": "radius", "at": frames(12) }),
    );
    assert_eq!(value(&b, 500), 5.0.into());
    b.refused(
        "keyframe.move",
        json!({ "owner": on, "param": "radius", "times": [frames(10)], "by": 1 }),
    );

    // switches and built in settings too, from their defaults
    let clip = json!({ "type": "clip", "clip": one });
    b.ok(
        "keyframe.set",
        json!({ "owner": clip, "param": "opacity", "time": 0 }),
    );
    assert_eq!(b.clip(one).params_at(Time::ZERO)["opacity"], 100.0.into());
    b.ok("keyframe.set", json!({ "owner": clip, "param": "blend", "time": frames(5), "value": { "type": "choice", "value": "screen" } }));
    b.refused(
        "keyframe.set",
        json!({ "owner": clip, "param": "wobble", "time": 0 }),
    );
    b.refused("keyframe.set", json!({ "owner": clip, "param": "opacity", "time": 0, "easing": { "type": "bezier", "x1": 2.0, "y1": 0.0, "x2": 1.0, "y2": 1.0 } }));
}

#[test]
fn a_dragged_slider_is_one_step_that_replays_the_same() {
    let mut b = Bench::new();
    let (one, _) = cut(&mut b);
    let clip = json!({ "type": "clip", "clip": one });
    let before = b.project.clone();
    b.history.start_recording();
    for v in [90.0, 70.0, 40.0] {
        b.ok(
            "param.set",
            json!({ "owner": clip, "param": "opacity", "value": { "type": "float", "value": v } }),
        );
    }
    for v in [10.0, 20.0] {
        b.ok("keyframe.set", json!({ "owner": clip, "param": "rotation", "time": 0, "value": { "type": "float", "value": v } }));
    }
    let records = b.history.stop_recording();
    let after = b.project.clone();
    assert_eq!(records.len(), 2);
    b.undo();
    b.undo();
    assert_eq!(b.project, before);
    for r in records {
        b.ok(&r.kind, r.params);
    }
    assert_eq!(b.project, after);
    b.history.seal();
    let other = json!({ "owner": clip, "param": "rotation", "time": 5, "value": { "type": "float", "value": 1.0 } });
    assert!(matches!(
        b.run("keyframe.set", other),
        Ok(ExecuteOutcome::Pushed(_))
    ));
}

#[test]
fn media_in_use_is_not_thrown_away_by_accident() {
    let mut b = Bench::new();
    b.shot_with_sound(0, 0, 50);
    let shot = b.media(0);
    let err = b.refused("media.remove", json!({ "media": [shot] }));
    assert!(err.starts_with("2 clips use this."), "{err}");
    b.ok(
        "media.remove",
        json!({ "media": [shot], "withClips": true }),
    );
    assert_eq!(b.project.media.len(), 2);
    assert!(b.project.clips().next().is_none());
    // the same file is not added twice
    b.ok(
        "media.add",
        json!({ "files": [file("/m/song.wav", Some(Time::from_secs(1)), false, 1)] }),
    );
    assert_eq!(b.project.media.len(), 2);
    let song = b.media(1);
    b.ok("media.rename", json!({ "media": song, "name": "Theme" }));
    assert_eq!(b.project.media[1].name, "Theme");
    // files without anything in them
    b.refused(
        "media.add",
        json!({ "files": [file("/m/empty.bin", None, false, 0)] }),
    );
}

#[test]
fn relinking_needs_a_file_that_covers_the_clips() {
    let mut b = Bench::new();
    b.shot_with_sound(0, 100, 100);
    let media = b.media(0);
    let relink = |f: MediaFile| json!({ "media": media, "file": f });
    let short = b.refused(
        "media.relink",
        relink(file("/n/short.mp4", Some(frames(199)), true, 1)),
    );
    assert!(short.contains("shorter than the parts"), "{short}");
    let mute = b.refused(
        "media.relink",
        relink(file("/n/mute.mp4", Some(frames(300)), true, 0)),
    );
    assert!(mute.contains("no sound"), "{mute}");
    b.ok(
        "media.relink",
        relink(file("/n/cut.mp4", Some(frames(200)), true, 1)),
    );
    assert_eq!(b.project.media[0].file.path, "/n/cut.mp4");
}

#[test]
fn sequences_nest_but_never_in_themselves() {
    let mut b = Bench::new();
    b.shot(0, 0, 50);
    b.ok("sequence.add", json!({ "name": "Outer" }));
    b.ok("sequence.add", json!({ "name": "Outermost" }));
    let ids: Vec<SequenceId> = b.project.sequences.iter().map(|s| s.id).collect();
    let track = |b: &Bench, i: usize| b.project.sequences[i].video[0].id;
    let put = |b: &Bench, inner: usize, outer: usize| json!({ "clips": [{ "track": track(b, outer), "start": 0, "source": { "type": "sequence", "sequence": ids[inner] } }] });
    b.ok("clip.add", put(&b, 0, 1));
    b.ok("clip.add", put(&b, 1, 2));
    assert_eq!(b.project.sequences[2].duration(), frames(50));
    for (inner, outer) in [(0, 0), (1, 0), (2, 0), (2, 1)] {
        let mut params = put(&b, inner, outer);
        params["clips"][0]["start"] = json!(frames(100));
        let err = b.refused("clip.add", params);
        assert!(err.contains("inside itself"), "{err}");
    }
    let err = b.refused("sequence.remove", json!({ "sequence": ids[0] }));
    assert!(err.contains("Outer uses this sequence"), "{err}");
    // a nested sequence can shrink without breaking the one it is in
    let shot = b.v(0).clips[0].id;
    b.ok("clip.remove", json!({ "clips": [shot] }));
    assert_eq!(b.project.sequences[1].duration(), frames(50));
    b.ok("sequence.remove", json!({ "sequence": ids[2] }));
}

#[test]
fn nesting_clips_swaps_them_for_a_sequence() {
    let mut b = Bench::new();
    let (v, _) = b.shot_with_sound(20, 0, 50);
    let (w, _) = b.shot_with_sound(70, 100, 30);
    b.ok("transition.add", json!({ "kind": "transition.dissolve", "from": v, "to": w, "before": frames(5), "after": frames(5) }));
    b.shot(200, 0, 10);
    let was = shown(b.clip(w), "opacity");
    b.ok("clip.nest", json!({ "clips": [v, w], "name": "Opening" }));
    assert_eq!(Bench::layout(b.v(0)), [(20, 80), (200, 10)]);
    assert_eq!(Bench::layout(b.a(0)), [(20, 80)]);
    assert_eq!(b.v(0).clips[0].link, b.a(0).clips[0].link);
    let inner = &b.project.sequences[1];
    assert_eq!(inner.name, "Opening");
    assert_eq!((inner.video.len(), inner.audio.len()), (1, 1));
    assert_eq!(Bench::layout(&inner.video[0]), [(0, 50), (50, 30)]);
    assert_eq!(inner.video[0].transitions.len(), 1);
    // the same source frames, 20 frames earlier on their own sequence
    let now = shown(&inner.video[0].clips[1], "opacity");
    assert!(
        was.iter()
            .zip(&now)
            .all(|(a, b)| a.0 - 20 == b.0 && a.1 == b.1)
    );
    b.undo();
    assert_eq!(b.project.sequences.len(), 1);
    let last = b.v(0).clips[2].id;
    let err = b.refused("clip.nest", json!({ "clips": [v, last] }));
    assert_eq!(
        err,
        "Other clips on V1 are in between. Pick those too, or move them first."
    );
}

#[test]
fn sequence_settings_change_but_not_the_rate_under_clips() {
    let mut b = Bench::new();
    let seq = b.seq().id;
    let mut s = b.seq().settings.clone();
    (s.frame_rate, s.width) = (FrameRate::FPS_29_97, 1080);
    s.color.output = vellum_gpu::ColorSpace::REC2020_PQ;
    b.ok(
        "sequence.set",
        json!({ "sequence": seq, "settings": s, "name": "Short" }),
    );
    assert_eq!(b.seq().settings, s);
    s.frame_rate = FrameRate::FPS_30;
    b.ok("sequence.set", json!({ "sequence": seq, "settings": s }));
    b.shot(0, 0, 50);
    s.height = 1920;
    b.ok("sequence.set", json!({ "sequence": seq, "settings": s }));
    s.frame_rate = FrameRate::FPS_25;
    let err = b.refused("sequence.set", json!({ "sequence": seq, "settings": s }));
    assert!(err.contains("frame rate can only change"), "{err}");
    // a rate whose frames are not whole ticks cannot be a sequence's
    let mut odd = SequenceSettings {
        frame_rate: FrameRate::new(2983, 100).unwrap(),
        ..s.clone()
    };
    let err = b.refused("sequence.add", json!({ "settings": odd }));
    assert!(err.contains("standard rate such as 29.97"), "{err}");
    odd = SequenceSettings {
        width: 0,
        ..SequenceSettings::default()
    };
    b.refused("sequence.add", json!({ "settings": odd }));
    odd = SequenceSettings {
        sample_rate: SampleRate::new(47_999).unwrap(),
        ..SequenceSettings::default()
    };
    b.refused("sequence.add", json!({ "settings": odd }));
}

#[test]
fn a_sequence_can_be_made_to_fit_a_file() {
    let mut f = file("/m/phone.mp4", Some(frames(9)), true, 1);
    f.video = Some(MediaVideo {
        width: 1080,
        height: 1920,
        frame_rate: Some(FrameRate::new(2991, 100).unwrap()),
        variable_frame_rate: true,
    });
    f.audio[0].sample_rate = SampleRate::HZ_44100;
    let s = SequenceSettings::for_media(&f);
    assert_eq!((s.width, s.height), (1080, 1920));
    assert_eq!(s.frame_rate, FrameRate::FPS_29_97);
    assert!(s.drop_frame);
    assert_eq!(s.sample_rate, SampleRate::HZ_44100);
}

#[test]
fn markers_stay_in_order() {
    let mut b = Bench::new();
    let seq = b.seq().id;
    for t in [30, 10, 20] {
        b.ok(
            "marker.add",
            json!({ "sequence": seq, "time": frames(t), "name": t.to_string(), "color": "red" }),
        );
    }
    let names = |b: &Bench| {
        b.seq()
            .markers
            .iter()
            .map(|m| m.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&b), ["10", "20", "30"]);
    let first = b.seq().markers[0].id;
    b.ok(
        "marker.set",
        json!({ "marker": first, "time": frames(25), "note": "here" }),
    );
    assert_eq!(names(&b), ["20", "10", "30"]);
    assert_eq!(b.seq().markers[1].color, MarkerColor::Red);
    b.ok("marker.remove", json!({ "markers": [first] }));
    b.refused("marker.remove", json!({ "markers": [first] }));
    b.refused("marker.add", json!({ "sequence": seq, "time": -1 }));
}

#[test]
fn renaming_the_document_survives_undo_of_other_steps() {
    let mut b = Bench::new();
    b.shot(0, 0, 10);
    let record = vellum_core::CommandRecord::new("document.rename", json!({ "title": "Holiday" }));
    let rename = commands::registry().instantiate(&record).unwrap();
    b.history.execute(rename, &mut b.project).unwrap();
    b.undo();
    assert_eq!(b.project.title, "test");
    b.redo();
    b.shot(20, 0, 10);
    b.undo();
    assert_eq!(b.project.title, "Holiday");
}
