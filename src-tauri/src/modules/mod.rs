//! Features. One module doesn't import another, except the aggregators (`overview`, `export`, `snapshots`, `profiles`,
//! `assistant`, `ai`, `remote`).

pub mod activity;
pub mod ai;
pub mod app;
pub mod assistant;
pub mod bench;
pub mod bios;
pub mod blackbox;
pub mod bottleneck;
pub mod cleaner;
pub mod components;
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

/// Services that stay active while the app exists, including in the tray.
pub fn start_background(ctx: &Arc<Ctx>) {
    app::start(ctx);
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
    ai::start(ctx);
}

/// Stops heavy loads when the main window closes.
pub fn stop_tests() {
    snapshots::shutdown();
    stress::shutdown();
    ramtest::shutdown();
    bench::shutdown();
    ai::stop_tests();
}

/// The 3D window was closed by the person.
pub fn scene_closed() {
    stress::scene_closed();
    bench::scene_closed();
}

/// Orderly shutdown: returns hardware and sessions to their normal state.
pub fn shutdown(ctx: &Arc<Ctx>) {
    stop_tests();
    profiles::stop(ctx);
    fans::stop();
    rgb::stop();
    remote::stop();
    ai::shutdown();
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
    components::shutdown();
    usbcom::shutdown();
    crate::core::fps::stop();
}
