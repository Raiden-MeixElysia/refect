//! Refect's real-time audio engine, with one backend per platform.

mod devices;
mod engine;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

pub use devices::{AppStream, OutputDevice, Snapshot, next_output};
pub use engine::{CHANNELS, Levels, SPECTRUM_BARS, Shared, Status};
#[cfg(target_os = "linux")]
pub use linux::{Handle, SINK_NAME, system};
pub use refect_dsp::SAMPLE_RATE;
#[cfg(windows)]
pub use windows::{Handle, system};
