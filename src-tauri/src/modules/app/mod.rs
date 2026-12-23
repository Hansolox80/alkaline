//! Comandos do próprio aplicativo: telemetria viva, configurações, janela, elevação e histórico de alterações.

use crate::core::config::Config;
use crate::core::rollback::Entry;
use crate::core::telemetry::{Point, Snapshot};
use crate::core::win::{reveal, shell_open};
use crate::core::{autostart, dialogs, elevation, errlog, restore, ApiError, Ctx, Res};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    version: &'static str,
    elevated: bool,
    /// O app roda com a conta de outra pessoa.
    other_account: Option<elevation::Accounts>,
    data_dir: String,
    started_ms: u64,
    webview: Option<String>,
    config: Config,
    /// Alterações no Windows que ainda podem ser desfeitas.
    active_changes: usize,
    /// Registro de falhas internas, se houver alguma.
    error_log: Option<String>,
    /// Cópia de um histórico de alterações que não pôde ser lido.
    lost_history: Option<String>,
}

pub fn info(ctx: &Arc<Ctx>, _: ()) -> Res<Info> {
    Ok(Info {
        version: env!("CARGO_PKG_VERSION"),
        elevated: ctx.elevated,
        other_account: elevation::other_account(),
        data_dir: ctx.paths.root.to_string_lossy().into_owned(),
        started_ms: ctx.started_ms,
        webview: tauri::webview_version().ok(),
        config: ctx.config(),
        active_changes: ctx.rollback.active_count(),
        error_log: errlog::existing(&ctx.paths.root).map(|p| p.to_string_lossy().into_owned()),
        lost_history: ctx.rollback.lost().map(|p| p.to_string_lossy().into_owned()),
    })
}

#[derive(Deserialize)]
pub struct LiveArgs {
    /// Devolve só os pontos posteriores a este instante.
    #[serde(default)]
    since: u64,
}

#[derive(Serialize)]
pub struct Live {
    snapshot: Arc<Snapshot>,
    points: Vec<Point>,
}

pub fn live(ctx: &Arc<Ctx>, a: LiveArgs) -> Res<Live> {
    let mut points = ctx.hub.history();
    points.retain(|p| p.ts > a.since);
    Ok(Live { snapshot: ctx.hub.latest(), points })
}

/// Mescla só os campos enviados, para que duas telas não sobrescrevam uma à outra.
pub fn set_config(ctx: &Arc<Ctx>, patch: Value) -> Res<Config> {
    let mut merged = serde_json::to_value(ctx.config()).map_err(|e| ApiError::new(e.to_string()))?;
    merge(&mut merged, patch);
    let new: Config =
        serde_json::from_value(merged).map_err(|e| ApiError::invalid(format!("Configuração inválida: {e}")))?;
    let c = ctx.update_config(|c| *c = new)?;
    ctx.hub.set_interval(c.interval_ms);
    Ok(c)
}

fn merge(dst: &mut Value, src: Value) {
    match (dst, src) {
        (Value::Object(d), Value::Object(s)) => {
            for (k, v) in s {
                merge(d.entry(k).or_insert(Value::Null), v);
            }
        }
        (d, s) => *d = s,
    }
}

#[derive(Deserialize)]
pub struct TabArgs {
    tab: String,
}

pub fn elevate(ctx: &Arc<Ctx>, a: TabArgs) -> Res<()> {
    if ctx.elevated {
        return Ok(());
    }
    elevation::relaunch_as_admin(&a.tab)?;
    // A nova instância espera este processo terminar antes de assumir.
    if let Some(app) = ctx.app() {
        app.exit(0);
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct WindowArgs {
    action: String,
}

pub fn window(ctx: &Arc<Ctx>, a: WindowArgs) -> Res<bool> {
    let app = ctx.app().ok_or_else(|| ApiError::unsupported("Sem janela neste modo"))?;
    crate::app::window_action(app, ctx, &a.action)
}

pub fn lab(ctx: &Arc<Ctx>, a: crate::app::Lab) -> Res<()> {
    let app = ctx.app().ok_or_else(|| ApiError::unsupported("Sem janela neste modo"))?;
    crate::app::open_lab(app, ctx, a)
}

pub fn lab_close(ctx: &Arc<Ctx>, _: ()) -> Res<()> {
    if let Some(app) = ctx.app() {
        crate::app::close_lab(app);
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct OpenArgs {
    target: String,
}

/// Só abre endereços HTTPS e telas do próprio Windows; nunca executa caminhos vindos da interface.
pub fn open(_: &Arc<Ctx>, a: OpenArgs) -> Res<()> {
    if is_safe_target(&a.target) {
        shell_open(&a.target)
    } else {
        Err(ApiError::invalid("Este endereço não pode ser aberto pelo alkaline"))
    }
}

fn is_safe_target(t: &str) -> bool {
    const TOOLS: &[&str] = &[
        "devmgmt.msc",
        "diskmgmt.msc",
        "eventvwr.msc",
        "taskschd.msc",
        "services.msc",
        "mmsys.cpl",
        "powercfg.cpl",
        "main.cpl",
        "joy.cpl",
        "ncpa.cpl",
        "SystemPropertiesProtection.exe",
    ];
    let clean = !t.chars().any(|c| c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '|' | '^' | '`'));
    clean
        && (t.starts_with("https://")
            || t.starts_with("ms-settings:")
            || t.starts_with("steam://")
            || TOOLS.contains(&t))
}

pub fn reveal_path(_: &Arc<Ctx>, a: OpenArgs) -> Res<()> {
    reveal(std::path::Path::new(&a.target))
}

/// Pasta escolhida no seletor do Windows; `None` quando a pessoa cancela.
pub fn pick_folder(_: &Arc<Ctx>, _: ()) -> Res<Option<std::path::PathBuf>> {
    dialogs::pick(dialogs::Pick::Folder)
}

pub fn restore_points(ctx: &Arc<Ctx>, _: ()) -> Res<restore::Points> {
    restore::list(ctx)
}

pub fn autostart(_: &Arc<Ctx>, _: ()) -> Res<autostart::State> {
    Ok(autostart::state())
}

#[derive(Deserialize)]
pub struct AutostartArgs {
    mode: autostart::Mode,
}

pub fn set_autostart(ctx: &Arc<Ctx>, a: AutostartArgs) -> Res<autostart::State> {
    autostart::set(ctx, a.mode)
}

#[derive(Deserialize)]
pub struct PointArgs {
    name: String,
}

pub fn create_restore_point(ctx: &Arc<Ctx>, a: PointArgs) -> Res<restore::Point> {
    restore::create(ctx, &a.name)
}

pub fn changes(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Entry>> {
    Ok(ctx.rollback.list())
}

#[derive(Deserialize)]
pub struct RevertArgs {
    id: u64,
}

pub fn revert(ctx: &Arc<Ctx>, a: RevertArgs) -> Res<()> {
    ctx.rollback.revert(a.id)
}

#[derive(Serialize)]
pub struct Reverted {
    count: usize,
    errors: Vec<String>,
}

pub fn revert_all(ctx: &Arc<Ctx>, _: ()) -> Res<Reverted> {
    let (count, errors) = ctx.rollback.revert_all(None);
    Ok(Reverted { count, errors })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mescla_preserva_o_resto() {
        let mut a = json!({"x": 1, "o": {"a": 1, "b": 2}, "l": [1, 2]});
        merge(&mut a, json!({"o": {"b": 3}, "l": [9]}));
        assert_eq!(a, json!({"x": 1, "o": {"a": 1, "b": 3}, "l": [9]}));
    }

    #[test]
    fn abre_apenas_alvos_seguros() {
        for ok in ["https://www.nvidia.com/pt-br/drivers/", "ms-settings:display", "devmgmt.msc"] {
            assert!(is_safe_target(ok), "{ok}");
        }
        for bad in
            ["cmd.exe", "file:///C:/x", "http://x.com", r"C:\Windows\notepad.exe", "https://x\" & calc", "javascript:1"]
        {
            assert!(!is_safe_target(bad), "{bad}");
        }
    }
}
