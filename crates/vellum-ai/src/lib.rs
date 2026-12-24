//! onnx runtime, the model registry and manager, and helpers the ai tools share: tiling
//! big images and falling back when a device runs out of memory. see `ARCHITECTURE.md`
//! section 26.

pub mod background;
pub mod checksum;
pub mod download;
pub mod error;
pub mod faces;
pub mod fallback;
pub mod objects;
pub mod provider;
pub mod registry;
pub mod repair;
pub mod runtime;
pub mod service;
pub mod store;
pub mod tensor;
pub mod tiles;
pub mod vision;

pub use background::{CutoutQuality, Matte, SubjectFinder};
pub use error::AiError;
pub use faces::{CropAt, Face, FaceFinder};
pub use objects::{Click, LookedAt, ObjectMask, ObjectPicker};
pub use provider::{AiProvider, Device};
pub use repair::{Enlarge, FaceRestorer, HoleFiller, PhotoRepair, UpscaleModel};
pub use runtime::{Runtime, RuntimeStatus};
pub use service::{AiService, ModelReady, ModelsOverview};
pub use vision::DrawAt;
