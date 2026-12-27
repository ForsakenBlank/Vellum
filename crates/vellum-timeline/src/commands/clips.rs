//! commands that place, move, cut and join clips.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::Edit;
use super::project::{add_sequence, fresh_sequence_name, sequence_mut, track_mut, unlocked};
use crate::check::{MAX_RATE, rate_is_allowed};
use crate::model::{
    Clip, ClipId, ClipSource, LinkId, Project, SequenceId, Speed, TrackId, TrackKind, Transition,
};
use crate::params::ParamSet;
use crate::time::{FrameRate, Ratio, Rounding, Time, TimeRange};

/// how long stills and adjustment layers are when nobody says
const STILL_LENGTH: Time = Time::from_secs(5);

/// the clips an edit is about: those named and, unless `alone`, the ones linked to them.
/// they have to be on one sequence, and on tracks that are not locked.
fn picked(
    project: &Project,
    ids: &[ClipId],
    alone: bool,
) -> Result<(SequenceId, Vec<ClipId>), String> {
    let named: HashSet<ClipId> = ids.iter().copied().collect();
    let found: Vec<_> = project
        .clips()
        .filter(|f| named.contains(&f.clip.id))
        .collect();
    let first = found.first().ok_or("Pick a clip first.")?;
    if found.len() < named.len() {
        return Err("One of those clips is gone.".into());
    }
    let sequence = first.sequence.id;
    if found.iter().any(|f| f.sequence.id != sequence) {
        return Err("Pick clips from one sequence at a time.".into());
    }
    let links: HashSet<LinkId> = found
        .iter()
        .filter(|_| !alone)
        .filter_map(|f| f.clip.link)
        .collect();
    let mut all = Vec::new();
    for track in first.sequence.tracks() {
        let before = all.len();
        all.extend(
            track
                .clips
                .iter()
                .filter(|c| named.contains(&c.id) || c.link.is_some_and(|l| links.contains(&l)))
                .map(|c| c.id),
        );
        if all.len() > before {
            unlocked(project, track.id)?;
        }
    }
    Ok((sequence, all))
}

fn rate_of(project: &Project, sequence: SequenceId) -> FrameRate {
    project
        .sequence(sequence)
        .map_or(FrameRate::FPS_30, |s| s.settings.frame_rate)
}

fn any_picture(project: &Project, clips: &[ClipId]) -> bool {
    clips
        .iter()
        .filter_map(|id| project.clip(*id))
        .any(|f| f.track.kind == TrackKind::Video)
}

/// points transitions that left `from` at `to` instead, after its end became another clip
fn hand_over(transitions: &mut [Transition], from: ClipId, to: ClipId) {
    for t in transitions.iter_mut().filter(|t| t.from == Some(from)) {
        t.from = Some(to);
    }
}

/// clears a stretch of a track: clips inside it go, clips that reach into it are cut back,
/// and one that spans it is left in two pieces
pub(super) fn carve(project: &mut Project, track: TrackId, range: TimeRange) -> Result<(), String> {
    unlocked(project, track)?;
    let mut ids = project.ids();
    let t = track_mut(project, track)?;
    if t.clips_in(range).is_empty() {
        return Ok(());
    }
    let mut kept = Vec::with_capacity(t.clips.len() + 1);
    for mut clip in std::mem::take(&mut t.clips) {
        if !clip.range().overlaps(range) {
            kept.push(clip);
            continue;
        }
        let (before, after) = (clip.start < range.start, clip.end() > range.end());
        match (before, after) {
            (false, false) => {}
            (true, false) => {
                Arc::make_mut(&mut clip).trim_end(range.start);
                kept.push(clip);
            }
            (false, true) => {
                Arc::make_mut(&mut clip).trim_start(range.end());
                kept.push(clip);
            }
            (true, true) => {
                let left = Arc::make_mut(&mut clip);
                let right = left.split(range.end(), &mut ids);
                left.trim_end(range.start);
                hand_over(&mut t.transitions, left.id, right.id);
                kept.push(clip);
                kept.push(Arc::new(right));
            }
        }
    }
    t.clips = kept;
    project.next_id = ids.next;
    Ok(())
}

/// puts a clip on a track over whatever was there
fn place(project: &mut Project, track: TrackId, clip: Arc<Clip>) -> Result<(), String> {
    carve(project, track, clip.range())?;
    track_mut(project, track)?.insert(clip);
    Ok(())
}

/// what was taken off one track
struct Lifted {
    track: TrackId,
    clips: Vec<Arc<Clip>>,
    /// the ones that only touch the clips above
    transitions: Vec<Transition>,
}

/// takes clips off their tracks, along with the transitions that are only between them
fn lift(project: &mut Project, clips: &[ClipId]) -> Result<Vec<Lifted>, String> {
    let ids: HashSet<ClipId> = clips.iter().copied().collect();
    let tracks: Vec<TrackId> = project
        .sequences
        .iter()
        .flat_map(|s| s.tracks())
        .filter(|t| t.clips.iter().any(|c| ids.contains(&c.id)))
        .map(|t| t.id)
        .collect();
    let mut out = Vec::new();
    for id in tracks {
        let track = track_mut(project, id)?;
        let (taken, left) = std::mem::take(&mut track.clips)
            .into_iter()
            .partition(|c| ids.contains(&c.id));
        track.clips = left;
        let (between, others) = std::mem::take(&mut track.transitions)
            .into_iter()
            .partition(|t| {
                [t.from, t.to]
                    .into_iter()
                    .flatten()
                    .all(|c| ids.contains(&c))
            });
        track.transitions = others;
        out.push(Lifted {
            track: id,
            clips: taken,
            transitions: between,
        });
    }
    Ok(out)
}

/// a clip to add
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewClip {
    pub track: TrackId,
    /// where it goes. on video tracks it snaps to the nearest frame.
    pub start: Time,
    pub source: ClipSource,
    /// where in the source it starts
    #[serde(default)]
    pub source_in: Time,
    /// how long it lasts. none uses the rest of the source, or five seconds for things
    /// without a length.
    #[serde(default)]
    pub duration: Option<Time>,
    #[serde(default)]
    pub speed: Speed,
    /// none takes the name of the file or sequence
    #[serde(default)]
    pub name: Option<String>,
}

/// puts clips on tracks, over whatever is there
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AddClips {
    pub clips: Vec<NewClip>,
    /// links them, for a shot and its sound
    pub linked: bool,
}

/// the longest a clip could be from here, or none if there is no end
fn length_left(project: &Project, new: &NewClip) -> Option<Time> {
    let end = match new.source {
        // a nested sequence can be stretched past its end, but starts out as long as it is
        ClipSource::Sequence { sequence } => project.sequence(sequence).map(|s| s.duration()),
        _ => project.source_bounds(&new.source).map(|b| b.end()),
    }?;
    let part = if new.speed.reverse {
        new.source_in
    } else {
        end - new.source_in
    };
    new.speed.rate.unscale(part, Rounding::Floor)
}

fn build(project: &mut Project, new: &NewClip) -> Result<Clip, String> {
    let (sequence, kind) = project
        .track(new.track)
        .map(|(s, t)| (s.id, t.kind))
        .ok_or("That track is gone.")?;
    let rate = rate_of(project, sequence);
    let (name, missing) = match new.source {
        ClipSource::Media { media, .. } => (
            project.media(media).map(|m| m.name.clone()),
            "That file is not in the project any more.",
        ),
        ClipSource::Sequence { sequence } => (
            project.sequence(sequence).map(|s| s.name.clone()),
            "That sequence is gone.",
        ),
        ClipSource::Adjustment => (Some("Adjustment layer".to_owned()), ""),
    };
    let name = name.ok_or(missing)?;
    let left = length_left(project, new);
    let start = match kind {
        TrackKind::Video => rate.snap(new.start, Rounding::Nearest),
        TrackKind::Audio => new.start,
    };
    // a nested sequence shows nothing past its end, so it can be longer than it is
    let most = left.filter(|_| !matches!(new.source, ClipSource::Sequence { .. }));
    let duration = match new.duration {
        Some(d) if kind == TrackKind::Audio => most.map_or(d, |most| d.min(most)),
        // more than the source has left is cut to the whole frames that fit
        Some(d) => {
            let asked = rate.snap(d, Rounding::Nearest).max(rate.frame());
            match most {
                Some(most) if asked > most => rate.snap(most, Rounding::Floor),
                _ => asked,
            }
        }
        // a shot and its sound come out the same length
        None => rate.snap(left.unwrap_or(STILL_LENGTH), Rounding::Floor),
    };
    if !duration.is_positive() {
        return Err(format!(
            "{name} has less than one frame to show there. Pick an earlier in point."
        ));
    }
    Ok(Clip {
        id: ClipId(project.new_id()),
        name: new.name.clone().unwrap_or(name),
        start: start.max(Time::ZERO),
        duration,
        head: Time::ZERO,
        source: new.source.clone(),
        origin: new.source_in,
        speed: new.speed,
        enabled: true,
        link: None,
        params: ParamSet::new(),
        effects: Vec::new(),
    })
}

impl Edit for AddClips {
    const KIND: &'static str = "timeline.clip.add";
    const TITLE: &'static str = "Add clip";
    const DESCRIPTION: &'static str =
        "Put media, another sequence or an adjustment layer on the timeline, over what is there.";
    fn name(&self) -> String {
        match self.clips.first().map(|c| &c.source) {
            Some(ClipSource::Adjustment) => "Add adjustment layer".into(),
            Some(ClipSource::Sequence { .. }) => "Add sequence".into(),
            _ => Self::TITLE.to_owned(),
        }
    }
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let link = if self.linked && self.clips.len() > 1 {
            Some(LinkId(project.new_id()))
        } else {
            None
        };
        for new in &self.clips {
            let mut clip = build(project, new)?;
            clip.link = link;
            place(project, new.track, Arc::new(clip))?;
        }
        Ok(())
    }
}

/// deletes clips and leaves the gap
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RemoveClips {
    pub clips: Vec<ClipId>,
    pub alone: bool,
}

impl Edit for RemoveClips {
    const KIND: &'static str = "timeline.clip.remove";
    const TITLE: &'static str = "Delete clip";
    const DESCRIPTION: &'static str = "Delete clips and leave a gap where they were.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let (_, clips) = picked(project, &self.clips, self.alone)?;
        lift(project, &clips).map(|_| ())
    }
}

/// moves clips in time and between tracks, over whatever is there
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MoveClips {
    pub clips: Vec<ClipId>,
    pub by: Time,
    /// how many tracks up (more covers less) the ones on video tracks go
    pub video_tracks: i32,
    /// how many tracks down the ones on audio tracks go
    pub audio_tracks: i32,
    pub alone: bool,
}

impl Edit for MoveClips {
    const KIND: &'static str = "timeline.clip.move";
    const TITLE: &'static str = "Move clip";
    const DESCRIPTION: &'static str = "Move clips to another time or track, over what is there.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let (sequence, clips) = picked(project, &self.clips, self.alone)?;
        let first = clips
            .iter()
            .filter_map(|id| project.clip(*id))
            .map(|f| f.clip.start)
            .min()
            .unwrap_or(Time::ZERO);
        // nothing goes before the beginning, and shots stay on frame edges
        let mut by = self.by.max(-first);
        if any_picture(project, &clips) {
            let rate = rate_of(project, sequence);
            by = rate.snap(self.by, Rounding::Nearest);
            if by < -first {
                by = rate.snap(-first, Rounding::Ceil);
            }
        }
        let place_of = |project: &Project, id: TrackId| -> Result<TrackId, String> {
            let (s, t) = project.track(id).ok_or("That track is gone.")?;
            let tracks = s.tracks_of(t.kind);
            let steps = match t.kind {
                TrackKind::Video => self.video_tracks,
                TrackKind::Audio => self.audio_tracks,
            };
            tracks
                .iter()
                .position(|x| x.id == id)
                .and_then(|i| i.checked_add_signed(isize::try_from(steps).ok()?))
                .and_then(|i| tracks.get(i))
                .map(|x| x.id)
                .ok_or_else(|| "There is no track there. Add one first.".to_owned())
        };
        for lifted in lift(project, &clips)? {
            let to = place_of(project, lifted.track)?;
            for mut clip in lifted.clips {
                Arc::make_mut(&mut clip).start += by;
                place(project, to, clip)?;
            }
            track_mut(project, to)?
                .transitions
                .extend(lifted.transitions);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Edge {
    Start,
    End,
}

/// drags an edge of a clip. it goes as far as its neighbour and its source allow. linked
/// clips move the same edge by the same amount.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrimClip {
    pub clip: ClipId,
    pub edge: Edge,
    /// where on the sequence the edge should go
    pub to: Time,
    #[serde(default)]
    pub alone: bool,
}

impl Edit for TrimClip {
    const KIND: &'static str = "timeline.clip.trim";
    const TITLE: &'static str = "Trim clip";
    const DESCRIPTION: &'static str = "Move the start or the end of a clip.";
    fn name(&self) -> String {
        match self.edge {
            Edge::Start => "Trim start".into(),
            Edge::End => "Trim end".into(),
        }
    }
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let (sequence, clips) = picked(project, &[self.clip], self.alone)?;
        let rate = rate_of(project, sequence);
        let edge_of = |c: &Clip| match self.edge {
            Edge::Start => c.start,
            Edge::End => c.end(),
        };
        let mut by = project
            .clip(self.clip)
            .map(|f| self.to - edge_of(f.clip))
            .unwrap_or_default();
        for id in &clips {
            if let Some((low, high)) = trim_room(project, *id, self.edge) {
                by = by.max(low).min(high);
            }
        }
        if any_picture(project, &clips) {
            // staying put is always allowed, so rounding towards it is too
            let near = rate.snap(by, Rounding::Nearest);
            let fits = clips.iter().all(|id| {
                trim_room(project, *id, self.edge).is_none_or(|(a, b)| near >= a && near <= b)
            });
            by = if fits {
                near
            } else if by.is_negative() {
                rate.snap(by, Rounding::Ceil)
            } else {
                rate.snap(by, Rounding::Floor)
            };
        }
        for id in clips {
            let Some(clip) = project.clip_mut(id) else {
                continue;
            };
            let to = edge_of(clip) + by;
            match self.edge {
                Edge::Start => clip.trim_start(to),
                Edge::End => clip.trim_end(to),
            }
        }
        Ok(())
    }
}

/// how far an edge of a clip can move each way: up to its neighbour, as long as its source
/// lasts, and never closer to its other edge than a frame (a sample for sound)
pub fn trim_room(project: &Project, id: ClipId, edge: Edge) -> Option<(Time, Time)> {
    let found = project.clip(id)?;
    let (clip, clips) = (found.clip, &found.track.clips);
    let i = found.track.index_of(id)?;
    let settings = &found.sequence.settings;
    let least = match found.track.kind {
        TrackKind::Video => settings.frame_rate.frame(),
        TrackKind::Audio => settings.sample_rate.time_of(1),
    };
    let shrink = (clip.duration - least).max(Time::ZERO);
    let limits = clip.content_limits(project.source_bounds(&clip.source));
    Some(match edge {
        Edge::Start => {
            let before = i
                .checked_sub(1)
                .and_then(|i| clips.get(i))
                .map_or(Time::ZERO, |c| c.end());
            let low = (before - clip.start).max(limits.start - clip.head);
            (low.min(Time::ZERO), shrink)
        }
        Edge::End => {
            let more = limits.end() - clip.tail();
            let high = match clips.get(i + 1) {
                Some(next) => more.min(next.start - clip.end()),
                None => more,
            };
            (-shrink, high.max(Time::ZERO))
        }
    })
}

/// cuts clips in two at a time
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SplitClips {
    pub clips: Vec<ClipId>,
    pub at: Time,
    pub alone: bool,
}

impl Edit for SplitClips {
    const KIND: &'static str = "timeline.clip.split";
    const TITLE: &'static str = "Split clip";
    const DESCRIPTION: &'static str = "Cut clips in two at a moment.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let (sequence, clips) = picked(project, &self.clips, self.alone)?;
        let at = if any_picture(project, &clips) {
            rate_of(project, sequence).snap(self.at, Rounding::Nearest)
        } else {
            self.at
        };
        let cut: Vec<(TrackId, ClipId, Option<LinkId>)> = clips
            .iter()
            .filter_map(|id| project.clip(*id))
            .filter(|f| f.clip.start < at && at < f.clip.end())
            .map(|f| (f.track.id, f.clip.id, f.clip.link))
            .collect();
        if cut.is_empty() {
            return Err("There is no clip to split there. Move the playhead over one.".into());
        }
        // what comes after the cut is linked among itself from now on
        let mut links: BTreeMap<LinkId, LinkId> = BTreeMap::new();
        for link in cut.iter().filter_map(|(_, _, link)| *link) {
            links
                .entry(link)
                .or_insert_with(|| LinkId(project.new_id()));
        }
        for (track, id, _) in cut {
            let mut ids = project.ids();
            let t = track_mut(project, track)?;
            if let Some(i) = t.index_of(id) {
                let right = Arc::make_mut(&mut t.clips[i]).split(at, &mut ids);
                hand_over(&mut t.transitions, id, right.id);
                t.clips.insert(i + 1, Arc::new(right));
            }
            project.next_id = ids.next;
        }
        let after: Vec<(ClipId, LinkId)> = project
            .sequence(sequence)
            .into_iter()
            .flat_map(|s| s.tracks())
            .flat_map(|t| &t.clips)
            .filter(|c| c.start >= at)
            .filter_map(|c| Some((c.id, *links.get(&c.link?)?)))
            .collect();
        for (id, link) in after {
            if let Some(clip) = project.clip_mut(id) {
                clip.link = Some(link);
            }
        }
        Ok(())
    }
}

/// changes how fast clips play. they keep the part of their source they use, so they get
/// longer or shorter, up to the next clip.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetSpeed {
    pub clips: Vec<ClipId>,
    /// zero freezes the frame the clip starts on, and leaves its sound alone
    pub rate: Ratio,
    #[serde(default)]
    pub reverse: bool,
    #[serde(default)]
    pub alone: bool,
}

impl Edit for SetSpeed {
    const KIND: &'static str = "timeline.clip.set_speed";
    const TITLE: &'static str = "Change speed";
    const DESCRIPTION: &'static str = "Play clips faster, slower, backwards or frozen.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        if !rate_is_allowed(self.rate) {
            return Err(format!(
                "Pick a speed from 0.1 to {} percent, or 0 for a freeze frame.",
                MAX_RATE * 100
            ));
        }
        let (sequence, mut clips) = picked(project, &self.clips, self.alone)?;
        let speed = Speed {
            rate: self.rate,
            reverse: self.reverse && !self.rate.is_zero(),
        };
        clips.retain(|id| {
            project.clip(*id).is_some_and(|f| {
                f.clip.source != ClipSource::Adjustment
                    && !(speed.is_freeze() && f.track.kind == TrackKind::Audio)
            })
        });
        if clips.is_empty() {
            return Err("Those clips have no speed to change.".into());
        }
        let rate = rate_of(project, sequence);
        for id in clips {
            let room = project
                .clip(id)
                .and_then(|f| f.track.clips.get(f.track.index_of(id)? + 1))
                .map(|next| next.start);
            let Some(clip) = project.clip_mut(id) else {
                continue;
            };
            if clip.speed == speed {
                continue;
            }
            let used = clip.source_range().duration;
            let frozen = clip.speed.is_freeze();
            clip.retime(speed);
            if !frozen && let Some(d) = speed.rate.unscale(used, Rounding::Floor) {
                clip.duration = rate.snap(d, Rounding::Floor).max(rate.frame());
            }
            if let Some(room) = room {
                clip.duration = clip.duration.min(room - clip.start);
            }
            let clip = clip.clone();
            let limits = clip.content_limits(project.source_bounds(&clip.source));
            if clip.tail() > limits.end() {
                // a frozen frame set going again, or a clip that ran out of source
                let fits = rate.snap(limits.end(), Rounding::Floor);
                if !fits.is_positive() {
                    return Err(format!(
                        "{} would be shorter than one frame at that speed.",
                        clip.name
                    ));
                }
                if let Some(clip) = project.clip_mut(id) {
                    clip.duration = fits;
                }
            }
        }
        Ok(())
    }
}

/// renames clips, or turns them on and off
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SetClips {
    pub clips: Vec<ClipId>,
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub alone: bool,
}

impl Edit for SetClips {
    const KIND: &'static str = "timeline.clip.set";
    const TITLE: &'static str = "Change clip";
    const DESCRIPTION: &'static str = "Rename clips or turn them on and off.";
    fn name(&self) -> String {
        match (&self.name, self.enabled) {
            (Some(_), None) => "Rename clip".into(),
            (None, Some(true)) => "Turn clip on".into(),
            (None, Some(false)) => "Turn clip off".into(),
            _ => Self::TITLE.to_owned(),
        }
    }
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let (_, clips) = picked(project, &self.clips, self.alone)?;
        let name = self.name.as_deref().map(str::trim);
        if name == Some("") {
            return Err("Type a name first.".into());
        }
        for id in clips {
            if let Some(clip) = project.clip_mut(id) {
                if let Some(name) = name {
                    name.clone_into(&mut clip.name);
                }
                clip.enabled = self.enabled.unwrap_or(clip.enabled);
            }
        }
        Ok(())
    }
}

/// makes clips move, trim and split together
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LinkClips {
    pub clips: Vec<ClipId>,
}

impl Edit for LinkClips {
    const KIND: &'static str = "timeline.clip.link";
    const TITLE: &'static str = "Link clips";
    const DESCRIPTION: &'static str = "Make clips move, trim and split together.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let (_, clips) = picked(project, &self.clips, true)?;
        if clips.len() < 2 {
            return Err("Pick two or more clips to link.".into());
        }
        let link = LinkId(project.new_id());
        for id in clips {
            if let Some(clip) = project.clip_mut(id) {
                clip.link = Some(link);
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UnlinkClips {
    pub clips: Vec<ClipId>,
}

impl Edit for UnlinkClips {
    const KIND: &'static str = "timeline.clip.unlink";
    const TITLE: &'static str = "Unlink clips";
    const DESCRIPTION: &'static str = "Let linked clips be edited one by one.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let (_, clips) = picked(project, &self.clips, false)?;
        for id in clips {
            if let Some(clip) = project.clip_mut(id) {
                clip.link = None;
            }
        }
        Ok(())
    }
}

/// moves clips into a new sequence and puts that in their place
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct NestClips {
    pub clips: Vec<ClipId>,
    pub name: Option<String>,
    pub alone: bool,
}

impl Edit for NestClips {
    const KIND: &'static str = "timeline.clip.nest";
    const TITLE: &'static str = "Nest clips";
    const DESCRIPTION: &'static str = "Move clips into a sequence of their own, used as one clip.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let (outer, clips) = picked(project, &self.clips, self.alone)?;
        let settings = project
            .sequence(outer)
            .map(|s| s.settings.clone())
            .ok_or("That sequence is gone.")?;
        let rate = settings.frame_rate;
        let ranges: Vec<TimeRange> = clips
            .iter()
            .filter_map(|id| project.clip(*id))
            .map(|f| f.clip.range())
            .collect();
        let start = ranges.iter().map(|r| r.start).min().unwrap_or_default();
        let end = ranges.iter().map(|r| r.end()).max().unwrap_or_default();
        // whole frames around all of it, so shots inside stay on frame edges
        let range = TimeRange::between(
            rate.snap(start, Rounding::Floor),
            rate.snap(end, Rounding::Ceil),
        );
        let lifted = lift(project, &clips)?;
        let used: BTreeSet<TrackId> = lifted.iter().map(|l| l.track).collect();
        let of_kind = |project: &Project, kind: TrackKind| -> Vec<TrackId> {
            project
                .sequence(outer)
                .into_iter()
                .flat_map(|s| s.tracks_of(kind))
                .map(|t| t.id)
                .filter(|id| used.contains(id))
                .collect()
        };
        let kinds = [TrackKind::Video, TrackKind::Audio];
        let from = kinds.map(|kind| of_kind(project, kind));
        let name = match self.name.as_deref().map(str::trim) {
            Some(name) if !name.is_empty() => name.to_owned(),
            _ => fresh_sequence_name(project, "Nested sequence"),
        };
        let counts = [from[0].len() as u32, from[1].len() as u32];
        let inner = add_sequence(project, name.clone(), settings, counts)?;
        for taken in lifted {
            let sequence = sequence_mut(project, inner)?;
            for (kind, from) in kinds.iter().zip(&from) {
                let Some(i) = from.iter().position(|t| *t == taken.track) else {
                    continue;
                };
                let track = Arc::make_mut(&mut sequence.tracks_of_mut(*kind)[i]);
                track.clips = taken
                    .clips
                    .iter()
                    .map(|clip| {
                        let mut clip = clip.clone();
                        Arc::make_mut(&mut clip).start -= range.start;
                        clip
                    })
                    .collect();
                track.transitions.clone_from(&taken.transitions);
            }
        }
        let link = LinkId(project.new_id());
        let both = from.iter().all(|t| !t.is_empty());
        for track in from.iter().filter_map(|tracks| tracks.first()) {
            let blocked = project
                .track(*track)
                .filter(|(_, t)| !t.clips_in(range).is_empty())
                .map(|(s, _)| s.track_label(*track));
            if let Some(label) = blocked {
                return Err(format!(
                    "Other clips on {label} are in between. Pick those too, or move them first."
                ));
            }
            let mut clip = build(
                project,
                &NewClip {
                    track: *track,
                    start: range.start,
                    source: ClipSource::Sequence { sequence: inner },
                    source_in: Time::ZERO,
                    duration: Some(range.duration),
                    speed: Speed::NORMAL,
                    name: Some(name.clone()),
                },
            )?;
            clip.link = both.then_some(link);
            place(project, *track, Arc::new(clip))?;
        }
        Ok(())
    }
}
