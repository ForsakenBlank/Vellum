//! the settings of clips, effects and transitions, all of them animatable.
//!
//! a [`ParamSet`] holds only what was changed; anything missing has its default. what a
//! parameter is (its range, its default, its name) comes from a [`ParamSpec`]: from the
//! render node for effects and transitions, and from the lists here for what every clip
//! has built in. an effect this version does not know, from a plugin or a newer vellum,
//! keeps its settings untouched.

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use vellum_gpu::nodes::blend::MODE_OPTIONS;
use vellum_gpu::params::{ChoiceOption, ParamMap};
use vellum_gpu::{NodeInfo, NodeRegistry, ParamSpec, ParamValue};

use crate::keyframe::Animated;
use crate::model::TrackKind;
use crate::time::Time;

/// the parameters that were changed, by id
pub type ParamSet = BTreeMap<String, Animated<ParamValue>>;

const FIT: &[ChoiceOption] = &[
    ChoiceOption {
        id: "fit",
        label: "Fit inside the frame",
    },
    ChoiceOption {
        id: "fill",
        label: "Fill the frame",
    },
    ChoiceOption {
        id: "stretch",
        label: "Stretch to the frame",
    },
    ChoiceOption {
        id: "none",
        label: "Original size",
    },
];

/// what every clip on a video track has, applied after its effects. positions are in the
/// sequence's pixels, measured from the middle of the frame, so they survive a change of
/// frame size.
pub static VIDEO_PARAMS: &[ParamSpec] = &[
    ParamSpec::choice("fit", "Size to frame", FIT, "fit"),
    ParamSpec::point("position", "Position", [0.0, 0.0]),
    ParamSpec::point("scale", "Scale", [100.0, 100.0]),
    ParamSpec::degrees("rotation", "Rotation", -36_000.0, 36_000.0, 0.0),
    ParamSpec::point("anchor", "Anchor point", [0.0, 0.0]),
    ParamSpec::percent("opacity", "Opacity", 0.0, 100.0, 100.0),
    ParamSpec::choice("blend", "Blend mode", MODE_OPTIONS, "normal"),
];

/// what every clip on an audio track has. gain is in decibels.
pub static AUDIO_PARAMS: &[ParamSpec] = &[
    ParamSpec::float("gain", "Volume", -96.0, 24.0, 0.0),
    ParamSpec::float("pan", "Pan", -100.0, 100.0, 0.0),
];

pub fn clip_specs(kind: TrackKind) -> &'static [ParamSpec] {
    match kind {
        TrackKind::Video => VIDEO_PARAMS,
        TrackKind::Audio => AUDIO_PARAMS,
    }
}

/// the parameters of a render node, or none for a kind this version does not have
pub fn node_specs(kind: &str) -> Option<&'static [ParamSpec]> {
    static NODES: OnceLock<HashMap<&'static str, &'static NodeInfo>> = OnceLock::new();
    NODES
        .get_or_init(|| {
            NodeRegistry::with_builtins()
                .infos()
                .into_iter()
                .map(|info| (info.id, info))
                .collect()
        })
        .get(kind)
        .map(|info| info.params)
}

/// every changed parameter at a time on the clip's own clock, ready for a render node
pub fn values_at(set: &ParamSet, content_time: Time) -> ParamMap {
    set.iter()
        .map(|(id, value)| (id.clone(), value.at(content_time)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vellum_gpu::params::Params;

    #[test]
    fn defaults_come_from_the_specs() {
        let p = Params {
            specs: clip_specs(TrackKind::Video),
            values: &ParamMap::new(),
        };
        assert_eq!(p.point("scale"), [100.0, 100.0]);
        assert_eq!(p.float("opacity"), 100.0);
        assert_eq!(p.choice("blend"), "normal");
        assert!(node_specs("effect.gaussian_blur").is_some());
        assert!(node_specs("effect.from_the_future").is_none());
    }
}
