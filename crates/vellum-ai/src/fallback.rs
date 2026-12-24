//! what to do when a model runs out of memory: try again in tiles, then on the processor,
//! and tell the user in plain words what happened.
//!
//! the plan is a list of attempts worked through in order. running out of memory moves to
//! the next attempt. a graphics card that cannot run the model at all (its execution
//! provider failed to start) skips straight to the processor, since smaller tiles will not
//! help. any other error, or a cancel, stops at once.

use crate::error::AiError;
use crate::provider::Device;
use crate::tiles;

/// one way of running a model
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attempt {
    /// the whole image in one go
    Whole { device: Device },
    /// in square tiles of this many pixels
    Tiled { device: Device, tile: u32 },
}

impl Attempt {
    pub fn device(&self) -> Device {
        match self {
            Self::Whole { device } | Self::Tiled { device, .. } => *device,
        }
    }

    pub fn tile(&self) -> Option<u32> {
        match self {
            Self::Whole { .. } => None,
            Self::Tiled { tile, .. } => Some(*tile),
        }
    }
}

/// how a model may be split up
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tiling {
    /// the model needs the whole picture, eg it resizes it to a fixed size anyway
    Never,
    /// tiles may be used, starting at `start` pixels and halving down to `min`, each a
    /// multiple of `align`
    Allowed { start: u32, align: u32, min: u32 },
    /// never the whole picture at once, eg because the answer is many times its size and
    /// asking for that much memory can take the app down instead of failing. an image
    /// smaller than a tile is one tile.
    Always { start: u32, align: u32, min: u32 },
}

/// the attempts for an image of `width` by `height` on `device`: the whole image if that is
/// allowed, then smaller and smaller tiles, then the same again on the processor
pub fn plan(device: Device, width: u32, height: u32, tiling: Tiling) -> Vec<Attempt> {
    let ladder = match tiling {
        Tiling::Never => Vec::new(),
        Tiling::Allowed { start, align, min } => {
            tiles::tile_ladder(width, height, start, align, min)
        }
        Tiling::Always { start, align, min } => {
            std::iter::successors(Some(start), |&t| tiles::smaller_tile(t, align, min)).collect()
        }
    };
    let whole = !matches!(tiling, Tiling::Always { .. });
    let mut out = Vec::new();
    let mut devices = vec![device];
    if device != Device::Cpu {
        devices.push(Device::Cpu);
    }
    for device in devices {
        if whole {
            out.push(Attempt::Whole { device });
        }
        out.extend(ladder.iter().map(|&tile| Attempt::Tiled { device, tile }));
    }
    out
}

/// what happened on the way to a result, for the job message or a notification
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fallback {
    /// the attempt that worked
    pub used: Attempt,
    /// a sentence for the user, none when the first attempt worked
    pub message: Option<String>,
    /// a graphics card that could not start this model, so the runtime can skip it next time
    pub broken: Option<Device>,
}

/// works through `attempts`, calling `run` for each until one succeeds
pub fn run<T>(
    attempts: &[Attempt],
    mut run: impl FnMut(&Attempt) -> Result<T, AiError>,
) -> Result<(T, Fallback), AiError> {
    let mut out_of_memory: Vec<Device> = Vec::new();
    let mut broken: Option<Device> = None;
    let mut last_err = AiError::Inference("there was nothing to run".into());
    let mut skip_gpu = false;
    for attempt in attempts {
        let device = attempt.device();
        if skip_gpu && device.is_gpu() {
            continue;
        }
        match run(attempt) {
            Ok(value) => {
                let message = explain(attempts.first(), attempt, &out_of_memory, broken);
                return Ok((
                    value,
                    Fallback {
                        used: *attempt,
                        message,
                        broken,
                    },
                ));
            }
            Err(AiError::OutOfMemory(d)) => {
                if !out_of_memory.contains(&d) {
                    out_of_memory.push(d);
                }
                last_err = AiError::OutOfMemory(d);
            }
            Err(AiError::Inference(message)) if device.is_gpu() => {
                tracing::warn!(?device, %message, "the graphics card could not run the model");
                broken = Some(device);
                skip_gpu = true;
                last_err = AiError::Inference(message);
            }
            Err(other) => return Err(other),
        }
    }
    Err(match last_err {
        AiError::OutOfMemory(_) => AiError::NotEnoughMemory,
        other => other,
    })
}

fn explain(
    first: Option<&Attempt>,
    used: &Attempt,
    out_of_memory: &[Device],
    broken: Option<Device>,
) -> Option<String> {
    if first == Some(used) {
        return None;
    }
    let gpu_ran_out = out_of_memory.iter().any(|d| d.is_gpu());
    let cpu_ran_out = out_of_memory.contains(&Device::Cpu);
    let pieces = used
        .tile()
        .map(|t| format!(" in {t} by {t} pixel pieces"))
        .unwrap_or_default();
    Some(match (used.device(), broken) {
        (Device::Cpu, Some(card)) => format!(
            "{} could not run this model, so the processor did it{pieces}. That is slower; the result is the same.",
            card.label()
        ),
        (Device::Cpu, None) if gpu_ran_out => format!(
            "The graphics card ran out of memory, so the processor did it{pieces}. That is slower; the result is the same."
        ),
        (Device::Cpu, None) if cpu_ran_out => format!(
            "There was not enough memory for the whole image at once, so Vellum did it{pieces}. The result is the same."
        ),
        (_, _) => format!(
            "The graphics card ran out of memory for the whole image, so Vellum did it{pieces}. The result is the same."
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TILING: Tiling = Tiling::Allowed {
        start: 1024,
        align: 32,
        min: 256,
    };

    #[test]
    fn some_models_never_see_the_whole_picture() {
        let tiling = Tiling::Always {
            start: 256,
            align: 32,
            min: 128,
        };
        for (w, h) in [(4000, 3000), (100, 100)] {
            assert_eq!(
                plan(Device::Cpu, w, h, tiling),
                vec![
                    Attempt::Tiled {
                        device: Device::Cpu,
                        tile: 256
                    },
                    Attempt::Tiled {
                        device: Device::Cpu,
                        tile: 128
                    },
                ]
            );
        }
        // tiles are how it always works, so using them is not worth a message
        let attempts = plan(Device::Cpu, 4000, 3000, tiling);
        let (_, fb) = run(&attempts, |_| Ok(())).unwrap();
        assert_eq!(fb.message, None);
    }

    #[test]
    fn plans_tiles_then_the_processor() {
        use Attempt::*;
        let p = plan(Device::Cuda, 4000, 3000, TILING);
        assert_eq!(
            p,
            vec![
                Whole {
                    device: Device::Cuda
                },
                Tiled {
                    device: Device::Cuda,
                    tile: 1024
                },
                Tiled {
                    device: Device::Cuda,
                    tile: 512
                },
                Tiled {
                    device: Device::Cuda,
                    tile: 256
                },
                Whole {
                    device: Device::Cpu
                },
                Tiled {
                    device: Device::Cpu,
                    tile: 1024
                },
                Tiled {
                    device: Device::Cpu,
                    tile: 512
                },
                Tiled {
                    device: Device::Cpu,
                    tile: 256
                },
            ]
        );
        assert_eq!(
            plan(Device::DirectMl, 4000, 3000, Tiling::Never),
            vec![
                Whole {
                    device: Device::DirectMl
                },
                Whole {
                    device: Device::Cpu
                }
            ]
        );
        assert_eq!(
            plan(Device::Cpu, 300, 300, TILING),
            vec![
                Whole {
                    device: Device::Cpu
                },
                Tiled {
                    device: Device::Cpu,
                    tile: 256
                }
            ]
        );
    }

    #[test]
    fn the_first_attempt_working_says_nothing() {
        let attempts = plan(Device::Cuda, 2000, 2000, TILING);
        let (value, fb) = run(&attempts, |_| Ok(7)).unwrap();
        assert_eq!(value, 7);
        assert_eq!(fb.used, attempts[0]);
        assert_eq!(fb.message, None);
        assert_eq!(fb.broken, None);
    }

    #[test]
    fn running_out_of_memory_moves_to_tiles() {
        let attempts = plan(Device::Cuda, 2000, 2000, TILING);
        let (_, fb) = run(&attempts, |a| match a.tile() {
            Some(t) if t <= 512 => Ok(()),
            _ => Err(AiError::OutOfMemory(a.device())),
        })
        .unwrap();
        assert_eq!(
            fb.used,
            Attempt::Tiled {
                device: Device::Cuda,
                tile: 512
            }
        );
        assert_eq!(
            fb.message.as_deref(),
            Some(
                "The graphics card ran out of memory for the whole image, so Vellum did it in 512 by 512 pixel pieces. The result is the same."
            )
        );
    }

    #[test]
    fn the_processor_is_the_last_resort() {
        let attempts = plan(Device::Cuda, 2000, 2000, TILING);
        let mut tried = Vec::new();
        let (_, fb) = run(&attempts, |a| {
            tried.push(*a);
            if a.device() == Device::Cpu {
                Ok(())
            } else {
                Err(AiError::OutOfMemory(a.device()))
            }
        })
        .unwrap();
        assert_eq!(tried.len(), 5);
        assert_eq!(
            fb.used,
            Attempt::Whole {
                device: Device::Cpu
            }
        );
        assert!(
            fb.message
                .unwrap_or_default()
                .starts_with("The graphics card ran out of memory, so the processor did it.")
        );
    }

    #[test]
    fn a_card_that_cannot_start_goes_straight_to_the_processor() {
        let attempts = plan(Device::DirectMl, 2000, 2000, TILING);
        let mut tried = Vec::new();
        let (_, fb) = run(&attempts, |a| {
            tried.push(*a);
            if a.device() == Device::Cpu {
                Ok(())
            } else {
                Err(AiError::Inference("DML device removed".into()))
            }
        })
        .unwrap();
        // one try on the card, not one per tile size
        assert_eq!(
            tried,
            vec![
                Attempt::Whole {
                    device: Device::DirectMl
                },
                Attempt::Whole {
                    device: Device::Cpu
                }
            ]
        );
        assert_eq!(fb.broken, Some(Device::DirectMl));
        assert!(
            fb.message
                .unwrap_or_default()
                .contains("could not run this model")
        );
    }

    #[test]
    fn cancel_and_real_errors_stop_at_once() {
        let attempts = plan(Device::Cuda, 2000, 2000, TILING);
        let mut calls = 0;
        let err = run::<()>(&attempts, |_| {
            calls += 1;
            Err(AiError::Cancelled)
        })
        .unwrap_err();
        assert_eq!((err, calls), (AiError::Cancelled, 1));
        let cpu = plan(Device::Cpu, 2000, 2000, TILING);
        let err = run::<()>(&cpu, |_| Err(AiError::Inference("bad input".into()))).unwrap_err();
        assert_eq!(err, AiError::Inference("bad input".into()));
    }

    #[test]
    fn out_of_memory_everywhere_says_what_to_do() {
        let attempts = plan(Device::Cuda, 2000, 2000, TILING);
        let err = run::<()>(&attempts, |a| Err(AiError::OutOfMemory(a.device()))).unwrap_err();
        assert_eq!(err, AiError::NotEnoughMemory);
        assert!(err.to_string().contains("Close other apps"), "{err}");
    }
}
