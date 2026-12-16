//! onnx runtime, the model registry and manager, and helpers the ai tools share: tiling
//! big images and falling back when a device runs out of memory. see `ARCHITECTURE.md`
//! section 26.

pub mod error;
pub mod provider;
pub mod runtime;

pub use error::AiError;
pub use provider::{AiProvider, Device};
pub use runtime::{Runtime, RuntimeStatus};
