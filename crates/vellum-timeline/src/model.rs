//! the project: media, sequences, tracks, clips, transitions and effects.
//!
//! everything big sits behind an `Arc`, down to the single clip. copying a whole project is
//! then a handful of pointer copies, which is what makes undo exact and cheap, and lets the
//! playback engine keep a snapshot of its own while editing goes on.
//!
//! every id comes from one counter, so an id names one thing in the whole project whatever
//! it is, and never comes back after that thing is deleted.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vellum_gpu::{ColorSpace, WorkingSpace};

use crate::params::{ParamSet, clip_specs, node_specs, values_at};
use crate::time::{FrameRate, MAX_TIME, Ratio, Rounding, SampleRate, Time, TimeRange};

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident),+ $(,)?) => {$(
        $(#[$doc])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS,
        )]
        #[serde(transparent)]
        #[ts(export)]
        pub struct $name(pub u32);
    )+};
}

ids!(
    MediaId,
    SequenceId,
    TrackId,
    ClipId,
    /// shared by clips that move, trim and split together, like a shot and its sound
    LinkId,
    TransitionId,
    EffectId,
    MarkerId,
);

/// the document: everything one `.vellum` timeline project holds
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Project {
    /// empty once the project has a file, which then names it
    pub title: String,
    pub media: Vec<Arc<MediaItem>>,
    pub sequences: Vec<Arc<Sequence>>,
    /// the next unused id
    pub next_id: u32,
    /// the file still being read in the background, if any
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loading: Option<String>,
}

/// a file in the project, with the name it goes by there
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MediaItem {
    pub id: MediaId,
    pub name: String,
    pub file: MediaFile,
}

/// what the timeline needs to know about a file
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MediaFile {
    pub path: String,
    /// none for still pictures, which last as long as you like
    #[serde(default)]
    pub duration: Option<Time>,
    #[serde(default)]
    pub video: Option<MediaVideo>,
    /// one entry per audio stream
    #[serde(default)]
    pub audio: Vec<MediaAudio>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MediaVideo {
    /// upright size
    pub width: u32,
    pub height: u32,
    /// none for still pictures. an average when the rate varies.
    #[serde(default)]
    pub frame_rate: Option<FrameRate>,
    /// frame times must come from the file's frame index, not from the rate
    #[serde(default)]
    pub variable_frame_rate: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MediaAudio {
    pub sample_rate: SampleRate,
    pub channels: u32,
}

impl MediaFile {
    pub fn is_still(&self) -> bool {
        self.video.is_some() && self.duration.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Sequence {
    pub id: SequenceId,
    pub name: String,
    pub settings: SequenceSettings,
    /// bottom to top: V1 first, later tracks cover earlier ones
    #[serde(default)]
    pub video: Vec<Arc<Track>>,
    /// A1 first. they are mixed, so their order is only how they are shown.
    #[serde(default)]
    pub audio: Vec<Arc<Track>>,
    /// in order of time
    #[serde(default)]
    pub markers: Vec<Marker>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SequenceSettings {
    pub width: u32,
    pub height: u32,
    pub frame_rate: FrameRate,
    pub sample_rate: SampleRate,
    #[serde(default)]
    pub color: SequenceColor,
    /// show drop frame timecode, at rates that have it
    #[serde(default)]
    pub drop_frame: bool,
    /// the frame number the first frame's timecode shows, eg an hour in for broadcast
    #[serde(default)]
    #[ts(type = "number")]
    pub first_frame: i64,
}

impl Default for SequenceSettings {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            frame_rate: FrameRate::FPS_30,
            sample_rate: SampleRate::HZ_48000,
            color: SequenceColor::default(),
            drop_frame: false,
            first_frame: 0,
        }
    }
}

impl SequenceSettings {
    /// settings that fit a file: its size, its rate (or the nearest a sequence can have) and
    /// its sample rate. anything the file does not say keeps its default.
    pub fn for_media(media: &MediaFile) -> Self {
        let mut s = Self::default();
        if let Some(video) = &media.video {
            (s.width, s.height) = (video.width.max(1), video.height.max(1));
            if let Some(rate) = video.frame_rate {
                s.frame_rate = rate.nearest_exact();
                s.drop_frame = s.frame_rate.has_drop_frame();
            }
        }
        if let Some(audio) = media.audio.first().filter(|a| a.sample_rate.is_exact()) {
            s.sample_rate = audio.sample_rate;
        }
        s
    }
}

/// where a sequence does its maths, and what its picture is made for
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SequenceColor {
    /// clips are converted into this and blended, scaled and graded in it
    pub working: WorkingSpace,
    /// the space the finished picture is delivered in
    pub output: ColorSpace,
}

impl Default for SequenceColor {
    fn default() -> Self {
        Self {
            working: WorkingSpace::LINEAR_SRGB,
            output: ColorSpace::REC709,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TrackKind {
    Video,
    Audio,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Track {
    pub id: TrackId,
    pub kind: TrackKind,
    /// none shows as V1, A2 and so on, following the order
    #[serde(default)]
    pub name: Option<String>,
    /// off hides a video track and mutes an audio track
    pub enabled: bool,
    #[serde(default)]
    pub locked: bool,
    /// while any audio track is solo, only solo ones are heard
    #[serde(default)]
    pub solo: bool,
    /// in order of time, never overlapping
    #[serde(default)]
    pub clips: Vec<Arc<Clip>>,
    /// in order of time
    #[serde(default)]
    pub transitions: Vec<Transition>,
}

/// what a clip shows or plays
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", tag = "type")]
#[ts(export)]
pub enum ClipSource {
    /// a file: its picture on a video track, one of its audio streams on an audio track
    Media {
        media: MediaId,
        #[serde(default)]
        stream: u32,
    },
    /// another sequence, played live: its picture on a video track, its mix on an audio one
    Sequence { sequence: SequenceId },
    /// nothing of its own. its effects change everything on the tracks below it.
    Adjustment,
}

/// how fast a clip runs through its source
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Speed {
    /// seconds of source per second of sequence. zero is a freeze frame.
    pub rate: Ratio,
    #[serde(default)]
    pub reverse: bool,
}

impl Speed {
    pub const NORMAL: Speed = Speed::forward(Ratio::ONE);

    pub const fn forward(rate: Ratio) -> Self {
        Self {
            rate,
            reverse: false,
        }
    }

    pub const fn is_freeze(self) -> bool {
        self.rate.is_zero()
    }
}

/// a stretch of something on a track.
///
/// a clip has a clock of its own, its content time. `start` and `duration` say where the
/// clip sits in the sequence; `head` says what its clock reads there. the clock runs at the
/// sequence's pace, whatever the clip's speed is. keyframes sit on that clock, and `origin`
/// is the point of the source it reads zero at.
///
/// that makes trimming and splitting exact: they only change `start`, `duration` and
/// `head`, so every moment that is left still shows the same source and the same keyframed
/// values, bit for bit, at any speed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Clip {
    pub id: ClipId,
    pub name: String,
    pub start: Time,
    pub duration: Time,
    #[serde(default)]
    pub head: Time,
    pub source: ClipSource,
    #[serde(default)]
    pub origin: Time,
    #[serde(default)]
    pub speed: Speed,
    pub enabled: bool,
    #[serde(default)]
    pub link: Option<LinkId>,
    /// position, opacity, volume and the like, see [`clip_specs`]
    #[serde(default)]
    pub params: ParamSet,
    /// applied from first to last, before `params`
    #[serde(default)]
    pub effects: Vec<Effect>,
}

impl Clip {
    pub fn range(&self) -> TimeRange {
        TimeRange::new(self.start, self.duration)
    }

    pub fn end(&self) -> Time {
        self.start + self.duration
    }

    /// what the clip's clock reads at a time of the sequence
    pub fn content_time(&self, t: Time) -> Time {
        self.head + (t - self.start)
    }

    /// what the clip's clock reads at its end
    pub fn tail(&self) -> Time {
        self.head + self.duration
    }

    /// the moment of the source shown at a content time.
    ///
    /// the exact answer can fall between two ticks. it is rounded so that it stays on the
    /// same side of every source frame edge, which are whole ticks, so the frame is always
    /// the right one. played backwards, a moment shows the frame that ends there.
    pub fn source_time(&self, content: Time) -> Time {
        let Speed { rate, reverse } = self.speed;
        let run = rate.scale(content, Rounding::Floor);
        if rate.is_zero() {
            self.origin
        } else if reverse {
            self.origin - run - Time::TICK
        } else {
            self.origin + run
        }
    }

    /// the part of the source read between two content times, whole ticks outwards
    pub fn source_span(&self, from: Time, to: Time) -> TimeRange {
        let Speed { rate, reverse } = self.speed;
        if rate.is_zero() {
            // one frozen instant
            return TimeRange::new(self.origin, Time::TICK);
        }
        let (floor, ceil) = (
            |t| rate.scale(t, Rounding::Floor),
            |t| rate.scale(t, Rounding::Ceil),
        );
        if reverse {
            TimeRange::between(self.origin - ceil(to), self.origin - floor(from))
        } else {
            TimeRange::between(self.origin + floor(from), self.origin + ceil(to))
        }
    }

    /// the part of the source the clip uses
    pub fn source_range(&self) -> TimeRange {
        self.source_span(self.head, self.tail())
    }

    /// how far the clip's clock can run each way before it leaves `source`, the stretch of
    /// time its source has. none means the source never ends.
    pub fn content_limits(&self, source: Option<TimeRange>) -> TimeRange {
        let Speed { rate, reverse } = self.speed;
        let everything = TimeRange::between(-MAX_TIME, MAX_TIME);
        let Some(source) = source else {
            return everything;
        };
        let (before, after) = if reverse {
            (self.origin - source.end(), self.origin - source.start)
        } else {
            (source.start - self.origin, source.end() - self.origin)
        };
        match (
            rate.unscale(before, Rounding::Ceil),
            rate.unscale(after, Rounding::Floor),
        ) {
            (Some(a), Some(b)) => {
                TimeRange::between(a.max(everything.start), b.min(everything.end()))
            }
            _ => everything,
        }
    }

    /// moves the start edge, leaving everything after it where it is
    pub fn trim_start(&mut self, to: Time) {
        let by = to - self.start;
        self.start = to;
        self.head += by;
        self.duration -= by;
    }

    /// moves the end edge
    pub fn trim_end(&mut self, to: Time) {
        self.duration = to - self.start;
    }

    /// cuts the clip in two at a time inside it. this one keeps the first part. the second
    /// is a clip of its own, so it and its effects get new ids.
    pub(crate) fn split(&mut self, at: Time, ids: &mut Ids) -> Clip {
        let mut right = self.clone();
        right.id = ClipId(ids.take());
        for effect in &mut right.effects {
            effect.id = EffectId(ids.take());
        }
        right.trim_start(at);
        self.trim_end(at);
        right
    }

    /// changes the speed so the clip still starts (or, reversed, ends up) on the same part
    /// of its source, and winds its clock back to zero. the length is left alone.
    pub fn retime(&mut self, speed: Speed) {
        if speed == self.speed {
            return;
        }
        let used = self.source_range();
        let shown = self.source_time(self.head);
        self.origin = if speed.is_freeze() {
            shown
        } else if speed.reverse {
            used.end()
        } else {
            used.start
        };
        self.speed = speed;
        let back = -self.head;
        self.head = Time::ZERO;
        for value in self.params.values_mut() {
            value.shift(back);
        }
        for value in self.effects.iter_mut().flat_map(|e| e.params.values_mut()) {
            value.shift(back);
        }
    }

    /// the built in parameters at a time of the sequence, only those that were changed
    pub fn params_at(&self, t: Time) -> vellum_gpu::params::ParamMap {
        values_at(&self.params, self.content_time(t))
    }
}

/// an effect on a clip: a render node (or, on audio, a processor) and its settings
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Effect {
    pub id: EffectId,
    /// the node, eg `effect.gaussian_blur`. one this version does not have is kept and
    /// skipped.
    pub kind: String,
    pub enabled: bool,
    #[serde(default)]
    pub params: ParamSet,
}

/// a change from one clip to the next, or a fade at one clip's edge.
///
/// clips never overlap on a track, so a transition sits over the cut: the outgoing clip
/// plays on for `after` past its end and the incoming one starts `before` early, using
/// source the cut hides. both must have that much to spare.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Transition {
    pub id: TransitionId,
    /// the node that draws it, eg `transition.dissolve`
    pub kind: String,
    /// the outgoing clip. none fades in from nothing.
    #[serde(default)]
    pub from: Option<ClipId>,
    /// the incoming clip. none fades out to nothing.
    #[serde(default)]
    pub to: Option<ClipId>,
    /// how much of it lies before the cut
    pub before: Time,
    /// and after
    pub after: Time,
    /// keyframes count from where the transition starts
    #[serde(default)]
    pub params: ParamSet,
}

impl Transition {
    pub fn duration(&self) -> Time {
        self.before + self.after
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MarkerColor {
    #[default]
    Green,
    Cyan,
    Blue,
    Purple,
    Pink,
    Red,
    Orange,
    Yellow,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Marker {
    pub id: MarkerId,
    pub time: Time,
    /// zero marks a moment, more marks a stretch
    #[serde(default)]
    pub duration: Time,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub color: MarkerColor,
}

impl Track {
    pub fn new(id: TrackId, kind: TrackKind) -> Self {
        Self {
            id,
            kind,
            name: None,
            enabled: true,
            locked: false,
            solo: false,
            clips: Vec::new(),
            transitions: Vec::new(),
        }
    }

    pub fn end(&self) -> Time {
        self.clips.last().map_or(Time::ZERO, |c| c.end())
    }

    pub fn index_of(&self, id: ClipId) -> Option<usize> {
        self.clips.iter().position(|c| c.id == id)
    }

    pub fn clip(&self, id: ClipId) -> Option<&Arc<Clip>> {
        self.clips.iter().find(|c| c.id == id)
    }

    /// the clip playing at a time
    pub fn clip_at(&self, t: Time) -> Option<&Arc<Clip>> {
        let after = self.clips.partition_point(|c| c.start <= t);
        self.clips[..after].last().filter(|c| t < c.end())
    }

    /// the clips that share any time with a range
    pub fn clips_in(&self, range: TimeRange) -> &[Arc<Clip>] {
        let from = self.clips.partition_point(|c| c.end() <= range.start);
        let to = self.clips.partition_point(|c| c.start < range.end());
        &self.clips[from..to.max(from)]
    }

    /// where a transition sits, if its clips are still there
    pub fn transition_range(&self, t: &Transition) -> Option<TimeRange> {
        let cut = match (t.from, t.to) {
            (_, Some(to)) => self.clip(to)?.start,
            (Some(from), None) => self.clip(from)?.end(),
            (None, None) => return None,
        };
        Some(TimeRange::between(cut - t.before, cut + t.after))
    }

    /// the transition running at a time
    pub fn transition_at(&self, time: Time) -> Option<&Transition> {
        self.transitions
            .iter()
            .find(|t| self.transition_range(t).is_some_and(|r| r.contains(time)))
    }

    /// puts a clip in its place. the caller has made room for it.
    pub(crate) fn insert(&mut self, clip: Arc<Clip>) {
        let at = self.clips.partition_point(|c| c.start < clip.start);
        self.clips.insert(at, clip);
    }
}

impl Sequence {
    /// when the last clip ends
    pub fn duration(&self) -> Time {
        self.tracks().map(|t| t.end()).max().unwrap_or(Time::ZERO)
    }

    /// every track, video first
    pub fn tracks(&self) -> impl Iterator<Item = &Arc<Track>> {
        self.video.iter().chain(&self.audio)
    }

    pub fn tracks_of(&self, kind: TrackKind) -> &Vec<Arc<Track>> {
        match kind {
            TrackKind::Video => &self.video,
            TrackKind::Audio => &self.audio,
        }
    }

    pub fn tracks_of_mut(&mut self, kind: TrackKind) -> &mut Vec<Arc<Track>> {
        match kind {
            TrackKind::Video => &mut self.video,
            TrackKind::Audio => &mut self.audio,
        }
    }

    pub fn track(&self, id: TrackId) -> Option<&Arc<Track>> {
        self.tracks().find(|t| t.id == id)
    }

    /// V1, A2, or the name the track was given
    pub fn track_label(&self, id: TrackId) -> String {
        for (kind, letter) in [(TrackKind::Video, 'V'), (TrackKind::Audio, 'A')] {
            if let Some(i) = self.tracks_of(kind).iter().position(|t| t.id == id) {
                return self.tracks_of(kind)[i]
                    .name
                    .clone()
                    .unwrap_or_else(|| format!("{letter}{}", i + 1));
            }
        }
        "that track".to_owned()
    }

    /// true if an audio track can be heard, with solo taken into account
    pub fn is_heard(&self, track: &Track) -> bool {
        track.enabled && (track.solo || !self.audio.iter().any(|t| t.solo))
    }
}

/// a clip and where it is
#[derive(Debug, Clone, Copy)]
pub struct Found<'a> {
    pub sequence: &'a Arc<Sequence>,
    pub track: &'a Arc<Track>,
    pub clip: &'a Arc<Clip>,
}

/// something with parameters. ids are unique in a project, so this is a full address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", tag = "type")]
#[ts(export)]
pub enum ParamOwner {
    Clip { clip: ClipId },
    Effect { effect: EffectId },
    Transition { transition: TransitionId },
}

/// hands out new ids while part of the project is borrowed. put `next` back afterwards.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ids {
    pub next: u32,
}

impl Ids {
    pub fn take(&mut self) -> u32 {
        let id = self.next;
        self.next = self.next.saturating_add(1);
        id
    }
}

impl Project {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            next_id: 1,
            ..Self::default()
        }
    }

    pub(crate) fn ids(&self) -> Ids {
        Ids {
            next: self.next_id.max(1),
        }
    }

    pub(crate) fn new_id(&mut self) -> u32 {
        let mut ids = self.ids();
        let id = ids.take();
        self.next_id = ids.next;
        id
    }

    pub fn media(&self, id: MediaId) -> Option<&Arc<MediaItem>> {
        self.media.iter().find(|m| m.id == id)
    }

    pub fn sequence(&self, id: SequenceId) -> Option<&Arc<Sequence>> {
        self.sequences.iter().find(|s| s.id == id)
    }

    pub fn track(&self, id: TrackId) -> Option<(&Arc<Sequence>, &Arc<Track>)> {
        self.sequences
            .iter()
            .find_map(|s| s.track(id).map(|t| (s, t)))
    }

    pub fn clip(&self, id: ClipId) -> Option<Found<'_>> {
        self.clips().find(|f| f.clip.id == id)
    }

    /// every clip of every sequence
    pub fn clips(&self) -> impl Iterator<Item = Found<'_>> {
        self.sequences.iter().flat_map(|sequence| {
            sequence.tracks().flat_map(move |track| {
                track.clips.iter().map(move |clip| Found {
                    sequence,
                    track,
                    clip,
                })
            })
        })
    }

    pub(crate) fn sequence_mut(&mut self, id: SequenceId) -> Option<&mut Sequence> {
        self.sequences
            .iter_mut()
            .find(|s| s.id == id)
            .map(Arc::make_mut)
    }

    pub(crate) fn track_mut(&mut self, id: TrackId) -> Option<&mut Track> {
        // look first, so only the sequence that holds the track is copied
        let (sequence, kind) = self.track(id).map(|(s, t)| (s.id, t.kind))?;
        self.sequence_mut(sequence)?
            .tracks_of_mut(kind)
            .iter_mut()
            .find(|t| t.id == id)
            .map(Arc::make_mut)
    }

    pub(crate) fn clip_mut(&mut self, id: ClipId) -> Option<&mut Clip> {
        let track = self.clip(id)?.track.id;
        self.track_mut(track)?
            .clips
            .iter_mut()
            .find(|c| c.id == id)
            .map(Arc::make_mut)
    }

    /// the stretch of time a source has, or none if it goes on for ever. a nested sequence
    /// has a beginning but no end: it can grow and shrink, and shows nothing past its last
    /// clip.
    pub fn source_bounds(&self, source: &ClipSource) -> Option<TimeRange> {
        match source {
            ClipSource::Media { media, .. } => self
                .media(*media)
                .and_then(|m| m.file.duration)
                .map(|d| TimeRange::new(Time::ZERO, d)),
            ClipSource::Sequence { .. } => Some(TimeRange::between(Time::ZERO, MAX_TIME)),
            ClipSource::Adjustment => None,
        }
    }

    /// the clip an effect is on
    pub fn effect(&self, id: EffectId) -> Option<(Found<'_>, &Effect)> {
        self.clips()
            .find_map(|f| f.clip.effects.iter().find(|e| e.id == id).map(|e| (f, e)))
    }

    pub fn transition(&self, id: TransitionId) -> Option<(&Arc<Track>, &Transition)> {
        self.sequences
            .iter()
            .flat_map(|s| s.tracks())
            .find_map(|t| t.transitions.iter().find(|x| x.id == id).map(|x| (t, x)))
    }

    /// the track something with parameters is on, and what its parameters are. no specs
    /// means a node this version does not know.
    pub fn param_owner(
        &self,
        owner: ParamOwner,
    ) -> Option<(TrackId, &ParamSet, Option<&'static [vellum_gpu::ParamSpec]>)> {
        match owner {
            ParamOwner::Clip { clip } => {
                let f = self.clip(clip)?;
                Some((f.track.id, &f.clip.params, Some(clip_specs(f.track.kind))))
            }
            ParamOwner::Effect { effect } => {
                let (f, e) = self.effect(effect)?;
                Some((f.track.id, &e.params, node_specs(&e.kind)))
            }
            ParamOwner::Transition { transition } => {
                let (track, t) = self.transition(transition)?;
                Some((track.id, &t.params, node_specs(&t.kind)))
            }
        }
    }

    pub(crate) fn params_mut(&mut self, owner: ParamOwner) -> Option<&mut ParamSet> {
        match owner {
            ParamOwner::Clip { clip } => Some(&mut self.clip_mut(clip)?.params),
            ParamOwner::Effect { effect } => {
                let clip = self.effect(effect)?.0.clip.id;
                self.clip_mut(clip)?
                    .effects
                    .iter_mut()
                    .find(|e| e.id == effect)
                    .map(|e| &mut e.params)
            }
            ParamOwner::Transition { transition } => {
                let track = self.transition(transition)?.0.id;
                self.track_mut(track)?
                    .transitions
                    .iter_mut()
                    .find(|t| t.id == transition)
                    .map(|t| &mut t.params)
            }
        }
    }
}
