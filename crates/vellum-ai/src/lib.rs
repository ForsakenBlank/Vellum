//! onnx runtime, the model registry and manager, and helpers the ai tools share: tiling
//! big images and falling back when a device runs out of memory. see `ARCHITECTURE.md`
//! section 26.

pub mod background;
pub mod checksum;
pub mod colour;
pub mod depth;
pub mod download;
pub mod error;
pub mod faces;
pub mod fallback;
pub mod lab;
pub mod objects;
pub mod ocr;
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
pub use colour::{Chroma, Colouriser};
pub use depth::{DepthFinder, DepthMap};
pub use error::AiError;
pub use faces::{CropAt, Face, FaceFinder};
pub use objects::{Click, LookedAt, ObjectMask, ObjectPicker};
pub use ocr::{LineBox, OcrLanguage, SampleAt, TextLine, TextReader};
pub use provider::{AiProvider, Device};
pub use repair::{Enlarge, FaceRestorer, HoleFiller, PhotoRepair, UpscaleModel};
pub use runtime::{Runtime, RuntimeStatus};
pub use service::{AiService, ModelReady, ModelsOverview};
pub use vision::DrawAt;
