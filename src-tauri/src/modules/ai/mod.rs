//! Local AI: what this PC can run, the programs that run it, the models on the drives, benchmarks, a chat and the care that
//! the hardware needs. Nothing here works in the background, except the server that the person turned on.

pub mod accel;
pub mod bench;
pub mod calc;
pub mod catalog;
pub mod chat;
pub mod commands;
pub mod diagnose;
pub mod drive;
pub mod engine;
pub mod env;
pub mod files;
pub mod gguf;
pub mod gpus;
pub mod guides;
pub mod hardware;
pub mod media;
pub mod mode;
pub mod models;
pub mod ports;
pub mod programs;
pub mod runs;
pub mod savings;
pub mod server;
pub mod settings;
pub mod share;
pub mod talk;
pub mod text;
pub mod vram;

use crate::core::providers::gpu::GpuLive;
use crate::core::telemetry::Snapshot;

/// The dedicated card that runs the models.
pub fn card(s: &Snapshot) -> Option<&GpuLive> {
    s.gpu().filter(|g| !g.integrated)
}
