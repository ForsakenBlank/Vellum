//! the timeline: projects, sequences, tracks and clips, and every edit to them.
//!
//! - [`time`]: exact positions, frame rates, sample rates and the rounding rules
//! - [`timecode`]: drop frame and non drop frame labels
//! - [`keyframe`]: values that change over time, with easing, for any parameter
//! - [`model`]: projects, sequences, tracks, clips, transitions and effects
//! - [`params`]: what can be set on a clip, an effect or a transition
//! - [`check`]: the rules every project keeps
//! - [`commands`]: every change to a project, undoable and recordable
//! - [`format`]: projects as `.vellum` files, and for autosave
//! - [`service`]: making, opening and saving them in the app
//!
//! see `ARCHITECTURE.md` section 32 for why it is shaped this way.

pub mod check;
pub mod commands;
pub mod format;
pub mod keyframe;
mod media;
pub mod model;
pub mod params;
pub mod service;
pub mod time;
pub mod timecode;

pub use keyframe::{Animatable, Animated, Easing, Keyframe};
pub use model::*;
pub use time::{FrameRate, Ratio, Rounding, SampleRate, Time, TimeError, TimeRange};
pub use timecode::Timecode;

#[cfg(test)]
mod time_tests;
