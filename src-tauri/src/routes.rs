//! Single table of commands. The interface, the command line and the development bridge all go through here.

use crate::core::{ApiError, Ctx, Res};
use crate::modules::*;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{Map, Value};
use std::sync::Arc;

macro_rules! routes {
    ($($name:literal => $handler:path),* $(,)?) => {
        pub const COMMANDS: &[&str] = &[$($name),*];

        /// Runs a command and returns the result already as JSON.
        pub fn dispatch(ctx: &Arc<Ctx>, cmd: &str, args: Value) -> Res<String> {
            match cmd {
                $($name => call(ctx, args, $handler),)*
                _ => Err(ApiError::invalid(format!("Unknown command: {cmd}"))),
            }
        }
    };
}

routes! {
    "app.info" => app::info,
    "app.live" => app::live,
    "app.unfollow" => app::unfollow,
    "app.setConfig" => app::set_config,
    "app.elevate" => app::elevate,
    "app.window" => app::window,
    "app.lab" => app::lab,
    "app.labClose" => app::lab_close,
    "app.open" => app::open,
    "app.reveal" => app::reveal_path,
    "app.changes" => app::changes,
    "app.revert" => app::revert,
    "app.revertAll" => app::revert_all,
    "app.pickFolder" => app::pick_folder,
    "app.restorePoints" => app::restore_points,
    "app.createRestorePoint" => app::create_restore_point,
    "app.autostart" => app::autostart,
    "app.setAutostart" => app::set_autostart,

    "components.status" => components::status,
    "components.check" => components::check,
    "components.install" => components::install,
    "components.stop" => components::stop,
    "components.remove" => components::remove,

    "overview.audit" => overview::audit,
    "overview.fix" => overview::fix,
    "assistant.status" => assistant::status,
    "assistant.apply" => assistant::apply,
    "assistant.undo" => assistant::undo,
    "assistant.mark" => assistant::mark,
    "assistant.validate" => assistant::validate,
    "blackbox.status" => blackbox::status,
    "blackbox.history" => blackbox::history,
    "blackbox.enable" => blackbox::enable,
    "blackbox.incidents" => blackbox::incidents,
    "blackbox.incident" => blackbox::incident,
    "blackbox.deleteIncident" => blackbox::delete_incident,

    "system.info" => system::info,
    "system.buses" => system::buses,
    "sensors.list" => sensors::list,
    "sensors.reset" => sensors::reset,
    "sensors.history" => sensors::history,
    "sensors.providers" => sensors::providers,
    "gpu.list" => gpu::list,
    "gpu.look" => gpu::look,
    "disks.list" => disks::list,
    "energy.status" => energy::status,
    "crashes.list" => crashes::list,
    "latency.status" => latency::status,
    "latency.reset" => latency::reset,
    "throttling.status" => throttling::status,
    "activity.status" => activity::status,
    "activity.memory" => activity::memory::status,

    "stress.start" => stress::start,
    "stress.status" => stress::status,
    "stress.stop" => stress::stop,
    "stress.beat" => stress::beat,
    "stress.history" => stress::history,
    "stress.clearHistory" => stress::clear_history,
    "ramtest.room" => ramtest::room,
    "ramtest.start" => ramtest::start,
    "ramtest.status" => ramtest::status,
    "ramtest.stop" => ramtest::stop,
    "bench.setup" => bench::setup,
    "bench.start" => bench::start,
    "bench.status" => bench::status,
    "bench.stop" => bench::stop,
    "bench.beat" => bench::beat,
    "bench.results" => bench::results,
    "bench.deleteResult" => bench::delete_result,
    "snapshots.list" => snapshots::list,
    "snapshots.start" => snapshots::start,
    "snapshots.status" => snapshots::status,
    "snapshots.stop" => snapshots::stop,
    "snapshots.rename" => snapshots::rename,
    "snapshots.delete" => snapshots::delete,
    "estimate.options" => estimate::options,
    "estimate.table" => estimate::table,
    "estimate.online" => estimate::online,
    "library.list" => library::list,
    "library.measure" => library::measure,
    "library.status" => library::status,
    "library.stop" => library::stop,
    "library.detail" => library::detail,
    "library.clean" => library::clean,
    "library.launch" => library::launch,
    "profiles.status" => profiles::status,
    "profiles.save" => profiles::save,
    "profiles.delete" => profiles::delete,
    "profiles.apps" => profiles::list_apps,
    "profiles.pickExe" => profiles::pick_exe,
    "bottleneck.now" => bottleneck::now,
    "bottleneck.start" => bottleneck::start,
    "bottleneck.status" => bottleneck::status,
    "bottleneck.stop" => bottleneck::stop,
    "bottleneck.history" => bottleneck::history,
    "bottleneck.delete" => bottleneck::delete,
    "overlay.status" => overlay::status,
    "overlay.set" => overlay::set,
    "overlay.hotkey" => overlay::hotkey,
    "network.info" => network::info,
    "network.lagStart" => network::lag_start,
    "network.lagStatus" => network::lag_status,
    "network.lagStop" => network::lag_stop,
    "network.bloatStart" => network::bloat_start,
    "network.bloatStatus" => network::bloat_status,
    "network.bloatStop" => network::bloat_stop,
    "network.ping" => network::ping_status,
    "network.scanStart" => network::scan_start,
    "network.scanStatus" => network::scan_status,
    "network.scanStop" => network::scan_stop,
    "peripherals.monitors" => peripherals::monitors,
    "peripherals.mouse" => peripherals::mouse,
    "peripherals.mouseReset" => peripherals::mouse_reset,
    "peripherals.keys" => peripherals::keys,
    "peripherals.keysReset" => peripherals::keys_reset,

    "tuning.status" => tuning::status,
    "tuning.set" => tuning::set,
    "remote.status" => remote::status,
    "remote.enable" => remote::enable,
    "remote.config" => remote::config,
    "remote.renew" => remote::renew,
    "remote.allow" => remote::allow,
    "remote.display" => remote::display,
    "widget.status" => widget::status,
    "widget.enable" => widget::enable,
    "widget.config" => widget::config,
    "rgb.status" => rgb::status,
    "rgb.enable" => rgb::enable,
    "rgb.set" => rgb::set,
    "rgb.config" => rgb::config,
    "rgb.open" => rgb::open,
    "rgb.choose" => rgb::choose,
    "rgb.refresh" => rgb::refresh,
    "rgb.resize" => rgb::resize,
    "rgb.savePreset" => rgb::save_preset,
    "rgb.applyPreset" => rgb::apply_preset,
    "rgb.deletePreset" => rgb::delete_preset,
    "rgb.console" => rgb::console,
    "rgb.clearConsole" => rgb::clear_console,

    "drivers.info" => drivers::info,
    "drivers.check" => drivers::check,
    "drivers.status" => drivers::status,
    "drivers.stop" => drivers::stop,
    "eco.status" => eco::status,
    "eco.set" => eco::set,
    "fans.status" => fans::status,
    "fans.save" => fans::save,
    "fans.power" => fans::power,
    "fans.identify" => fans::identify,
    "bios.info" => bios::info,
    "bios.restart" => bios::restart,

    "optimizer.status" => optimizer::status,
    "optimizer.preview" => optimizer::preview,
    "optimizer.set" => optimizer::set,
    "optimizer.undo" => optimizer::undo,
    "optimizer.undoAll" => optimizer::undo_all,
    "optimizer.memory" => optimizer::memory::status,
    "optimizer.emptyStandby" => optimizer::memory::empty,
    "optimizer.drives" => optimizer::drives::status,
    "optimizer.trim" => optimizer::drives::trim,
    "optimizer.trimJob" => optimizer::drives::job,
    "optimizer.dns" => optimizer::network::dns_status,
    "optimizer.setDns" => optimizer::network::set_dns,
    "optimizer.testDns" => optimizer::network::test_dns,
    "optimizer.flushDns" => optimizer::network::flush_dns,
    "optimizer.cards" => optimizer::network::cards,
    "optimizer.setCard" => optimizer::network::set_card,
    "optimizer.timer" => optimizer::timer,
    "optimizer.services" => optimizer::services::status,
    "optimizer.setService" => optimizer::services::set,
    "optimizer.apps" => optimizer::programs::list,
    "optimizer.close" => optimizer::programs::close,
    "optimizer.reopen" => optimizer::programs::reopen,
    "startup.list" => startup::list,
    "startup.set" => startup::set,
    "usbcom.list" => usbcom::list,
    "usbcom.status" => usbcom::status,
    "usbcom.remove" => usbcom::remove,
    "usbcom.free" => usbcom::free,
    "usbcom.undo" => usbcom::undo,
    "cleaner.status" => cleaner::status,
    "cleaner.start" => cleaner::start,
    "cleaner.stop" => cleaner::stop,
    "cleaner.clean" => cleaner::clean,
    "diskmap.volumes" => diskmap::volumes,
    "diskmap.status" => diskmap::status,
    "diskmap.start" => diskmap::start,
    "diskmap.stop" => diskmap::stop,
    "diskmap.view" => diskmap::view,

    "ai.settings" => ai::settings::status,
    "ai.save" => ai::settings::save,
    "ai.resetTotals" => ai::settings::reset_totals,
    "ai.hardware" => ai::hardware::status,
    "ai.matrix" => ai::calc::sizes,
    "ai.calc" => ai::calc::status,
    "ai.upgrade" => ai::calc::upgrade,
    "ai.measureDrive" => ai::drive::measure,
    "ai.accelerators" => ai::accel::status,
    "ai.programs" => ai::runtime::programs,
    "ai.runtimes" => ai::runtime::status,
    "ai.setRuntime" => ai::runtime::set,
    "ai.saveRuntime" => ai::runtime::save,
    "ai.testRuntime" => ai::runtime::test,
    "ai.startRuntime" => ai::runtime::start,
    "ai.unload" => ai::runtime::unload,
    "ai.server" => ai::server::status,
    "ai.serverLog" => ai::server::log,
    "ai.serverStart" => ai::server::start,
    "ai.serverKeep" => ai::server::keep,
    "ai.serverStop" => ai::server::stop,
    "ai.env" => ai::env::status,
    "ai.setEnv" => ai::env::set,
    "ai.vram" => ai::vram::status,
    "ai.closeVram" => ai::vram::close,
    "ai.scan" => ai::models::status,
    "ai.scanStart" => ai::models::start,
    "ai.scanStop" => ai::models::stop,
    "ai.inspect" => ai::files::inspect,
    "ai.chooseFile" => ai::files::choose,
    "ai.file" => ai::files::status,
    "ai.fileStart" => ai::files::start,
    "ai.fileStop" => ai::files::stop,
    "ai.deleteFiles" => ai::files::delete,
    "ai.official" => ai::files::official,
    "ai.catalog" => ai::catalog::list,
    "ai.bench" => ai::bench::status,
    "ai.benchStart" => ai::bench::start,
    "ai.benchStop" => ai::bench::stop,
    "ai.runs" => ai::runs::list,
    "ai.deleteRun" => ai::runs::delete,
    "ai.ask" => ai::chat::ask,
    "ai.answer" => ai::chat::answer,
    "ai.stopAnswer" => ai::chat::stop,
    "ai.arena" => ai::chat::arena_status,
    "ai.arenaStart" => ai::chat::arena_start,
    "ai.arenaStop" => ai::chat::arena_stop,
    "ai.diagnosis" => ai::diagnose::status,
    "ai.commands" => ai::commands::status,
    "ai.tokens" => ai::text::count,
    "ai.mode" => ai::mode::status,
    "ai.setMode" => ai::mode::set,
    "ai.ports" => ai::ports::audit,
    "ai.endpoints" => ai::ports::endpoints,
    "ai.freeMemory" => ai::ports::free,
    "ai.share" => ai::share::status,
    "ai.setShare" => ai::share::set,
    "ai.allowShare" => ai::share::allow,
    "ai.savings" => ai::savings::status,
    "ai.pick" => ai::guides::pick,
    "ai.trouble" => ai::guides::trouble,
    "ai.media" => ai::media::status,

    "export.report" => export::report,
    "export.save" => export::save,
}

/// Images generated by the backend, as raw bytes. Empty when there is nothing to show.
pub fn image(ctx: &Arc<Ctx>, source: &str) -> Vec<u8> {
    match source {
        "bench" => crate::core::frames::bytes(),
        "overlay" => overlay::preview(ctx),
        _ => vec![],
    }
}

fn call<A: DeserializeOwned, T: Serialize>(
    ctx: &Arc<Ctx>,
    args: Value,
    f: impl FnOnce(&Arc<Ctx>, A) -> Res<T>,
) -> Res<String> {
    let r = f(ctx, parse_args(args)?)?;
    serde_json::to_string(&r).map_err(|e| ApiError::new(format!("Failed to build the answer: {e}")))
}

/// Accepts `null`, `{}` or missing arguments both for `()` and for structs with optional fields.
fn parse_args<A: DeserializeOwned>(args: Value) -> Res<A> {
    let empty = args.is_null() || args.as_object().is_some_and(Map::is_empty);
    let r = if empty {
        serde_json::from_value(Value::Null).or_else(|_| serde_json::from_value(Value::Object(Map::new())))
    } else {
        serde_json::from_value(args)
    };
    r.map_err(|e| ApiError::invalid(format!("Invalid arguments: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::heap::held;
    use crate::core::paths::{temp_dir, Paths};
    use serde_json::json;
    use std::collections::BTreeSet;

    #[test]
    fn empty_arguments() {
        assert!(parse_args::<()>(Value::Null).is_ok());
        assert!(parse_args::<()>(json!({})).is_ok());
        assert!(parse_args::<disks::Args>(Value::Null).is_ok());
        assert!(parse_args::<app::RevertArgs>(Value::Null).is_err());
    }

    /// The TypeScript contract has to declare exactly the commands registered here.
    #[test]
    fn contract_types_ipc_ts() {
        let ts = include_str!("../../src/types/ipc.ts");
        let body =
            ts.split("export interface Commands {").nth(1).expect("interface Commands").split("\n}").next().unwrap();
        let declared: BTreeSet<&str> = body
            .lines()
            .filter_map(|l| {
                l.trim().strip_prefix('\'')?.split_once('\'').filter(|(_, r)| r.starts_with(':')).map(|x| x.0)
            })
            .collect();
        let real: BTreeSet<&str> = COMMANDS.iter().copied().collect();
        assert_eq!(real.len(), COMMANDS.len(), "duplicate command");
        assert_eq!(declared.difference(&real).collect::<Vec<_>>(), Vec::<&&str>::new(), "only in TypeScript");
        assert_eq!(real.difference(&declared).collect::<Vec<_>>(), Vec::<&&str>::new(), "only in Rust");
    }

    /// Every read command has to answer without a panic on a PC without any sensor (Wine).
    #[test]
    fn reads_answer_without_hardware() {
        const READS: [&str; 28] = [
            "ai.settings",
            "ai.hardware",
            "ai.matrix",
            "ai.accelerators",
            "ai.programs",
            "ai.runtimes",
            "ai.server",
            "ai.env",
            "ai.vram",
            "ai.scan",
            "ai.file",
            "ai.catalog",
            "ai.bench",
            "ai.runs",
            "ai.arena",
            "ai.diagnosis",
            "ai.mode",
            "ai.ports",
            "ai.endpoints",
            "ai.share",
            "ai.savings",
            "ai.media",
            "optimizer.memory",
            "optimizer.drives",
            "optimizer.trimJob",
            "optimizer.dns",
            "optimizer.timer",
            "optimizer.services",
        ];
        let ctx = Ctx::new(Paths::at(temp_dir("routes")));
        for cmd in COMMANDS.iter().filter(|c| {
            READS.contains(c)
                || [".info", ".list", ".status", ".audit", ".buses", ".providers", ".changes"]
                    .iter()
                    .any(|s| c.ends_with(s))
        }) {
            let r = dispatch(&ctx, cmd, Value::Null);
            if let Err(e) = r {
                assert_ne!(e.code, "invalid", "{cmd}: {e}");
            }
        }
    }

    /// Wine answers zero in `GetProcessHandleCount`; the system table works on both.
    unsafe fn handle_table() -> u32 {
        use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};
        const EXTENDED_HANDLES: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(64);
        let mut buf = vec![0u64; 1 << 20];
        let mut len = 0;
        let size = (buf.len() * 8) as u32;
        let r = unsafe { NtQuerySystemInformation(EXTENDED_HANDLES, buf.as_mut_ptr().cast(), size, &mut len) };
        assert!(r.is_ok(), "handle table: {r:?}");
        // Header of 2 words and entries of 5: address, process, handle, access and attributes.
        buf[2..].as_chunks::<5>().0.iter().take(buf[0] as usize).filter(|e| e[1] == std::process::id() as u64).count()
            as u32
    }

    /// Handles, threads, graphic objects and bytes of memory of this process.
    fn resources() -> [i64; 5] {
        use windows::Win32::System::Diagnostics::ToolHelp::*;
        use windows::Win32::System::Threading::*;
        let (mut handles, mut threads) = (0, 0);
        unsafe {
            let me = GetCurrentProcess();
            let _ = GetProcessHandleCount(me, &mut handles);
            if handles == 0 {
                handles = handle_table();
            }
            let snap = crate::core::win::Handle(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).unwrap());
            let mut t = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
            let mut more = Thread32First(snap.raw(), &mut t).is_ok();
            while more {
                threads += (t.th32OwnerProcessID == std::process::id()) as i64;
                more = Thread32Next(snap.raw(), &mut t).is_ok();
            }
            [
                handles as i64,
                threads,
                GetGuiResources(me, GR_GDIOBJECTS) as i64,
                GetGuiResources(me, GR_USEROBJECTS) as i64,
                held(),
            ]
        }
    }

    /// Repeats `f` after a warm-up and reports what grew at each round, and what the first time leaves for the next ones.
    fn measure(name: &str, warm: usize, times: usize, leaks: &mut Vec<String>, f: impl Fn()) {
        let before = held();
        f();
        let kept = held() - before;
        (1..warm).for_each(|_| f());
        let round = || {
            let (t, a) = (std::time::Instant::now(), resources());
            (0..times).for_each(|_| f());
            let ms = t.elapsed().as_millis() as usize / times;
            let d: Vec<i64> = resources().iter().zip(a).map(|(b, a)| b - a).collect();
            let each = d[4] / times as i64;
            println!(
                "{name:<22} {ms:>5} ms  handles {:+} threads {:+} gdi {:+} user {:+}  keeps {} B, then {each:+} B each time",
                d[0], d[1], d[2], d[3], kept
            );
            d
        };
        let grew = |d: &[i64]| d[..4].iter().any(|d| *d >= times as i64) || d[4] >= times as i64 * 512;
        let mut d = round();
        if grew(&d) {
            // Something that started working in the background grows once; a leak grows again.
            std::thread::sleep(std::time::Duration::from_secs(4));
            d = round();
        }
        if grew(&d) {
            leaks.push(format!("{name}: {d:?}"));
        }
    }

    fn quiet_context(name: &str) -> Arc<Ctx> {
        let ctx = Ctx::new(Paths::at(temp_dir(name)));
        crate::core::host::start();
        ctx.start_telemetry();
        std::thread::sleep(std::time::Duration::from_secs(3));
        ctx.hub.settle();
        println!("at the start: {:?}", resources());
        ctx
    }

    /// Repeating a read can't leave anything behind. Counts resources of the whole process, so it runs alone: `cargo
    /// test --lib -- --ignored --nocapture reads_do_not_leak`
    #[test]
    #[ignore = "measures the whole process; run it alone"]
    fn reads_do_not_leak_resources() {
        #[derive(serde::Deserialize)]
        struct Step {
            cmd: String,
            #[serde(default)]
            args: Value,
        }
        let steps: Vec<Step> = serde_json::from_str(include_str!("../../scripts/contract-steps.json")).unwrap();
        let ctx = quiet_context("reads");
        let (mut seen, mut leaks) = (BTreeSet::new(), vec![]);
        for s in steps.iter().filter(|s| !s.cmd.ends_with("Start") && !s.cmd.ends_with(".start")) {
            if seen.insert(&s.cmd) {
                measure(&s.cmd, 3, 10, &mut leaks, || drop(dispatch(&ctx, &s.cmd, s.args.clone())));
            }
        }
        assert!(leaks.is_empty(), "{leaks:#?}");
    }

    /// The same for what turns on and off. It opens windows and ports, so it's for Wine or a test machine.
    #[test]
    #[ignore = "measures the whole process; run it alone"]
    fn turning_on_and_off_does_not_leak_resources() {
        let ctx = quiet_context("cycles");
        let load = json!({ "cpu": true, "gpu": false, "threads": 2, "seconds": 30, "cpuLimit": 95, "gpuLimit": 88, "allowBlind": true });
        let on_off = |c: &'static str, on: Value, off: &'static str, off_args: Value| (c, on, off, off_args);
        let cycles = [
            on_off("overlay.set", json!({ "on": true }), "overlay.set", json!({ "on": false })),
            on_off("widget.enable", json!({ "on": true }), "widget.enable", json!({ "on": false })),
            on_off("remote.enable", json!({ "on": true }), "remote.enable", json!({ "on": false })),
            on_off("ai.setShare", json!({ "on": true }), "ai.setShare", json!({ "on": false })),
            on_off("ai.scanStart", Value::Null, "ai.scanStop", Value::Null),
            on_off("network.lagStart", Value::Null, "network.lagStop", Value::Null),
            on_off("network.scanStart", Value::Null, "network.scanStop", Value::Null),
            on_off("bottleneck.start", json!({ "seconds": 30 }), "bottleneck.stop", Value::Null),
            on_off("cleaner.start", Value::Null, "cleaner.stop", Value::Null),
            on_off("diskmap.start", json!({ "root": "C:\\" }), "diskmap.stop", Value::Null),
            on_off("ramtest.start", json!({ "percent": 5, "passes": 1 }), "ramtest.stop", Value::Null),
            on_off("stress.start", load, "stress.stop", Value::Null),
            on_off("bench.start", json!({ "id": "physics", "grains": 250_000 }), "bench.stop", Value::Null),
            on_off("bench.start", json!({ "id": "memory", "drive": "C:\\" }), "bench.stop", Value::Null),
            // Without an "off": the resource lets go by itself when nobody asks anymore.
            on_off("latency.status", Value::Null, "", Value::Null),
            on_off("network.ping", Value::Null, "", Value::Null),
            on_off("peripherals.mouse", Value::Null, "", Value::Null),
            on_off("activity.status", Value::Null, "", Value::Null),
        ];
        let mut leaks = vec![];
        for (on, args, off, off_args) in &cycles {
            measure(on, 2, 6, &mut leaks, || {
                let ms = std::time::Duration::from_millis;
                if let Err(e) = dispatch(&ctx, on, args.clone()) {
                    panic!("{on}: {e}");
                }
                if off.is_empty() {
                    return std::thread::sleep(ms(9000));
                }
                std::thread::sleep(ms(500));
                dispatch(&ctx, off, off_args.clone()).unwrap();
                // The work stops at a safe point, not at that same instant.
                let status = match *on {
                    "network.lagStart" => "network.lagStatus".into(),
                    "network.scanStart" => "network.scanStatus".into(),
                    "ai.scanStart" => "ai.scan".into(),
                    "ai.setShare" => "ai.share".into(),
                    _ => format!("{}.status", on.split_once('.').unwrap().0),
                };
                for _ in 0..100 {
                    std::thread::sleep(ms(100));
                    let r = dispatch(&ctx, &status, Value::Null).unwrap_or_default();
                    if !r.contains("\"running\":true") {
                        break;
                    }
                }
                std::thread::sleep(ms(300));
            });
        }
        assert!(leaks.is_empty(), "{leaks:#?}");
    }
}
