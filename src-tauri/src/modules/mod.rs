//! Funcionalidades. Um módulo não importa outro, exceto os agregadores
//! (`overview`, `export`, `snapshots`, `profiles`, `assistant`).

pub mod activity;
pub mod app;
pub mod assistant;
pub mod bench;
pub mod bios;
pub mod blackbox;
pub mod bottleneck;
pub mod cleaner;
pub mod crashes;
pub mod diskmap;
pub mod disks;
pub mod drivers;
pub mod eco;
pub mod energy;
pub mod estimate;
pub mod export;
pub mod fans;
pub mod gpu;
pub mod latency;
pub mod library;
pub mod network;
pub mod optimizer;
pub mod overlay;
pub mod overview;
pub mod peripherals;
pub mod profiles;
pub mod ramtest;
pub mod remote;
pub mod rgb;
pub mod sensors;
pub mod snapshots;
pub mod startup;
pub mod stress;
pub mod system;
pub mod throttling;
pub mod tuning;
pub mod usbcom;
pub mod widget;

use crate::core::Ctx;
use std::sync::Arc;

/// Serviços que ficam ativos enquanto o app existe, inclusive na bandeja.
pub fn start_background(ctx: &Arc<Ctx>) {
    blackbox::start(ctx);
    throttling::start(ctx);
    overlay::start(ctx);
    tuning::start(ctx);
    eco::start(ctx);
    fans::start(ctx);
    rgb::start(ctx);
    profiles::start(ctx);
    widget::start(ctx);
    remote::start(ctx);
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
    fans::stop();
    rgb::stop();
    remote::stop();
    widget::stop();
    blackbox::stop();
    latency::stop();
    activity::stop();
    network::stop();
    peripherals::stop();
    overlay::stop();
    bottleneck::shutdown();
    library::shutdown();
    cleaner::shutdown();
    diskmap::shutdown();
    usbcom::shutdown();
    crate::core::fps::stop();
}
