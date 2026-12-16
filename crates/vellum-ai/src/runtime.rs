//! onnx runtime, loaded from a library file at run time.
//!
//! vellum treats onnx runtime like ffmpeg: a program part found when the app starts, not
//! something linked in at build time. the build needs nothing, a missing or broken library
//! turns the ai tools off with a clear message instead of stopping the app, and the
//! installer (step 18a) can ship the right build per platform (directml on windows, core
//! ml on macos, cuda as an extra download).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use ort::ep::{self, ExecutionProvider};
use ort::session::Session;
use parking_lot::Mutex;
use serde::Serialize;
use ts_rs::TS;

use crate::error::AiError;
use crate::provider::{self, AiProvider, Choice, Device, Platform};

/// the onnx runtime library's file name on this platform
pub fn library_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    }
}

/// where to look for the library, first match wins: the path from settings, the
/// `ORT_DYLIB_PATH` variable, next to the app, where installers put shared libraries, the
/// app data folder, and last the system's own search path.
pub fn candidate_paths(
    setting: Option<&Path>,
    env: Option<PathBuf>,
    exe_dir: Option<&Path>,
    data_dir: &Path,
) -> Vec<PathBuf> {
    let name = library_name();
    let mut out: Vec<PathBuf> = Vec::new();
    out.extend(setting.map(Path::to_path_buf));
    out.extend(env);
    if let Some(dir) = exe_dir {
        out.push(dir.join(name));
        // a linux package puts libraries in ../lib, a mac bundle in ../Frameworks
        if let Some(parent) = dir.parent() {
            out.push(parent.join("lib").join(name));
            out.push(parent.join("Frameworks").join(name));
        }
    }
    out.push(data_dir.join("runtime").join(name));
    out.push(PathBuf::from(name));
    let mut seen = HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out
}

/// reads the version out of onnx runtime's build string, eg `git-branch=rel-1.22.0`
pub fn parse_version(info: &str) -> Option<String> {
    let branch = info.split("git-branch=").nth(1)?;
    let branch = branch.split([',', ' ']).next()?;
    let version = branch.trim_start_matches("rel-");
    (!version.is_empty()).then(|| version.to_owned())
}

#[derive(Debug, Clone)]
struct Loaded {
    library: PathBuf,
    version: Option<String>,
    /// devices this build of onnx runtime was made with
    devices: Vec<Device>,
}

/// the library can be loaded once per process, so the result is kept for good
static LOADED: OnceLock<Result<Loaded, String>> = OnceLock::new();

fn load_once(candidates: &[PathBuf]) -> Result<Loaded, String> {
    LOADED
        .get_or_init(|| {
            let mut errors: Vec<String> = Vec::new();
            for path in candidates {
                // a bare name is left to the system search, anything else must exist
                if path.components().count() > 1 && !path.exists() {
                    continue;
                }
                match ort::init_from(path) {
                    Ok(builder) => {
                        let _ = builder.with_name("vellum").commit();
                        let devices = available_devices();
                        let version = parse_version(ort::info());
                        tracing::info!(library = %path.display(), ?version, ?devices, "loaded onnx runtime");
                        return Ok(Loaded {
                            library: path.clone(),
                            version,
                            devices,
                        });
                    }
                    Err(err) => errors.push(err.to_string()),
                }
            }
            Err(if errors.is_empty() {
                format!("{} was not found", library_name())
            } else {
                errors.join("; ")
            })
        })
        .clone()
}

fn available_devices() -> Vec<Device> {
    let check = |ep: &dyn ExecutionProvider| ep.is_available().unwrap_or(false);
    let mut out = Vec::new();
    if check(&ep::CUDA::default()) {
        out.push(Device::Cuda);
    }
    if check(&ep::DirectML::default()) {
        out.push(Device::DirectMl);
    }
    if check(&ep::CoreML::default()) {
        out.push(Device::CoreMl);
    }
    out.push(Device::Cpu);
    out
}

/// what the settings page shows about the runtime
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RuntimeStatus {
    pub loaded: bool,
    /// the library file in use
    pub library: Option<String>,
    pub version: Option<String>,
    /// devices onnx runtime offers here, best first
    pub devices: Vec<Device>,
    /// the device models run on now
    pub active: Device,
    /// why the active device is not what the settings asked for, or why ai is off
    pub note: Option<String>,
}

/// the loaded runtime, or the reason there is none
pub struct Runtime {
    loaded: Option<Loaded>,
    error: Option<String>,
    platform: Platform,
    /// devices that failed to start a session; models skip them until restart
    broken: Mutex<HashSet<Device>>,
}

impl Runtime {
    /// loads onnx runtime from the first candidate that works
    pub fn load(candidates: &[PathBuf]) -> Self {
        match load_once(candidates) {
            Ok(loaded) => Self::from_loaded(Some(loaded), None),
            Err(err) => {
                tracing::warn!(%err, "ai tools are off");
                Self::from_loaded(None, Some(err))
            }
        }
    }

    /// a runtime that is not there, for tests and for machines without the library
    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self::from_loaded(None, Some(reason.into()))
    }

    fn from_loaded(loaded: Option<Loaded>, error: Option<String>) -> Self {
        Self {
            loaded,
            error,
            platform: Platform::current(),
            broken: Mutex::new(HashSet::new()),
        }
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded.is_some()
    }

    /// devices that can still be tried, best first
    pub fn devices(&self) -> Vec<Device> {
        let Some(loaded) = &self.loaded else {
            return Vec::new();
        };
        let broken = self.broken.lock();
        let mut out: Vec<Device> = self
            .platform
            .preference()
            .iter()
            .copied()
            .filter(|d| loaded.devices.contains(d) && !broken.contains(d))
            .collect();
        if !out.contains(&Device::Cpu) {
            out.push(Device::Cpu);
        }
        out
    }

    /// the device to use for the given setting
    pub fn choose(&self, setting: AiProvider) -> Choice {
        provider::choose(setting, self.platform, &self.devices())
    }

    /// remembers that a device could not start, so later models go straight past it
    pub fn mark_broken(&self, device: Device) {
        if device.is_gpu() {
            self.broken.lock().insert(device);
        }
    }

    pub fn status(&self, setting: AiProvider) -> RuntimeStatus {
        let choice = self.choose(setting);
        let note = match (&self.loaded, &self.error) {
            (None, Some(err)) => Some(format!(
                "ONNX Runtime was not found, so the AI tools are off ({err})."
            )),
            _ => choice.note,
        };
        RuntimeStatus {
            loaded: self.loaded.is_some(),
            library: self
                .loaded
                .as_ref()
                .map(|l| l.library.display().to_string()),
            version: self.loaded.as_ref().and_then(|l| l.version.clone()),
            devices: self.devices(),
            active: choice.device,
            note,
        }
    }

    /// opens a model on one device. a gpu device that cannot start is an error rather
    /// than a quiet switch to the cpu, so the caller can say what happened.
    pub fn session(&self, model: &Path, device: Device) -> Result<Session, AiError> {
        if self.loaded.is_none() {
            return Err(AiError::RuntimeMissing);
        }
        let fail = |message: String| AiError::from_ort(device, &message);
        let mut builder = Session::builder().map_err(|e| fail(e.to_string()))?;
        builder = match device {
            Device::Cpu => builder,
            Device::Cuda => builder
                .with_execution_providers([ep::CUDA::default().build().error_on_failure()])
                .map_err(|e| fail(e.to_string()))?,
            Device::DirectMl => builder
                // directml cannot run with memory patterns or in parallel
                .with_memory_pattern(false)
                .and_then(|b| b.with_parallel_execution(false))
                .and_then(|b| {
                    b.with_execution_providers([
                        ep::DirectML::default().build().error_on_failure()
                    ])
                })
                .map_err(|e| fail(e.to_string()))?,
            Device::CoreMl => builder
                .with_execution_providers([ep::CoreML::default().build().error_on_failure()])
                .map_err(|e| fail(e.to_string()))?,
        };
        builder
            .commit_from_file(model)
            .map_err(|e| fail(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_in_settings_first_and_the_system_last() {
        let data = Path::new("/data/vellum");
        let exe = Path::new("/opt/vellum/bin");
        let paths = candidate_paths(
            Some(Path::new("/mine/ort.so")),
            Some(PathBuf::from("/env/ort.so")),
            Some(exe),
            data,
        );
        let name = library_name();
        assert_eq!(paths[0], PathBuf::from("/mine/ort.so"));
        assert_eq!(paths[1], PathBuf::from("/env/ort.so"));
        assert_eq!(paths[2], exe.join(name));
        assert!(paths.contains(&Path::new("/opt/vellum/lib").join(name)));
        assert!(paths.contains(&data.join("runtime").join(name)));
        assert_eq!(paths.last(), Some(&PathBuf::from(name)));
    }

    #[test]
    fn the_same_path_is_tried_once() {
        let dir = Path::new("/x");
        let same = dir.join(library_name());
        let paths = candidate_paths(Some(&same), Some(same.clone()), Some(dir), dir);
        assert_eq!(paths.iter().filter(|p| **p == same).count(), 1);
    }

    #[test]
    fn reads_the_version_from_the_build_string() {
        let info = "ORT Build Info: git-branch=rel-1.22.0, git-commit-id=26250ae, build type=Release";
        assert_eq!(parse_version(info).as_deref(), Some("1.22.0"));
        assert_eq!(parse_version("no branch here"), None);
    }

    #[test]
    fn a_missing_runtime_says_so_and_uses_nothing() {
        let rt = Runtime::unavailable("libonnxruntime.so was not found");
        assert!(!rt.is_loaded());
        let status = rt.status(AiProvider::Auto);
        assert!(!status.loaded);
        assert!(status.note.unwrap_or_default().contains("not found"));
        assert_eq!(
            rt.session(Path::new("model.onnx"), Device::Cpu).err(),
            Some(AiError::RuntimeMissing)
        );
    }
}
