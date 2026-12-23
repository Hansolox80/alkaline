//! Funcionalidades. Um módulo não importa outro, exceto os agregadores
//! (`overview`, `export`, `snapshots`, `profiles`, `assistant`).

pub mod activity;
pub mod app;
pub mod bench;
pub mod blackbox;
pub mod bottleneck;
pub mod crashes;
pub mod disks;
pub mod energy;
pub mod estimate;
pub mod export;
pub mod gpu;
pub mod latency;
pub mod library;
pub mod network;
pub mod overlay;
pub mod overview;
pub mod peripherals;
pub mod profiles;
pub mod ramtest;
pub mod sensors;
pub mod snapshots;
pub mod stress;
pub mod system;
pub mod throttling;

use crate::core::Ctx;
use std::sync::Arc;

/// Serviços que ficam ativos enquanto o app existe, inclusive na bandeja.
pub fn start_background(ctx: &Arc<Ctx>) {
    blackbox::start(ctx);
    throttling::start(ctx);
    overlay::start(ctx);
    profiles::start(ctx);
}

/// Interrompe cargas pesadas quando a janela principal fecha.
pub fn stop_tests() {
    snapshots::shutdown();
    stress::shutdown();
    ramtest::shutdown();
    bench::shutdown();
}

/// A janela 3D foi fechada pela pessoa.
pub fn scene_closed() {
    stress::scene_closed();
    bench::scene_closed();
}

/// Encerramento ordenado: devolve hardware e sessões ao estado normal.
pub fn shutdown(ctx: &Arc<Ctx>) {
    stop_tests();
    profiles::stop(ctx);
    blackbox::stop();
    latency::stop();
    activity::stop();
    network::stop();
    peripherals::stop();
    overlay::stop();
    bottleneck::shutdown();
    library::shutdown();
    crate::core::fps::stop();
}
