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
}
