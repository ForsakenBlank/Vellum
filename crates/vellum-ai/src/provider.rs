//! which device runs a model. onnx runtime calls these execution providers; the ui says
//! "device" because that is what people pick.

use serde::Serialize;
use ts_rs::TS;
pub use vellum_core::settings::AiProvider;

/// a device that can run models
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Device {
    Cuda,
    DirectMl,
    CoreMl,
    Cpu,
}

impl Device {
    /// how the settings page names it
    pub fn label(self) -> &'static str {
        match self {
            Self::Cuda => "The graphics card (CUDA)",
            Self::DirectMl => "The graphics card (DirectML)",
            Self::CoreMl => "Core ML",
            Self::Cpu => "The processor",
        }
    }

    /// the name inside a sentence, eg "so Vellum uses DirectML"
    pub fn short(self) -> &'static str {
        match self {
            Self::Cuda => "CUDA",
            Self::DirectMl => "DirectML",
            Self::CoreMl => "Core ML",
            Self::Cpu => "the processor",
        }
    }

    /// the name onnx runtime lists it under
    pub fn ort_name(self) -> &'static str {
        match self {
            Self::Cuda => "CUDAExecutionProvider",
            Self::DirectMl => "DmlExecutionProvider",
            Self::CoreMl => "CoreMLExecutionProvider",
            Self::Cpu => "CPUExecutionProvider",
        }
    }

    pub fn is_gpu(self) -> bool {
        self != Self::Cpu
    }

    /// the device a setting asks for, none for `Auto`
    pub fn from_setting(setting: AiProvider) -> Option<Self> {
        match setting {
            AiProvider::Auto => None,
            AiProvider::Cuda => Some(Self::Cuda),
            AiProvider::DirectMl => Some(Self::DirectMl),
            AiProvider::CoreMl => Some(Self::CoreMl),
            AiProvider::Cpu => Some(Self::Cpu),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    MacOs,
    Linux,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }

    /// best first. cuda beats directml on nvidia cards, and onnx runtime only lists cuda
    /// when its libraries and a driver are really there.
    pub fn preference(self) -> &'static [Device] {
        match self {
            Self::Windows => &[Device::Cuda, Device::DirectMl, Device::Cpu],
            Self::MacOs => &[Device::CoreMl, Device::Cpu],
            Self::Linux => &[Device::Cuda, Device::Cpu],
        }
    }
}

/// the device to use and, when it is not what the settings asked for, why
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub device: Device,
    pub note: Option<String>,
}

/// picks a device from what this computer has. an explicit setting wins when the device is
/// there; otherwise the best one is used and the note says what happened.
pub fn choose(setting: AiProvider, platform: Platform, available: &[Device]) -> Choice {
    let best = platform
        .preference()
        .iter()
        .copied()
        .find(|d| *d == Device::Cpu || available.contains(d))
        .unwrap_or(Device::Cpu);
    match Device::from_setting(setting) {
        None => Choice {
            device: best,
            note: None,
        },
        Some(Device::Cpu) => Choice {
            device: Device::Cpu,
            note: None,
        },
        Some(wanted) if available.contains(&wanted) => Choice {
            device: wanted,
            note: None,
        },
        Some(wanted) => Choice {
            device: best,
            note: Some(format!(
                "{} is not available on this computer, so Vellum uses {}.",
                wanted.short(),
                best.short()
            )),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_picks_the_best_device_per_platform() {
        use Device::*;
        let all = [Cuda, DirectMl, CoreMl, Cpu];
        assert_eq!(
            choose(AiProvider::Auto, Platform::Windows, &all).device,
            Cuda
        );
        assert_eq!(
            choose(AiProvider::Auto, Platform::Windows, &[DirectMl, Cpu]).device,
            DirectMl
        );
        assert_eq!(
            choose(AiProvider::Auto, Platform::MacOs, &all).device,
            CoreMl
        );
        assert_eq!(
            choose(AiProvider::Auto, Platform::Linux, &[Cpu]).device,
            Cpu
        );
        // the cpu is always there even when onnx runtime lists nothing
        assert_eq!(choose(AiProvider::Auto, Platform::Linux, &[]).device, Cpu);
    }

    #[test]
    fn a_setting_wins_when_the_device_is_there() {
        use Device::*;
        let windows = [Cuda, DirectMl, Cpu];
        let pick = choose(AiProvider::DirectMl, Platform::Windows, &windows);
        assert_eq!(
            pick,
            Choice {
                device: DirectMl,
                note: None
            }
        );
        assert_eq!(
            choose(AiProvider::Cpu, Platform::Windows, &windows).device,
            Cpu
        );
    }

    #[test]
    fn a_missing_device_falls_back_and_says_so() {
        use Device::*;
        let pick = choose(AiProvider::Cuda, Platform::Windows, &[DirectMl, Cpu]);
        assert_eq!(pick.device, DirectMl);
        let note = pick.note.unwrap_or_default();
        assert_eq!(
            note,
            "CUDA is not available on this computer, so Vellum uses DirectML."
        );
        assert_eq!(
            choose(AiProvider::CoreMl, Platform::Linux, &[Cpu]).device,
            Cpu
        );
    }
}
