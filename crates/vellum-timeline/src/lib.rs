//! the timeline: projects, sequences, tracks and clips, and every edit to them.
//!
//! - [`time`]: exact positions, frame rates, sample rates and the rounding rules
//! - [`timecode`]: drop frame and non drop frame labels
//!
//! see `ARCHITECTURE.md` section 32 for why it is shaped this way.

pub mod time;
pub mod timecode;

pub use time::{FrameRate, Ratio, Rounding, SampleRate, Time, TimeError, TimeRange};
pub use timecode::Timecode;

#[cfg(test)]
mod time_tests;
