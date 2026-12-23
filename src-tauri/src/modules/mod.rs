//! Funcionalidades. Um módulo não importa outro, exceto os agregadores
//! (`overview`, `export`, `snapshots`, `profiles`, `assistant`).

pub mod activity;
pub mod app;
pub mod blackbox;
pub mod crashes;
pub mod disks;
pub mod energy;
pub mod export;
pub mod gpu;
pub mod latency;
pub mod network;
pub mod overview;
pub mod peripherals;
pub mod sensors;
pub mod system;
pub mod throttling;

use crate::core::Ctx;
use std::sync::Arc;

/// Serviços que ficam ativos enquanto o app existe, inclusive na bandeja.
pub fn start_background(ctx: &Arc<Ctx>) {
    blackbox::start(ctx);
    throttling::start(ctx);
}

/// Encerramento ordenado: devolve hardware e sessões ao estado normal.
pub fn shutdown(_ctx: &Arc<Ctx>) {
    blackbox::stop();
    latency::stop();
    activity::stop();
    network::stop();
    peripherals::stop();
}
