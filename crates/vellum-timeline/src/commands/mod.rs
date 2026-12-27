//! every change to a project is a command, so it undoes, redoes, autosaves and records into
//! macros like everything else in vellum.
//!
//! an [`Edit`] says what the user wanted; the [`Cmd`] around it keeps the project as it was
//! and as it became. projects share everything that did not change, so that costs little
//! more than the clips the edit touched, and undo is exact for every edit without any of
//! them writing undo code. after an edit, transitions are made to fit again and the whole
//! project is checked, so no command can leave a broken one behind.
//!
//! commands name things by id and give times on the sequence, except keyframes, which are
//! on their clip's own clock. clips that are linked come along unless `alone` is set.

mod clips;
mod effects;
mod project;

use std::collections::HashSet;
use std::sync::Arc;

use serde::Serialize;
use serde::de::DeserializeOwned;
use vellum_core::command::{
    Command, CommandError, CommandInfo, CommandRegistry, downcast, params_of,
};
use vellum_core::documents::RenameDocument;

pub use clips::*;
pub use effects::*;
pub use project::*;

use crate::model::{Clip, Project, Sequence, Track};
use crate::params::ParamSet;

/// one kind of change to a project
pub trait Edit: Serialize + DeserializeOwned + Send + 'static {
    const KIND: &'static str;
    const TITLE: &'static str;
    const DESCRIPTION: &'static str;

    /// what the history panel shows
    fn name(&self) -> String {
        Self::TITLE.to_owned()
    }

    /// makes the change. on an error the project is put back as it was.
    fn run(&self, project: &mut Project) -> Result<(), String>;

    /// takes over `next`, which came right after, if it is the same slider still moving.
    /// running this edit afterwards must do what running both did.
    fn absorb(&mut self, next: &Self) -> bool {
        let _ = next;
        false
    }
}

struct Memo {
    before: Project,
    after: Project,
    cost: usize,
}

/// an [`Edit`] as a vellum command
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Cmd<E> {
    pub edit: E,
    #[serde(skip)]
    memo: Option<Memo>,
}

impl<E: Edit> Cmd<E> {
    pub fn new(edit: E) -> Self {
        Self { edit, memo: None }
    }
}

/// puts a kept state back. the title is left alone: renaming is a command of its own, and a
/// state kept before a rename must not undo it.
fn restore(project: &mut Project, kept: &Project) {
    let title = std::mem::take(&mut project.title);
    *project = kept.clone();
    project.title = title;
}

fn run<E: Edit>(edit: &E, project: &mut Project) -> Result<(), String> {
    edit.run(project)?;
    project.settle();
    project.check()
}

impl<E: Edit> Command<Project> for Cmd<E> {
    fn kind(&self) -> &'static str {
        E::KIND
    }

    fn name(&self) -> String {
        self.edit.name()
    }

    fn apply(&mut self, project: &mut Project) -> Result<(), CommandError> {
        if let Some(memo) = &self.memo {
            restore(project, &memo.after);
            return Ok(());
        }
        if project.loading.is_some() {
            return Err(CommandError::failed(
                "The project is still opening. Try again in a moment.",
            ));
        }
        let before = project.clone();
        if let Err(err) = run(&self.edit, project) {
            *project = before;
            return Err(CommandError::failed(err));
        }
        self.memo = Some(Memo {
            cost: changed_bytes(&before, project),
            before,
            after: project.clone(),
        });
        Ok(())
    }

    fn revert(&mut self, project: &mut Project) -> Result<(), CommandError> {
        let memo = self
            .memo
            .as_ref()
            .ok_or_else(|| CommandError::failed("nothing to undo"))?;
        restore(project, &memo.before);
        Ok(())
    }

    fn merge(&mut self, next: &dyn Command<Project>) -> bool {
        let Some(next) = downcast::<Project, Cmd<E>>(next) else {
            return false;
        };
        let (Some(mine), Some(theirs)) = (&mut self.memo, &next.memo) else {
            return false;
        };
        if !self.edit.absorb(&next.edit) {
            return false;
        }
        mine.after = theirs.after.clone();
        mine.cost = changed_bytes(&mine.before, &mine.after);
        true
    }

    fn params(&self) -> Result<serde_json::Value, CommandError> {
        params_of(&self.edit)
    }

    fn memory_cost(&self) -> usize {
        size_of::<Self>() + self.memo.as_ref().map_or(0, |m| m.cost)
    }
}

/// roughly what `after` holds that `before` does not share
fn changed_bytes(before: &Project, after: &Project) -> usize {
    fn at<T>(arc: &Arc<T>) -> usize {
        Arc::as_ptr(arc) as usize
    }
    fn params(set: &ParamSet) -> usize {
        set.values()
            .map(|v| 128 + size_of_val(v.keys.as_slice()))
            .sum()
    }
    fn clip(c: &Clip) -> usize {
        let effects: usize = c.effects.iter().map(|e| 128 + params(&e.params)).sum();
        size_of::<Clip>() + c.name.len() + params(&c.params) + effects
    }
    let old_sequences: HashSet<usize> = before.sequences.iter().map(at).collect();
    let old_tracks: HashSet<usize> = before
        .sequences
        .iter()
        .flat_map(|s| s.tracks().map(at))
        .collect();
    let new_tracks: Vec<&Arc<Track>> = after
        .sequences
        .iter()
        .filter(|s| !old_sequences.contains(&at(s)))
        .flat_map(|s| s.tracks())
        .filter(|t| !old_tracks.contains(&at(t)))
        .collect();
    // only the tracks a changed one could have come from are worth looking through
    let old_clips: HashSet<usize> = if new_tracks.is_empty() {
        HashSet::new()
    } else {
        before.clips().map(|f| at(f.clip)).collect()
    };
    let lists = (after.media.len() + after.sequences.len()) * size_of::<usize>();
    let sequences: usize = after
        .sequences
        .iter()
        .filter(|s| !old_sequences.contains(&at(s)))
        .map(|s| size_of::<Sequence>() + (s.video.len() + s.audio.len()) * 8 + s.markers.len() * 96)
        .sum();
    let tracks: usize = new_tracks
        .iter()
        .map(|t| {
            let clips: usize = t
                .clips
                .iter()
                .filter(|c| !old_clips.contains(&at(c)))
                .map(|c| clip(c))
                .sum();
            size_of::<Track>() + t.clips.len() * 8 + t.transitions.len() * 128 + clips
        })
        .sum();
    lists + sequences + tracks
}

impl vellum_core::documents::Titled for Project {
    fn title_mut(&mut self) -> &mut String {
        &mut self.title
    }
}

fn add<E: Edit>(r: &mut CommandRegistry<Project>, category: &'static str) {
    let info = CommandInfo {
        kind: E::KIND,
        title: E::TITLE,
        category,
        description: E::DESCRIPTION,
    };
    if let Err(err) = r.register::<Cmd<E>>(info) {
        tracing::error!(%err, "a timeline command was registered twice");
    }
}

/// every command a timeline project understands
pub fn registry() -> CommandRegistry<Project> {
    let mut r = CommandRegistry::new();
    add::<AddMedia>(&mut r, "Media");
    add::<RemoveMedia>(&mut r, "Media");
    add::<RelinkMedia>(&mut r, "Media");
    add::<RenameMedia>(&mut r, "Media");
    add::<AddSequence>(&mut r, "Sequence");
    add::<RemoveSequence>(&mut r, "Sequence");
    add::<SetSequence>(&mut r, "Sequence");
    add::<AddTracks>(&mut r, "Sequence");
    add::<RemoveTracks>(&mut r, "Sequence");
    add::<MoveTrack>(&mut r, "Sequence");
    add::<SetTrack>(&mut r, "Sequence");
    add::<AddMarker>(&mut r, "Markers");
    add::<SetMarker>(&mut r, "Markers");
    add::<RemoveMarkers>(&mut r, "Markers");
    add::<AddClips>(&mut r, "Clip");
    add::<RemoveClips>(&mut r, "Clip");
    add::<MoveClips>(&mut r, "Clip");
    add::<TrimClip>(&mut r, "Clip");
    add::<SplitClips>(&mut r, "Clip");
    add::<SetSpeed>(&mut r, "Clip");
    add::<SetClips>(&mut r, "Clip");
    add::<LinkClips>(&mut r, "Clip");
    add::<UnlinkClips>(&mut r, "Clip");
    add::<NestClips>(&mut r, "Clip");
    add::<AddTransition>(&mut r, "Transition");
    add::<SetTransition>(&mut r, "Transition");
    add::<RemoveTransitions>(&mut r, "Transition");
    add::<AddEffect>(&mut r, "Effect");
    add::<RemoveEffects>(&mut r, "Effect");
    add::<MoveEffect>(&mut r, "Effect");
    add::<EnableEffects>(&mut r, "Effect");
    add::<SetParam>(&mut r, "Effect");
    add::<SetKeyframe>(&mut r, "Keyframes");
    add::<MoveKeyframes>(&mut r, "Keyframes");
    add::<RemoveKeyframes>(&mut r, "Keyframes");
    add::<StopAnimating>(&mut r, "Keyframes");
    let rename = r.register::<RenameDocument>(CommandInfo {
        kind: RenameDocument::KIND,
        title: "Rename document",
        category: "Document",
        description: "Change the name shown on the tab.",
    });
    if let Err(err) = rename {
        tracing::error!(%err, "rename was registered twice");
    }
    r
}
