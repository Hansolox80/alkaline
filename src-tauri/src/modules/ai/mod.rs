//! Local AI: what this PC can run, the programs that run it, the models on the drives, benchmarks, a chat and the care that
//! the hardware needs. Nothing here works in the background, except the server that the person turned on. A model opened by
//! a message leaves the memory by itself.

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
pub mod rounds;
pub mod runs;
pub mod runtime;
pub mod savings;
pub mod server;
pub mod settings;
pub mod share;
pub mod talk;
pub mod text;
pub mod vram;

pub use crate::core::ai_programs as programs;

use crate::core::providers::gpu::GpuLive;
use crate::core::telemetry::Snapshot;
use crate::core::{Ctx, Res};
use serde::Serialize;
use std::sync::Arc;

pub fn start(ctx: &Arc<Ctx>) {
    mode::start(ctx);
}

/// What ends with the main window. The server that the person turned on stays, because other programs may be using it.
pub fn stop_tests() {
    bench::shutdown();
    chat::shutdown();
    server::window_closed();
}

pub fn shutdown() {
    share::stop();
    server::close();
    models::shutdown();
    files::shutdown();
}

/// The dedicated card that runs the models.
pub fn card(s: &Snapshot) -> Option<&GpuLive> {
    s.gpu().filter(|g| !g.integrated)
}

/// This PC has some graphics chip, even one that is asleep now.
pub fn has_gpu(ctx: &Ctx) -> bool {
    !ctx.hub.gpus.lock().adapters.is_empty()
}

/// The part of the report of the PC about AI.
#[derive(Serialize)]
pub struct Report {
    hardware: hardware::Hardware,
    runs: Vec<runs::Run>,
}

pub fn report(ctx: &Arc<Ctx>) -> Res<Report> {
    Ok(Report { hardware: hardware::status(ctx, ())?, runs: runs::brief(ctx) })
}
