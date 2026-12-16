use crate::provider::Device;

/// everything that can go wrong while finding, fetching or running a model. the messages
/// are written for people: they say what happened and what to do next.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AiError {
    #[error(
        "The AI tools need ONNX Runtime, which was not found. Reinstall Vellum, or pick the library in Settings, AI."
    )]
    RuntimeMissing,
    #[error("There is no AI model called \"{0}\".")]
    UnknownModel(String),
    #[error("{name} is not downloaded yet.")]
    NotInstalled { name: String },
    #[error("{0}")]
    Download(String),
    #[error(
        "{file} did not download correctly (its checksum is wrong). It was deleted; try again."
    )]
    Checksum { file: String },
    #[error("{file} is {actual} bytes but should be {expected}. It was deleted; try again.")]
    WrongSize {
        file: String,
        expected: u64,
        actual: u64,
    },
    #[error("Cancelled.")]
    Cancelled,
    #[error("{} ran out of memory.", .0.label())]
    OutOfMemory(Device),
    #[error(
        "There is not enough memory for this image, even in small pieces. Close other apps, or make the image smaller first."
    )]
    NotEnoughMemory,
    #[error("The AI model could not run: {0}")]
    Inference(String),
    #[error("{0}")]
    Io(String),
}

impl AiError {
    pub fn io(what: &str, err: &std::io::Error) -> Self {
        Self::Io(format!("{what}: {err}"))
    }

    /// turns an onnx runtime error into ours, spotting out of memory so callers can retry
    pub fn from_ort(device: Device, message: &str) -> Self {
        if is_out_of_memory(message) {
            Self::OutOfMemory(device)
        } else {
            Self::Inference(message.to_owned())
        }
    }
}

impl From<AiError> for vellum_core::JobError {
    fn from(err: AiError) -> Self {
        match err {
            AiError::Cancelled => Self::Cancelled,
            // a network hiccup may pass, so let the queue try again
            AiError::Download(_) | AiError::Checksum { .. } | AiError::WrongSize { .. } => {
                Self::failed(err)
            }
            other => Self::fatal(other),
        }
    }
}

/// onnx runtime has no error code for out of memory, so look for the words each execution
/// provider uses for it
pub fn is_out_of_memory(message: &str) -> bool {
    const SIGNS: &[&str] = &[
        "out of memory",
        "outofmemory",
        "failed to allocate",
        "bad_alloc",
        "cudnn_status_alloc_failed",
        "cublas_status_alloc_failed",
        "e_outofmemory",
        "0x8007000e",
        "insufficient memory",
        "not enough memory",
        "available memory",
    ];
    let lower = message.to_ascii_lowercase();
    SIGNS.iter().any(|sign| lower.contains(sign))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_out_of_memory_from_each_provider() {
        for msg in [
            "CUDA failure 2: out of memory ; GPU=0",
            "CUDNN failure 4: CUDNN_STATUS_ALLOC_FAILED",
            "D3D12 error 0x8007000E",
            "Failed to allocate memory for requested buffer of size 123",
            "std::bad_alloc",
            "MTLBuffer: Insufficient Memory",
        ] {
            assert!(is_out_of_memory(msg), "{msg}");
        }
        assert!(!is_out_of_memory("Invalid input name: image"));
        assert_eq!(
            AiError::from_ort(Device::Cuda, "CUDA out of memory"),
            AiError::OutOfMemory(Device::Cuda)
        );
    }
}
