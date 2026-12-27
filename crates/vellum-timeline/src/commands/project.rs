//! commands for the media list, sequences, tracks and markers.

use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use vellum_core::files::display_name;

use super::Edit;
use crate::model::{
    ClipSource, Marker, MarkerColor, MarkerId, MediaFile, MediaId, MediaItem, Project, Sequence,
    SequenceId, SequenceSettings, Track, TrackId, TrackKind,
};
use crate::time::Time;

/// a trimmed name, or an error if there is nothing left of it
fn named(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Type a name first.".into());
    }
    Ok(name.to_owned())
}

pub(super) fn sequence_mut(project: &mut Project, id: SequenceId) -> Result<&mut Sequence, String> {
    project
        .sequence_mut(id)
        .ok_or_else(|| "That sequence is gone.".to_owned())
}

pub(super) fn track_mut(project: &mut Project, id: TrackId) -> Result<&mut Track, String> {
    project
        .track_mut(id)
        .ok_or_else(|| "That track is gone.".to_owned())
}

/// refuses to change what is on a locked track
pub(super) fn unlocked(project: &Project, id: TrackId) -> Result<(), String> {
    match project.track(id) {
        None => Err("That track is gone.".into()),
        Some((sequence, track)) if track.locked => Err(format!(
            "{} is locked. Unlock it first.",
            sequence.track_label(id)
        )),
        Some(_) => Ok(()),
    }
}

/// "Clip", then "Clip 2" and so on, whichever is free
fn fresh_name<'a>(base: &str, taken: impl Iterator<Item = &'a str> + Clone) -> String {
    let free = |name: &str| !taken.clone().any(|t| t == name);
    if free(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|name| free(name))
        .unwrap_or_else(|| base.to_owned())
}

pub(super) fn fresh_sequence_name(project: &Project, base: &str) -> String {
    fresh_name(base, project.sequences.iter().map(|s| s.name.as_str()))
}

/// adds files to the project. a file that is already in it is not added twice.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AddMedia {
    pub files: Vec<MediaFile>,
}

impl Edit for AddMedia {
    const KIND: &'static str = "timeline.media.add";
    const TITLE: &'static str = "Import media";
    const DESCRIPTION: &'static str = "Add files to the project.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        for file in &self.files {
            if project.media.iter().any(|m| m.file.path == file.path) {
                continue;
            }
            let id = MediaId(project.new_id());
            project.media.push(Arc::new(MediaItem {
                id,
                name: display_name(Path::new(&file.path)),
                file: file.clone(),
            }));
        }
        Ok(())
    }
}

/// takes files out of the project
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RemoveMedia {
    pub media: Vec<MediaId>,
    /// also deletes the clips made from them. without it, files in use are refused.
    pub with_clips: bool,
}

impl Edit for RemoveMedia {
    const KIND: &'static str = "timeline.media.remove";
    const TITLE: &'static str = "Remove media";
    const DESCRIPTION: &'static str = "Take files out of the project. The files stay on disk.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let gone = |source: &ClipSource| match source {
            ClipSource::Media { media, .. } => self.media.contains(media),
            _ => false,
        };
        let used: Vec<TrackId> = project
            .clips()
            .filter(|f| gone(&f.clip.source))
            .map(|f| f.track.id)
            .collect();
        if !used.is_empty() && !self.with_clips {
            let clips = if used.len() == 1 {
                "clip uses"
            } else {
                "clips use"
            };
            return Err(format!(
                "{} {clips} this. Delete them from the timeline first.",
                used.len()
            ));
        }
        for track in used {
            unlocked(project, track)?;
            track_mut(project, track)?
                .clips
                .retain(|c| !gone(&c.source));
        }
        project.media.retain(|m| !self.media.contains(&m.id));
        Ok(())
    }
}

/// points a media item at another file, for one that moved or a better copy of it
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelinkMedia {
    pub media: MediaId,
    pub file: MediaFile,
}

impl Edit for RelinkMedia {
    const KIND: &'static str = "timeline.media.relink";
    const TITLE: &'static str = "Relink media";
    const DESCRIPTION: &'static str = "Use another file in place of this one.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let item = project
            .media
            .iter_mut()
            .find(|m| m.id == self.media)
            .ok_or("That file is not in the project any more.")?;
        Arc::make_mut(item).file = self.file.clone();
        // the check after every edit would catch this too, but not say what to do about it
        let name = display_name(Path::new(&self.file.path));
        for found in project.clips() {
            let ClipSource::Media { media, stream } = found.clip.source else {
                continue;
            };
            if media != self.media {
                continue;
            }
            let fits = match found.track.kind {
                TrackKind::Video => self.file.video.is_some(),
                TrackKind::Audio => self.file.audio.len() > stream as usize,
            };
            if !fits {
                return Err(format!(
                    "{name} has no {} for the clips that use it. Pick another file.",
                    match found.track.kind {
                        TrackKind::Video => "picture",
                        TrackKind::Audio => "sound",
                    }
                ));
            }
            let bounds = project.source_bounds(&found.clip.source);
            if bounds.is_some_and(|b| !b.covers(found.clip.source_range())) {
                return Err(format!(
                    "{name} is shorter than the parts your clips use. Pick another file."
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameMedia {
    pub media: MediaId,
    pub name: String,
}

impl Edit for RenameMedia {
    const KIND: &'static str = "timeline.media.rename";
    const TITLE: &'static str = "Rename media";
    const DESCRIPTION: &'static str = "Change what a file is called in the project.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let name = named(&self.name)?;
        let item = project
            .media
            .iter_mut()
            .find(|m| m.id == self.media)
            .ok_or("That file is not in the project any more.")?;
        Arc::make_mut(item).name = name;
        Ok(())
    }
}

/// adds an empty sequence
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AddSequence {
    pub name: Option<String>,
    pub settings: SequenceSettings,
    pub video_tracks: u32,
    pub audio_tracks: u32,
}

impl Default for AddSequence {
    fn default() -> Self {
        Self {
            name: None,
            settings: SequenceSettings::default(),
            video_tracks: 2,
            audio_tracks: 2,
        }
    }
}

/// tracks one command may add, so a slip of a digit does not fill the memory
const MOST_TRACKS: u32 = 1000;

fn new_tracks(
    project: &mut Project,
    kind: TrackKind,
    count: u32,
) -> Result<Vec<Arc<Track>>, String> {
    if count > MOST_TRACKS {
        return Err(format!("Add at most {MOST_TRACKS} tracks at once."));
    }
    Ok((0..count)
        .map(|_| Arc::new(Track::new(TrackId(project.new_id()), kind)))
        .collect())
}

pub(super) fn add_sequence(
    project: &mut Project,
    name: String,
    settings: SequenceSettings,
    [video, audio]: [u32; 2],
) -> Result<SequenceId, String> {
    let id = SequenceId(project.new_id());
    let video = new_tracks(project, TrackKind::Video, video)?;
    let audio = new_tracks(project, TrackKind::Audio, audio)?;
    project.sequences.push(Arc::new(Sequence {
        id,
        name,
        settings,
        video,
        audio,
        markers: Vec::new(),
    }));
    Ok(id)
}

impl Edit for AddSequence {
    const KIND: &'static str = "timeline.sequence.add";
    const TITLE: &'static str = "New sequence";
    const DESCRIPTION: &'static str = "Add an empty sequence to the project.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let name = match &self.name {
            Some(name) => named(name)?,
            None => fresh_sequence_name(project, "Sequence"),
        };
        let tracks = [self.video_tracks, self.audio_tracks];
        add_sequence(project, name, self.settings.clone(), tracks).map(|_| ())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveSequence {
    pub sequence: SequenceId,
}

impl Edit for RemoveSequence {
    const KIND: &'static str = "timeline.sequence.remove";
    const TITLE: &'static str = "Delete sequence";
    const DESCRIPTION: &'static str = "Delete a sequence and everything on it.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let inside = project.clips().find(|f| {
            f.clip.source
                == ClipSource::Sequence {
                    sequence: self.sequence,
                }
        });
        if let Some(found) = inside {
            return Err(format!(
                "{} uses this sequence. Delete it from there first.",
                found.sequence.name
            ));
        }
        let before = project.sequences.len();
        project.sequences.retain(|s| s.id != self.sequence);
        if project.sequences.len() == before {
            return Err("That sequence is gone.".into());
        }
        Ok(())
    }
}

/// changes a sequence's name or settings
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetSequence {
    pub sequence: SequenceId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub settings: Option<SequenceSettings>,
}

impl Edit for SetSequence {
    const KIND: &'static str = "timeline.sequence.set";
    const TITLE: &'static str = "Sequence settings";
    const DESCRIPTION: &'static str =
        "Change a sequence's name, frame size, frame rate, sample rate or colour space.";
    fn name(&self) -> String {
        match (&self.name, &self.settings) {
            (Some(name), None) => format!("Rename to \"{}\"", name.trim()),
            _ => Self::TITLE.to_owned(),
        }
    }
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let sequence = sequence_mut(project, self.sequence)?;
        if let Some(name) = &self.name {
            sequence.name = named(name)?;
        }
        if let Some(settings) = &self.settings {
            // every cut would have to move to the new frames, and shots drift from their
            // sound. nesting the sequence in a new one converts it without touching a cut.
            let cut = sequence.video.iter().any(|t| !t.clips.is_empty());
            if cut && settings.frame_rate != sequence.settings.frame_rate {
                return Err(
                    "The frame rate can only change while there is nothing on the video tracks. \
                     Make a new sequence with that rate and put this one in it."
                        .into(),
                );
            }
            sequence.settings = settings.clone();
        }
        Ok(())
    }
}

/// adds empty tracks, on top (or at the bottom, for audio) unless `index` says where
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddTracks {
    pub sequence: SequenceId,
    pub kind: TrackKind,
    #[serde(default)]
    pub index: Option<usize>,
    #[serde(default = "one")]
    pub count: u32,
}

fn one() -> u32 {
    1
}

impl Edit for AddTracks {
    const KIND: &'static str = "timeline.track.add";
    const TITLE: &'static str = "Add track";
    const DESCRIPTION: &'static str = "Add empty video or audio tracks.";
    fn name(&self) -> String {
        match (self.kind, self.count) {
            (TrackKind::Video, 1) => "Add video track".into(),
            (TrackKind::Audio, 1) => "Add audio track".into(),
            (_, n) => format!("Add {n} tracks"),
        }
    }
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let new = new_tracks(project, self.kind, self.count)?;
        let tracks = sequence_mut(project, self.sequence)?.tracks_of_mut(self.kind);
        let at = self.index.unwrap_or(tracks.len()).min(tracks.len());
        tracks.splice(at..at, new);
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RemoveTracks {
    pub tracks: Vec<TrackId>,
}

impl Edit for RemoveTracks {
    const KIND: &'static str = "timeline.track.remove";
    const TITLE: &'static str = "Delete track";
    const DESCRIPTION: &'static str = "Delete tracks and the clips on them.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        for &id in &self.tracks {
            unlocked(project, id)?;
            let Some((sequence, kind)) = project.track(id).map(|(s, t)| (s.id, t.kind)) else {
                continue;
            };
            sequence_mut(project, sequence)?
                .tracks_of_mut(kind)
                .retain(|t| t.id != id);
        }
        Ok(())
    }
}

/// moves a track among the others of its kind
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveTrack {
    pub track: TrackId,
    pub index: usize,
}

impl Edit for MoveTrack {
    const KIND: &'static str = "timeline.track.move";
    const TITLE: &'static str = "Move track";
    const DESCRIPTION: &'static str = "Move a track above or below the others.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let (sequence, kind) = project
            .track(self.track)
            .map(|(s, t)| (s.id, t.kind))
            .ok_or("That track is gone.")?;
        let tracks = sequence_mut(project, sequence)?.tracks_of_mut(kind);
        if let Some(from) = tracks.iter().position(|t| t.id == self.track) {
            let track = tracks.remove(from);
            tracks.insert(self.index.min(tracks.len()), track);
        }
        Ok(())
    }
}

/// changes a track's switches or name. an empty name goes back to V1, A2 and so on.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetTrack {
    pub track: TrackId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub locked: Option<bool>,
    #[serde(default)]
    pub solo: Option<bool>,
}

impl Edit for SetTrack {
    const KIND: &'static str = "timeline.track.set";
    const TITLE: &'static str = "Change track";
    const DESCRIPTION: &'static str = "Rename, hide, mute, solo or lock a track.";
    fn name(&self) -> String {
        match (&self.name, self.enabled, self.locked, self.solo) {
            (Some(_), None, None, None) => "Rename track".into(),
            (None, Some(true), None, None) => "Turn track on".into(),
            (None, Some(false), None, None) => "Turn track off".into(),
            (None, None, Some(true), None) => "Lock track".into(),
            (None, None, Some(false), None) => "Unlock track".into(),
            (None, None, None, Some(true)) => "Solo track".into(),
            (None, None, None, Some(false)) => "Stop solo".into(),
            _ => Self::TITLE.to_owned(),
        }
    }
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let track = track_mut(project, self.track)?;
        if let Some(name) = &self.name {
            track.name = Some(name.trim().to_owned()).filter(|n| !n.is_empty());
        }
        track.enabled = self.enabled.unwrap_or(track.enabled);
        track.locked = self.locked.unwrap_or(track.locked);
        track.solo = self.solo.unwrap_or(track.solo);
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddMarker {
    pub sequence: SequenceId,
    pub time: Time,
    #[serde(default)]
    pub duration: Time,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub color: MarkerColor,
}

impl Edit for AddMarker {
    const KIND: &'static str = "timeline.marker.add";
    const TITLE: &'static str = "Add marker";
    const DESCRIPTION: &'static str = "Mark a moment or a stretch of the sequence.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let id = MarkerId(project.new_id());
        let sequence = sequence_mut(project, self.sequence)?;
        sequence.markers.push(Marker {
            id,
            time: self.time,
            duration: self.duration,
            name: self.name.clone(),
            note: self.note.clone(),
            color: self.color,
        });
        sequence.markers.sort_by_key(|m| m.time);
        Ok(())
    }
}

/// the sequence a marker is on
fn marked(project: &mut Project, id: MarkerId) -> Result<&mut Sequence, String> {
    let sequence = project
        .sequences
        .iter()
        .find(|s| s.markers.iter().any(|m| m.id == id))
        .map(|s| s.id)
        .ok_or("That marker is gone.")?;
    sequence_mut(project, sequence)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetMarker {
    pub marker: MarkerId,
    #[serde(default)]
    pub time: Option<Time>,
    #[serde(default)]
    pub duration: Option<Time>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub color: Option<MarkerColor>,
}

impl Edit for SetMarker {
    const KIND: &'static str = "timeline.marker.set";
    const TITLE: &'static str = "Change marker";
    const DESCRIPTION: &'static str = "Move a marker or change its name, note or colour.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let sequence = marked(project, self.marker)?;
        for m in sequence.markers.iter_mut().filter(|m| m.id == self.marker) {
            m.time = self.time.unwrap_or(m.time);
            m.duration = self.duration.unwrap_or(m.duration);
            m.color = self.color.unwrap_or(m.color);
            if let Some(name) = &self.name {
                m.name.clone_from(name);
            }
            if let Some(note) = &self.note {
                m.note.clone_from(note);
            }
        }
        sequence.markers.sort_by_key(|m| m.time);
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RemoveMarkers {
    pub markers: Vec<MarkerId>,
}

impl Edit for RemoveMarkers {
    const KIND: &'static str = "timeline.marker.remove";
    const TITLE: &'static str = "Delete marker";
    const DESCRIPTION: &'static str = "Delete markers.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        for &id in &self.markers {
            marked(project, id)?.markers.retain(|m| m.id != id);
        }
        Ok(())
    }
}
