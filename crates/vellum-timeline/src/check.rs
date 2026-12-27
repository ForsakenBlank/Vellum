//! the rules every project keeps, and what puts transitions right after an edit.
//!
//! [`Project::check`] runs when a project is read and after every command, so a broken
//! project can neither be opened nor made. the rules:
//!
//! - ids are unique in the whole project, and `next_id` is above all of them
//! - clips on a track are in order, never overlap, last at least a tick and start at zero
//!   or later
//! - on video tracks, clips and transitions start and end on frame edges. audio can be cut
//!   anywhere, because the rule for which samples a range holds needs no grid.
//! - a clip reads only what its source has, and so do the transitions at its edges
//! - a transition joins two clips that touch, or fades one; a clip has at most one at each
//!   end, and they do not overlap
//! - a sequence never contains itself, however deep
//! - keyframes are in order and every easing runs forward in time

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::model::{
    Clip, ClipId, ClipSource, MediaId, MediaItem, Project, Sequence, SequenceId, Track, TrackKind,
    Transition,
};
use crate::params::ParamSet;
use crate::time::{MAX_TIME, Ratio, Rounding, Time, TimeRange};

/// the biggest frame a sequence can have, each way
pub const MAX_SIZE: u32 = 32_768;
/// the fastest and slowest a clip can play, a freeze aside
pub const MAX_RATE: i64 = 100;
pub const MIN_RATE_DEN: i64 = 1000;

pub(crate) fn rate_is_allowed(rate: Ratio) -> bool {
    // the constants are whole and positive, so these cannot fail
    let (Ok(low), Ok(high)) = (Ratio::new(1, MIN_RATE_DEN), Ratio::new(MAX_RATE, 1)) else {
        return false;
    };
    rate.is_zero() || (rate >= low && rate <= high)
}

/// source beyond each edge of a clip that a transition could use
fn spare(clip: &Clip, source: Option<TimeRange>) -> (Time, Time) {
    let limits = clip.content_limits(source);
    (clip.head - limits.start, limits.end() - clip.tail())
}

/// clips of a track by id, for tracks with many transitions
fn by_id(track: &Track) -> HashMap<ClipId, &Arc<Clip>> {
    track.clips.iter().map(|c| (c.id, c)).collect()
}

fn cut_of(t: &Transition, clips: &HashMap<ClipId, &Arc<Clip>>) -> Option<Time> {
    match (t.from, t.to) {
        (Some(from), Some(to)) => {
            let (from, to) = (clips.get(&from)?, clips.get(&to)?);
            (from.end() == to.start).then_some(to.start)
        }
        (None, Some(to)) => Some(clips.get(&to)?.start),
        (Some(from), None) => Some(clips.get(&from)?.end()),
        (None, None) => None,
    }
}

impl Project {
    /// makes transitions fit the clips again after an edit: one whose clips no longer touch
    /// goes, one with too little clip or spare source left gets shorter.
    pub(crate) fn settle(&mut self) {
        let mut changed = Vec::new();
        for sequence in &self.sequences {
            for track in sequence.tracks().filter(|t| !t.transitions.is_empty()) {
                let settled = self.settled(sequence, track);
                if settled != track.transitions {
                    changed.push((track.id, settled));
                }
            }
        }
        for (id, transitions) in changed {
            if let Some(track) = self.track_mut(id) {
                track.transitions = transitions;
            }
        }
    }

    fn settled(&self, sequence: &Sequence, track: &Track) -> Vec<Transition> {
        let clips = by_id(track);
        let mut list: Vec<(Time, Transition)> = track
            .transitions
            .iter()
            .filter_map(|t| Some((cut_of(t, &clips)?, t.clone())))
            .collect();
        list.sort_by_key(|(cut, _)| *cut);
        // how much of each clip its first transition takes
        let mut taken: HashMap<ClipId, Time> = HashMap::new();
        let (mut leaving, mut arriving) = (HashSet::new(), HashSet::new());
        let whole = |t: Time| match track.kind {
            TrackKind::Video => sequence.settings.frame_rate.snap(t, Rounding::Floor),
            TrackKind::Audio => t,
        };
        let mut out = Vec::new();
        for (_, mut t) in list {
            let from = t.from.and_then(|id| clips.get(&id));
            let to = t.to.and_then(|id| clips.get(&id));
            let spare_of = |c: &Arc<Clip>| spare(c, self.source_bounds(&c.source));
            let mut before = t.before;
            let mut after = t.after;
            match from {
                Some(c) => {
                    let head = taken.get(&c.id).copied().unwrap_or(Time::ZERO);
                    before = before.min(c.duration - head);
                    if to.is_some() {
                        after = after.min(spare_of(c).1);
                    }
                }
                None => before = Time::ZERO,
            }
            match to {
                Some(c) => {
                    after = after.min(c.duration);
                    if from.is_some() {
                        before = before.min(spare_of(c).0);
                    }
                }
                None => after = Time::ZERO,
            }
            t.before = whole(before.max(Time::ZERO));
            t.after = whole(after.max(Time::ZERO));
            let fresh = t.from.is_none_or(|id| !leaving.contains(&id))
                && t.to.is_none_or(|id| !arriving.contains(&id));
            if !fresh || !t.duration().is_positive() {
                continue;
            }
            leaving.extend(t.from);
            if let Some(to) = t.to {
                arriving.insert(to);
                taken.insert(to, t.after);
            }
            out.push(t);
        }
        out
    }

    /// the first rule the project breaks, in words, or nothing
    pub fn check(&self) -> Result<(), String> {
        let mut ids = HashSet::new();
        let mut id = |n: u32, what: &str| {
            if n >= self.next_id {
                Err(format!("{what} has id {n}, which was never given out."))
            } else if !ids.insert(n) {
                Err(format!("Id {n} is used twice."))
            } else {
                Ok(())
            }
        };
        let mut media: HashMap<MediaId, &MediaItem> = HashMap::new();
        for item in &self.media {
            id(item.id.0, &item.name)?;
            check_media(item)?;
            media.insert(item.id, item);
        }
        let known: HashSet<SequenceId> = self.sequences.iter().map(|s| s.id).collect();
        for sequence in &self.sequences {
            id(sequence.id.0, &sequence.name)?;
            check_settings(sequence)?;
            for marker in &sequence.markers {
                id(marker.id.0, "A marker")?;
                if marker.time.is_negative()
                    || marker.duration.is_negative()
                    || !(marker.time + marker.duration).in_bounds()
                {
                    return Err(format!("A marker in {} is out of range.", sequence.name));
                }
            }
            if sequence.markers.windows(2).any(|w| w[0].time > w[1].time) {
                return Err(format!(
                    "The markers in {} are out of order.",
                    sequence.name
                ));
            }
            for kind in [TrackKind::Video, TrackKind::Audio] {
                for track in sequence.tracks_of(kind) {
                    let label = || sequence.track_label(track.id);
                    id(track.id.0, "A track")?;
                    if track.kind != kind {
                        return Err(format!("{} is of the wrong kind.", label()));
                    }
                    for clip in &track.clips {
                        id(clip.id.0, &clip.name)?;
                        for effect in &clip.effects {
                            id(effect.id.0, "An effect")?;
                        }
                    }
                    for transition in &track.transitions {
                        id(transition.id.0, "A transition")?;
                    }
                    check_track(sequence, track, &media, &known)
                        .map_err(|e| format!("{} on {}: {e}", sequence.name, label()))?;
                }
            }
        }
        self.check_nesting()
    }

    /// no sequence may lead back to itself
    fn check_nesting(&self) -> Result<(), String> {
        let inside: HashMap<SequenceId, HashSet<SequenceId>> = self
            .sequences
            .iter()
            .map(|s| {
                let nested = s
                    .tracks()
                    .flat_map(|t| &t.clips)
                    .filter_map(|c| match c.source {
                        ClipSource::Sequence { sequence } => Some(sequence),
                        _ => None,
                    })
                    .collect();
                (s.id, nested)
            })
            .collect();
        // take away sequences with nothing left inside until none can go. what stays is a
        // circle, or holds one.
        let mut left = inside;
        loop {
            let done: Vec<SequenceId> = left
                .iter()
                .filter(|(_, nested)| nested.iter().all(|n| !left.contains_key(n)))
                .map(|(id, _)| *id)
                .collect();
            if done.is_empty() {
                break;
            }
            for id in done {
                left.remove(&id);
            }
        }
        match self.sequences.iter().find(|s| left.contains_key(&s.id)) {
            Some(s) => Err(format!(
                "{} would end up inside itself. A sequence cannot contain itself.",
                s.name
            )),
            None => Ok(()),
        }
    }
}

fn check_media(item: &MediaItem) -> Result<(), String> {
    let (name, file) = (&item.name, &item.file);
    if file.path.is_empty() {
        return Err(format!("{name} has no file."));
    }
    if file.video.is_none() && file.audio.is_empty() {
        return Err(format!("{name} has no picture and no sound."));
    }
    match file.duration {
        Some(d) if !d.is_positive() || !d.in_bounds() => {
            Err(format!("{name} has a length Vellum cannot use."))
        }
        None if file.video.is_none() => Err(format!("{name} has sound but no length.")),
        _ => Ok(()),
    }
}

fn check_settings(sequence: &Sequence) -> Result<(), String> {
    let (name, s) = (&sequence.name, &sequence.settings);
    if !(1..=MAX_SIZE).contains(&s.width) || !(1..=MAX_SIZE).contains(&s.height) {
        return Err(format!(
            "{name} cannot be {} x {}. Each side must be from 1 to {MAX_SIZE} pixels.",
            s.width, s.height
        ));
    }
    if !s.frame_rate.is_exact() {
        return Err(format!(
            "{name} cannot run at {} frames a second. Pick a standard rate such as {}.",
            s.frame_rate,
            s.frame_rate.nearest_exact()
        ));
    }
    if !s.sample_rate.is_exact() {
        return Err(format!(
            "{name} cannot run at {} samples a second. Pick a standard rate such as 48000.",
            s.sample_rate.hz()
        ));
    }
    if s.first_frame.saturating_abs() > s.frame_rate.frame_at(MAX_TIME, Rounding::Floor) {
        return Err(format!("{name} starts at a timecode that is too far away."));
    }
    Ok(())
}

fn check_params(set: &ParamSet) -> Result<(), String> {
    set.iter()
        .try_for_each(|(id, value)| value.check().map_err(|e| format!("in {id}, {e}")))
}

fn check_track(
    sequence: &Sequence,
    track: &Track,
    media: &HashMap<MediaId, &MediaItem>,
    known: &HashSet<SequenceId>,
) -> Result<(), String> {
    let rate = sequence.settings.frame_rate;
    let gridded = track.kind == TrackKind::Video;
    let mut last: Option<&Arc<Clip>> = None;
    for clip in &track.clips {
        let name = &clip.name;
        if clip.start.is_negative() {
            return Err(format!("{name} starts before the beginning."));
        }
        if !clip.duration.is_positive() {
            return Err(format!("{name} has no length."));
        }
        let times = [clip.end(), clip.head, clip.tail(), clip.origin];
        if times.iter().any(|t| !t.in_bounds()) {
            return Err(format!("{name} is too far away."));
        }
        if let Some(before) = last.filter(|b| b.end() > clip.start) {
            return Err(format!("{name} overlaps {}.", before.name));
        }
        if gridded && !(rate.is_on_grid(clip.start) && rate.is_on_grid(clip.end())) {
            return Err(format!("{name} is not on a frame edge."));
        }
        if clip.speed.rate.num() < 0 || !rate_is_allowed(clip.speed.rate) {
            return Err(format!("{name} has a speed Vellum cannot play."));
        }
        let source = check_source(clip, track.kind, media, known)?;
        if source.is_some_and(|s| !s.covers(clip.source_range())) {
            return Err(format!("{name} uses more than its source has."));
        }
        check_params(&clip.params).map_err(|e| format!("{name}: {e}"))?;
        for effect in &clip.effects {
            check_params(&effect.params).map_err(|e| format!("{name}: {e}"))?;
        }
        last = Some(clip);
    }
    if !track.transitions.is_empty() {
        check_transitions(sequence, track, media)?;
    }
    Ok(())
}

/// the time the clip's source has, once the source is known to fit the track
fn check_source(
    clip: &Clip,
    kind: TrackKind,
    media: &HashMap<MediaId, &MediaItem>,
    known: &HashSet<SequenceId>,
) -> Result<Option<TimeRange>, String> {
    let name = &clip.name;
    match &clip.source {
        ClipSource::Media { media: id, stream } => {
            let item = media
                .get(id)
                .ok_or_else(|| format!("{name} uses a file that is not in the project."))?;
            let file = &item.file;
            match kind {
                TrackKind::Video if file.video.is_none() => {
                    return Err(format!("{} has no picture.", item.name));
                }
                TrackKind::Audio if file.audio.len() <= *stream as usize => {
                    return Err(format!("{} has no such sound.", item.name));
                }
                _ => {}
            }
            Ok(item.file.duration.map(|d| TimeRange::new(Time::ZERO, d)))
        }
        ClipSource::Sequence { sequence } => {
            if !known.contains(sequence) {
                return Err(format!(
                    "{name} uses a sequence that is not in the project."
                ));
            }
            Ok(Some(TimeRange::between(Time::ZERO, MAX_TIME)))
        }
        ClipSource::Adjustment if kind == TrackKind::Audio => {
            Err("adjustment layers only work on video tracks.".into())
        }
        ClipSource::Adjustment => Ok(None),
    }
}

fn check_transitions(
    sequence: &Sequence,
    track: &Track,
    media: &HashMap<MediaId, &MediaItem>,
) -> Result<(), String> {
    let rate = sequence.settings.frame_rate;
    let clips = by_id(track);
    let bounds = |c: &Clip| match &c.source {
        ClipSource::Media { media: id, .. } => media
            .get(id)
            .and_then(|m| m.file.duration)
            .map(|d| TimeRange::new(Time::ZERO, d)),
        ClipSource::Sequence { .. } => Some(TimeRange::between(Time::ZERO, MAX_TIME)),
        ClipSource::Adjustment => None,
    };
    let (mut head, mut tail) = (HashMap::new(), HashMap::new());
    let mut last = None;
    for t in &track.transitions {
        let cut = cut_of(t, &clips).ok_or("a transition is between clips that do not touch.")?;
        if last.is_some_and(|l| l > cut) {
            return Err("transitions are out of order.".into());
        }
        last = Some(cut);
        if t.before.is_negative() || t.after.is_negative() || !t.duration().is_positive() {
            return Err("a transition has no length.".into());
        }
        if track.kind == TrackKind::Video
            && !(rate.is_on_grid(t.before) && rate.is_on_grid(t.after))
        {
            return Err("a transition is not on a frame edge.".into());
        }
        if t.from.is_none() && !t.before.is_zero() || t.to.is_none() && !t.after.is_zero() {
            return Err("a fade reaches past its clip.".into());
        }
        let twice = t.from.is_some_and(|id| tail.insert(id, t.before).is_some())
            || t.to.is_some_and(|id| head.insert(id, t.after).is_some());
        if twice {
            return Err("a clip has two transitions at the same end.".into());
        }
        if let (Some(from), Some(to)) = (
            t.from.and_then(|id| clips.get(&id)),
            t.to.and_then(|id| clips.get(&id)),
        ) && (t.after > spare(from, bounds(from)).1 || t.before > spare(to, bounds(to)).0)
        {
            return Err(format!(
                "the transition from {} to {} needs more than their sources have.",
                from.name, to.name
            ));
        }
        check_params(&t.params)?;
    }
    for clip in &track.clips {
        let of = |map: &HashMap<ClipId, Time>| map.get(&clip.id).copied().unwrap_or_default();
        if of(&head) + of(&tail) > clip.duration {
            return Err(format!("the transitions on {} overlap.", clip.name));
        }
    }
    Ok(())
}
