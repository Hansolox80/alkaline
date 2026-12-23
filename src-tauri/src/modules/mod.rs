//! Funcionalidades. Um módulo não importa outro, exceto os agregadores
//! (`overview`, `export`, `snapshots`, `profiles`, `assistant`).

pub mod app;
pub mod blackbox;
pub mod disks;
pub mod energy;
pub mod export;
pub mod gpu;
pub mod overview;
pub mod sensors;
pub mod system;

use crate::core::Ctx;
use std::sync::Arc;

/// Serviços que ficam ativos enquanto o app existe, inclusive na bandeja.
pub fn start_background(ctx: &Arc<Ctx>) {
    blackbox::start(ctx);
}

/// Encerramento ordenado: devolve hardware e sessões ao estado normal.
pub fn shutdown(_ctx: &Arc<Ctx>) {
    blackbox::stop();
}
