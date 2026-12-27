//! commands for transitions, effects, parameters and keyframes.

use std::collections::BTreeMap;
use std::mem::discriminant;

use serde::{Deserialize, Serialize};
use vellum_gpu::{ParamSpec, ParamValue};

use super::Edit;
use super::project::{track_mut, unlocked};
use crate::keyframe::{Animated, Easing, Keyframe};
use crate::model::{
    ClipId, Effect, EffectId, ParamOwner, Project, TrackId, TrackKind, Transition, TransitionId,
};
use crate::params::{ParamSet, node_specs};
use crate::time::{Rounding, Time};

/// adds a transition over the cut between two clips, or a fade at the edge of one. it
/// replaces what was there, and is shortened to what the clips have to spare.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddTransition {
    pub kind: String,
    #[serde(default)]
    pub from: Option<ClipId>,
    #[serde(default)]
    pub to: Option<ClipId>,
    /// how much of it lies before the cut
    #[serde(default)]
    pub before: Time,
    #[serde(default)]
    pub after: Time,
}

const NO_ROOM: &str = "There is not enough footage past the cut for a transition. Trim the clips back a little first.";

/// whole frames on video tracks
fn on_grid(project: &Project, track: TrackId, t: Time) -> Time {
    match project.track(track) {
        Some((s, t_)) if t_.kind == TrackKind::Video => {
            s.settings.frame_rate.snap(t, Rounding::Nearest)
        }
        _ => t,
    }
}

impl Edit for AddTransition {
    const KIND: &'static str = "timeline.transition.add";
    const TITLE: &'static str = "Add transition";
    const DESCRIPTION: &'static str = "Blend one clip into the next, or fade a clip in or out.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let ends: Vec<_> = [self.from, self.to]
            .into_iter()
            .flatten()
            .map(|id| project.clip(id).ok_or("That clip is gone."))
            .collect::<Result<_, _>>()?;
        let first = ends.first().ok_or("Pick a cut or a clip first.")?;
        let track = first.track.id;
        if let [from, to] = ends.as_slice()
            && (to.track.id != track || from.clip.end() != to.clip.start)
        {
            return Err("A transition needs two clips that touch, on one track.".into());
        }
        unlocked(project, track)?;
        let (before, after) = (
            on_grid(project, track, self.before),
            on_grid(project, track, self.after),
        );
        let id = TransitionId(project.new_id());
        let list = &mut track_mut(project, track)?.transitions;
        list.retain(|t| {
            !(t.from.is_some() && t.from == self.from || t.to.is_some() && t.to == self.to)
        });
        list.push(Transition {
            id,
            kind: self.kind.clone(),
            from: self.from,
            to: self.to,
            before,
            after,
            params: ParamSet::new(),
        });
        project.settle();
        project.transition(id).map(|_| ()).ok_or(NO_ROOM.into())
    }
}

/// changes a transition's kind or length
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetTransition {
    pub transition: TransitionId,
    /// another kind starts with its own default settings
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub before: Option<Time>,
    #[serde(default)]
    pub after: Option<Time>,
}

impl Edit for SetTransition {
    const KIND: &'static str = "timeline.transition.set";
    const TITLE: &'static str = "Change transition";
    const DESCRIPTION: &'static str = "Change what a transition looks like or how long it lasts.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let gone = "That transition is gone.";
        let track = project.transition(self.transition).ok_or(gone)?.0.id;
        unlocked(project, track)?;
        let before = self.before.map(|t| on_grid(project, track, t));
        let after = self.after.map(|t| on_grid(project, track, t));
        let list = &mut track_mut(project, track)?.transitions;
        for t in list.iter_mut().filter(|t| t.id == self.transition) {
            t.before = before.unwrap_or(t.before);
            t.after = after.unwrap_or(t.after);
            if let Some(kind) = self.kind.as_ref().filter(|k| **k != t.kind) {
                t.kind.clone_from(kind);
                t.params.clear();
            }
        }
        project.settle();
        project
            .transition(self.transition)
            .map(|_| ())
            .ok_or(NO_ROOM.into())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RemoveTransitions {
    pub transitions: Vec<TransitionId>,
}

impl Edit for RemoveTransitions {
    const KIND: &'static str = "timeline.transition.remove";
    const TITLE: &'static str = "Delete transition";
    const DESCRIPTION: &'static str = "Delete transitions and leave a plain cut.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        for &id in &self.transitions {
            let track = project
                .transition(id)
                .ok_or("That transition is gone.")?
                .0
                .id;
            unlocked(project, track)?;
            track_mut(project, track)?
                .transitions
                .retain(|t| t.id != id);
        }
        Ok(())
    }
}

/// a value that fits a parameter: clamped into its range, or refused if it is of another
/// type. nodes this version does not know take anything.
fn fitted(
    specs: Option<&'static [ParamSpec]>,
    id: &str,
    value: ParamValue,
) -> Result<ParamValue, String> {
    let Some(specs) = specs else {
        return Ok(value);
    };
    let spec = specs
        .iter()
        .find(|s| s.id == id)
        .ok_or_else(|| format!("There is no setting called {id}."))?;
    let number = |v: &ParamValue| matches!(v, ParamValue::Float(_) | ParamValue::Int(_));
    let default = spec.default_value();
    if discriminant(&default) != discriminant(&value) && !(number(&default) && number(&value)) {
        return Err(format!("That is not a value {} can have.", spec.label));
    }
    Ok(spec.sanitize(value))
}

/// adds an effect at the end of each clip's stack, or at `index`
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddEffect {
    pub clips: Vec<ClipId>,
    pub kind: String,
    #[serde(default)]
    pub params: BTreeMap<String, ParamValue>,
    #[serde(default)]
    pub index: Option<usize>,
}

impl Edit for AddEffect {
    const KIND: &'static str = "timeline.effect.add";
    const TITLE: &'static str = "Add effect";
    const DESCRIPTION: &'static str = "Add an effect to one or more clips.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let specs = node_specs(&self.kind);
        let params = self
            .params
            .iter()
            .map(|(id, value)| {
                let value = fitted(specs, id, value.clone())?;
                Ok((id.clone(), Animated::fixed(value)))
            })
            .collect::<Result<ParamSet, String>>()?;
        if self.clips.is_empty() || self.kind.is_empty() {
            return Err("Pick a clip and an effect first.".into());
        }
        for &clip in &self.clips {
            let track = project.clip(clip).ok_or("That clip is gone.")?.track;
            if specs.is_some() && track.kind == TrackKind::Audio {
                return Err("That effect works on pictures, not on sound.".into());
            }
            let track = track.id;
            unlocked(project, track)?;
            let id = EffectId(project.new_id());
            if let Some(clip) = project.clip_mut(clip) {
                let at = self.index.unwrap_or(usize::MAX).min(clip.effects.len());
                clip.effects.insert(
                    at,
                    Effect {
                        id,
                        kind: self.kind.clone(),
                        enabled: true,
                        params: params.clone(),
                    },
                );
            }
        }
        Ok(())
    }
}

/// the effects of the clip that has this one
fn stack(project: &mut Project, id: EffectId) -> Result<&mut Vec<Effect>, String> {
    let gone = "That effect is gone.";
    let (clip, track) = project
        .effect(id)
        .map(|(f, _)| (f.clip.id, f.track.id))
        .ok_or(gone)?;
    unlocked(project, track)?;
    Ok(&mut project.clip_mut(clip).ok_or(gone)?.effects)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RemoveEffects {
    pub effects: Vec<EffectId>,
}

impl Edit for RemoveEffects {
    const KIND: &'static str = "timeline.effect.remove";
    const TITLE: &'static str = "Delete effect";
    const DESCRIPTION: &'static str = "Take effects off their clips.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        for &id in &self.effects {
            stack(project, id)?.retain(|e| e.id != id);
        }
        Ok(())
    }
}

/// moves an effect up or down its clip's stack
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveEffect {
    pub effect: EffectId,
    pub index: usize,
}

impl Edit for MoveEffect {
    const KIND: &'static str = "timeline.effect.move";
    const TITLE: &'static str = "Reorder effects";
    const DESCRIPTION: &'static str = "Change the order a clip's effects are applied in.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let effects = stack(project, self.effect)?;
        if let Some(from) = effects.iter().position(|e| e.id == self.effect) {
            let effect = effects.remove(from);
            effects.insert(self.index.min(effects.len()), effect);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EnableEffects {
    pub effects: Vec<EffectId>,
    pub enabled: bool,
}

impl Edit for EnableEffects {
    const KIND: &'static str = "timeline.effect.enable";
    const TITLE: &'static str = "Turn effect on or off";
    const DESCRIPTION: &'static str = "Skip effects without losing their settings.";
    fn name(&self) -> String {
        if self.enabled {
            "Turn effect on".into()
        } else {
            "Turn effect off".into()
        }
    }
    fn run(&self, project: &mut Project) -> Result<(), String> {
        for &id in &self.effects {
            for effect in stack(project, id)?.iter_mut().filter(|e| e.id == id) {
                effect.enabled = self.enabled;
            }
        }
        Ok(())
    }
}

const NO_OWNER: &str = "What that setting belongs to is gone.";

/// a parameter as it stands: its changed value if it has one, and its spec if it is known
struct Param {
    current: Option<Animated<ParamValue>>,
    specs: Option<&'static [ParamSpec]>,
}

/// looks a parameter up and makes sure it may be changed
fn param(project: &Project, owner: ParamOwner, id: &str) -> Result<Param, String> {
    let (track, set, specs) = project.param_owner(owner).ok_or(NO_OWNER)?;
    unlocked(project, track)?;
    Ok(Param {
        current: set.get(id).cloned(),
        specs,
    })
}

/// "opacity" as "Opacity", from its spec when there is one
fn label(specs: Option<&'static [ParamSpec]>, id: &str) -> String {
    specs
        .into_iter()
        .flatten()
        .find(|s| s.id == id)
        .map_or_else(|| id.to_owned(), |s| s.label.to_owned())
}

/// the keyframed value to change, refused if it has no keyframes
fn animated<'a>(
    project: &'a mut Project,
    owner: ParamOwner,
    id: &str,
) -> Result<&'a mut Animated<ParamValue>, String> {
    let found = param(project, owner, id)?;
    if !found.current.is_some_and(|v| v.is_animated()) {
        return Err(format!("{} has no keyframes.", label(found.specs, id)));
    }
    project
        .params_mut(owner)
        .and_then(|set| set.get_mut(id))
        .ok_or_else(|| NO_OWNER.to_owned())
}

/// sets a parameter that is not animated. no value goes back to its default.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetParam {
    pub owner: ParamOwner,
    pub param: String,
    #[serde(default)]
    pub value: Option<ParamValue>,
}

impl Edit for SetParam {
    const KIND: &'static str = "timeline.param.set";
    const TITLE: &'static str = "Change setting";
    const DESCRIPTION: &'static str = "Change a setting of a clip, an effect or a transition.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let found = param(project, self.owner, &self.param)?;
        if found.current.is_some_and(|v| v.is_animated()) {
            return Err(format!(
                "{} has keyframes. Change those, or stop animating it first.",
                label(found.specs, &self.param)
            ));
        }
        let value = self
            .value
            .clone()
            .map(|v| fitted(found.specs, &self.param, v))
            .transpose()?;
        let set = project.params_mut(self.owner).ok_or(NO_OWNER)?;
        match value {
            Some(value) => {
                set.insert(self.param.clone(), Animated::fixed(value));
            }
            None => {
                set.remove(&self.param);
            }
        }
        Ok(())
    }
    fn absorb(&mut self, next: &Self) -> bool {
        let same = self.owner == next.owner && self.param == next.param;
        if same {
            self.value.clone_from(&next.value);
        }
        same
    }
}

/// adds a keyframe or changes the one at that time. what is left out keeps the value the
/// parameter has there already, and the easing the keyframe had.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetKeyframe {
    pub owner: ParamOwner,
    pub param: String,
    /// on the clip's own clock
    pub time: Time,
    #[serde(default)]
    pub value: Option<ParamValue>,
    #[serde(default)]
    pub easing: Option<Easing>,
}

impl Edit for SetKeyframe {
    const KIND: &'static str = "timeline.keyframe.set";
    const TITLE: &'static str = "Set keyframe";
    const DESCRIPTION: &'static str = "Add a keyframe, or change its value or easing.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let found = param(project, self.owner, &self.param)?;
        let current = found.current.or_else(|| {
            found
                .specs?
                .iter()
                .find(|s| s.id == self.param)
                .map(|s| Animated::fixed(s.default_value()))
        });
        let value = match (&self.value, &current) {
            (Some(value), _) => fitted(found.specs, &self.param, value.clone())?,
            (None, Some(current)) => current.at(self.time),
            (None, None) => {
                return Err(format!("There is no setting called {}.", self.param));
            }
        };
        let mut animated = current.unwrap_or_else(|| Animated::fixed(value.clone()));
        let easing = self
            .easing
            .or_else(|| animated.key_at(self.time).map(|k| k.easing))
            .unwrap_or_default();
        animated.set_key(Keyframe::new(self.time, value, easing));
        project
            .params_mut(self.owner)
            .ok_or(NO_OWNER)?
            .insert(self.param.clone(), animated);
        Ok(())
    }
    fn absorb(&mut self, next: &Self) -> bool {
        let same = self.owner == next.owner && self.param == next.param && self.time == next.time;
        if same {
            self.value = next.value.clone().or(self.value.take());
            self.easing = next.easing.or(self.easing);
        }
        same
    }
}

/// moves keyframes in time. they replace any others where they land.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveKeyframes {
    pub owner: ParamOwner,
    pub param: String,
    pub times: Vec<Time>,
    pub by: Time,
}

impl Edit for MoveKeyframes {
    const KIND: &'static str = "timeline.keyframe.move";
    const TITLE: &'static str = "Move keyframes";
    const DESCRIPTION: &'static str = "Move keyframes earlier or later.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let value = animated(project, self.owner, &self.param)?;
        let (moving, still): (Vec<_>, Vec<_>) = std::mem::take(&mut value.keys)
            .into_iter()
            .partition(|k| self.times.contains(&k.time));
        if moving.is_empty() {
            return Err("There is no keyframe there.".into());
        }
        value.keys = still;
        for mut key in moving {
            key.time += self.by;
            value.set_key(key);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveKeyframes {
    pub owner: ParamOwner,
    pub param: String,
    pub times: Vec<Time>,
}

impl Edit for RemoveKeyframes {
    const KIND: &'static str = "timeline.keyframe.remove";
    const TITLE: &'static str = "Delete keyframes";
    const DESCRIPTION: &'static str = "Delete keyframes. The last one leaves its value behind.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let value = animated(project, self.owner, &self.param)?;
        let removed = self
            .times
            .iter()
            .filter(|t| value.remove_key(**t).is_some())
            .count();
        if removed == 0 {
            return Err("There is no keyframe there.".into());
        }
        Ok(())
    }
}

/// drops every keyframe of a parameter and keeps the value it has at a moment
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StopAnimating {
    pub owner: ParamOwner,
    pub param: String,
    /// on the clip's own clock
    pub at: Time,
}

impl Edit for StopAnimating {
    const KIND: &'static str = "timeline.param.stop_animating";
    const TITLE: &'static str = "Stop animating";
    const DESCRIPTION: &'static str = "Delete a setting's keyframes and keep the value it has now.";
    fn run(&self, project: &mut Project) -> Result<(), String> {
        let value = animated(project, self.owner, &self.param)?;
        *value = Animated::fixed(value.at(self.at));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_clamped_and_wrong_types_refused() {
        let specs = Some(crate::params::VIDEO_PARAMS);
        let fit = |id: &str, v: ParamValue| fitted(specs, id, v);
        assert_eq!(fit("opacity", 250.0.into()), Ok(100.0.into()));
        assert_eq!(fit("opacity", 50.into()), Ok(50.0.into()));
        assert!(fit("opacity", "half".into()).is_err());
        assert!(fit("wobble", 1.0.into()).is_err());
        // an unknown choice falls back to the default
        assert_eq!(fit("fit", "sideways".into()), Ok("fit".into()));
        assert_eq!(fitted(None, "anything", 1.0.into()), Ok(1.0.into()));
    }
}
