//! Tabela única de comandos. A interface, a linha de comando e a ponte de desenvolvimento passam por aqui.

use crate::core::{ApiError, Ctx, Res};
use crate::modules::*;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{Map, Value};
use std::sync::Arc;

macro_rules! routes {
    ($($name:literal => $handler:path),* $(,)?) => {
        pub const COMMANDS: &[&str] = &[$($name),*];

        /// Executa um comando e devolve o resultado já em JSON.
        pub fn dispatch(ctx: &Arc<Ctx>, cmd: &str, args: Value) -> Res<String> {
            match cmd {
                $($name => call(ctx, args, $handler),)*
                _ => Err(ApiError::invalid(format!("Comando desconhecido: {cmd}"))),
            }
        }
    };
}

routes! {
    "app.info" => app::info,
    "app.live" => app::live,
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
    "disks.list" => disks::list,
    "energy.status" => energy::status,
    "crashes.list" => crashes::list,
    "latency.status" => latency::status,
    "latency.reset" => latency::reset,
    "throttling.status" => throttling::status,
    "activity.status" => activity::status,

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
    "optimizer.set" => optimizer::set,
    "optimizer.undo" => optimizer::undo,
    "optimizer.apps" => optimizer::list,
    "optimizer.close" => optimizer::close,
    "optimizer.reopen" => optimizer::reopen,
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

    "export.report" => export::report,
    "export.save" => export::save,
}

/// Imagens geradas pelo backend, em bytes puros. Vazio quando não há nada para mostrar.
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
    serde_json::to_string(&r).map_err(|e| ApiError::new(format!("Falha ao montar a resposta: {e}")))
}

/// Aceita `null`, `{}` ou ausência de argumentos tanto para `()` quanto para structs com campos opcionais.
fn parse_args<A: DeserializeOwned>(args: Value) -> Res<A> {
    let empty = args.is_null() || args.as_object().is_some_and(Map::is_empty);
    let r = if empty {
        serde_json::from_value(Value::Null).or_else(|_| serde_json::from_value(Value::Object(Map::new())))
    } else {
        serde_json::from_value(args)
    };
    r.map_err(|e| ApiError::invalid(format!("Argumentos inválidos: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};
    use serde_json::json;
    use std::collections::BTreeSet;

    #[test]
    fn argumentos_vazios() {
        assert!(parse_args::<()>(Value::Null).is_ok());
        assert!(parse_args::<()>(json!({})).is_ok());
        assert!(parse_args::<disks::Args>(Value::Null).is_ok());
        assert!(parse_args::<app::RevertArgs>(Value::Null).is_err());
    }

    /// O contrato em TypeScript precisa declarar exatamente os comandos registrados aqui.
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
        assert_eq!(real.len(), COMMANDS.len(), "comando duplicado");
        assert_eq!(declared.difference(&real).collect::<Vec<_>>(), Vec::<&&str>::new(), "só no TypeScript");
        assert_eq!(real.difference(&declared).collect::<Vec<_>>(), Vec::<&&str>::new(), "só no Rust");
    }

    /// Todo comando de leitura precisa responder sem pânico em um PC sem nenhum sensor (Wine).
    #[test]
    fn leituras_respondem_sem_hardware() {
        let ctx = Ctx::new(Paths::at(temp_dir("rotas")));
        for cmd in COMMANDS.iter().filter(|c| {
            [".info", ".list", ".status", ".audit", ".buses", ".providers", ".changes"].iter().any(|s| c.ends_with(s))
        }) {
            let r = dispatch(&ctx, cmd, Value::Null);
            if let Err(e) = r {
                assert_ne!(e.code, "invalid", "{cmd}: {e}");
            }
        }
    }

    /// O Wine responde zero em `GetProcessHandleCount`; a tabela do sistema funciona nos dois.
    unsafe fn handle_table() -> u32 {
        use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};
        const EXTENDED_HANDLES: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(64);
        let mut buf = vec![0u64; 1 << 20];
        let mut len = 0;
        let size = (buf.len() * 8) as u32;
        let r = unsafe { NtQuerySystemInformation(EXTENDED_HANDLES, buf.as_mut_ptr().cast(), size, &mut len) };
        assert!(r.is_ok(), "tabela de handles: {r:?}");
        // Cabeçalho de 2 palavras e entradas de 5: endereço, processo, handle, acesso e atributos.
        buf[2..].chunks_exact(5).take(buf[0] as usize).filter(|e| e[1] == std::process::id() as u64).count() as u32
    }

    /// Handles, threads e objetos gráficos deste processo.
    fn resources() -> [i64; 4] {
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
            ]
        }
    }

    /// Repete `f` depois de um aquecimento e acusa o que cresceu a cada volta.
    fn measure(name: &str, warm: usize, times: usize, leaks: &mut Vec<String>, f: impl Fn()) {
        (0..warm).for_each(|_| f());
        let round = || {
            let (t, a) = (std::time::Instant::now(), resources());
            (0..times).for_each(|_| f());
            let ms = t.elapsed().as_millis() as usize / times;
            let d: Vec<i64> = resources().iter().zip(a).map(|(b, a)| b - a).collect();
            println!("{name:<22} {ms:>5} ms  handles {:+} threads {:+} gdi {:+} user {:+}", d[0], d[1], d[2], d[3]);
            d
        };
        let grew = |d: &[i64]| d.iter().any(|d| *d >= times as i64);
        let mut d = round();
        if grew(&d) {
            // Algo que começou a trabalhar em segundo plano cresce uma vez; um vazamento cresce de novo.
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
        println!("no início: {:?}", resources());
        ctx
    }

    /// Repetir uma leitura não pode deixar nada para trás. Conta recursos do processo inteiro, por isso roda sozinho:
    /// `cargo test --lib -- --ignored --nocapture leituras_nao_vazam`
    #[test]
    #[ignore = "mede o processo inteiro; rode sozinho"]
    fn leituras_nao_vazam_recursos() {
        #[derive(serde::Deserialize)]
        struct Step {
            cmd: String,
            #[serde(default)]
            args: Value,
        }
        let steps: Vec<Step> = serde_json::from_str(include_str!("../../scripts/contract-steps.json")).unwrap();
        let ctx = quiet_context("leituras");
        let (mut seen, mut leaks) = (BTreeSet::new(), vec![]);
        for s in steps.iter().filter(|s| !s.cmd.ends_with("Start") && !s.cmd.ends_with(".start")) {
            if seen.insert(&s.cmd) {
                measure(&s.cmd, 3, 10, &mut leaks, || drop(dispatch(&ctx, &s.cmd, s.args.clone())));
            }
        }
        assert!(leaks.is_empty(), "{leaks:#?}");
    }

    /// O mesmo para o que liga e desliga. Abre janelas e portas, então é para o Wine ou uma máquina de testes.
    #[test]
    #[ignore = "mede o processo inteiro; rode sozinho"]
    fn ligar_e_desligar_nao_vaza_recursos() {
        let ctx = quiet_context("ciclos");
        let load = json!({ "cpu": true, "gpu": false, "threads": 2, "seconds": 30, "cpuLimit": 95, "gpuLimit": 88, "allowBlind": true });
        let on_off = |c: &'static str, on: Value, off: &'static str, off_args: Value| (c, on, off, off_args);
        let cycles = [
            on_off("overlay.set", json!({ "on": true }), "overlay.set", json!({ "on": false })),
            on_off("widget.enable", json!({ "on": true }), "widget.enable", json!({ "on": false })),
            on_off("remote.enable", json!({ "on": true }), "remote.enable", json!({ "on": false })),
            on_off("network.lagStart", Value::Null, "network.lagStop", Value::Null),
            on_off("network.scanStart", Value::Null, "network.scanStop", Value::Null),
            on_off("bottleneck.start", json!({ "seconds": 30 }), "bottleneck.stop", Value::Null),
            on_off("cleaner.start", Value::Null, "cleaner.stop", Value::Null),
            on_off("diskmap.start", json!({ "root": "C:\\" }), "diskmap.stop", Value::Null),
            on_off("ramtest.start", json!({ "percent": 5, "passes": 1 }), "ramtest.stop", Value::Null),
            on_off("stress.start", load, "stress.stop", Value::Null),
            on_off("bench.start", json!({ "id": "physics", "grains": 250_000 }), "bench.stop", Value::Null),
            on_off("bench.start", json!({ "id": "memory", "drive": "C:\\" }), "bench.stop", Value::Null),
            // Sem um "desligar": o recurso se solta sozinho quando ninguém mais consulta.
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
                // O trabalho para em um ponto seguro, não no mesmo instante.
                let (module, action) = on.split_once('.').unwrap();
                let status = match action {
                    "lagStart" => "network.lagStatus".into(),
                    "scanStart" => "network.scanStatus".into(),
                    _ => format!("{module}.status"),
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
