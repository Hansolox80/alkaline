//! Commands of the app itself: live telemetry, settings, window, elevation and change history.

use crate::core::branding::{brand, Brand};
use crate::core::config::Config;
use crate::core::rollback::Listed;
use crate::core::telemetry::{Point, Snapshot};
use crate::core::win::{reveal, shell_open};
use crate::core::{autostart, dialogs, elevation, errlog, restore, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    brand: &'static Brand,
    elevated: bool,
    /// This Windows account can confirm the prompt by itself. `null` = Windows didn't say.
    admin_account: Option<bool>,
    /// The app runs under someone else's account.
    other_account: Option<elevation::Accounts>,
    data_dir: String,
    started_ms: u64,
    webview: Option<String>,
    config: Config,
    /// Changes to Windows that can still be undone.
    active_changes: usize,
    /// Log of internal failures, if there was any.
    error_log: Option<String>,
    /// Copy of a change history that couldn't be read.
    lost_history: Option<String>,
}

pub fn info(ctx: &Arc<Ctx>, _: ()) -> Res<Info> {
    Ok(Info {
        brand: brand(),
        elevated: ctx.elevated,
        admin_account: elevation::admin_account(),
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
    /// Returns only the points after this moment.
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

/// Merges only the fields that were sent, so that two screens don't overwrite each other.
pub fn set_config(ctx: &Arc<Ctx>, patch: Value) -> Res<Config> {
    let mut bad = None;
    let mut words = false;
    let c = ctx.update_config(|c| match patched(c, patch) {
        Ok(new) => {
            words = (new.language, new.temperature_unit) != (c.language, c.temperature_unit);
            *c = new;
        }
        Err(e) => bad = Some(e),
    })?;
    if let Some(e) = bad {
        return Err(ApiError::invalid(msg::app_bad_config(e.to_string())));
    }
    ctx.hub.set_interval(c.interval_ms);
    if let Some(app) = ctx.app().filter(|_| words) {
        crate::app::words_changed(app, &c);
    }
    Ok(c)
}

fn patched(c: &Config, patch: Value) -> serde_json::Result<Config> {
    let mut merged = serde_json::to_value(c)?;
    merge(&mut merged, patch);
    Ok(serde_json::from_value::<Config>(merged)?.following(c))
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
pub struct ElevateArgs {
    tab: String,
    /// Step of the first setup to go on from.
    #[serde(default)]
    setup: Option<u8>,
}

pub fn elevate(ctx: &Arc<Ctx>, a: ElevateArgs) -> Res<()> {
    if ctx.elevated {
        return Ok(());
    }
    elevation::relaunch_as_admin(&a.tab, a.setup.map(|step| (step, ctx.paths.root.as_path())))?;
    // The new instance waits for this process to end before taking over.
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
    let app = ctx.app().ok_or_else(|| ApiError::unsupported(msg::app_no_window()))?;
    crate::app::window_action(app, ctx, &a.action)
}

pub fn lab(ctx: &Arc<Ctx>, a: crate::app::Lab) -> Res<()> {
    let app = ctx.app().ok_or_else(|| ApiError::unsupported(msg::app_no_window()))?;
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

/// Only opens HTTPS addresses and Windows' own screens; never runs paths that come from the interface.
pub fn open(_: &Arc<Ctx>, a: OpenArgs) -> Res<()> {
    if is_safe_target(&a.target) {
        shell_open(&a.target)
    } else {
        Err(ApiError::invalid(msg::app_bad_target()))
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
        "shell:RecycleBinFolder",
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

/// Folder chosen in the Windows picker; `None` when the person cancels.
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

pub fn changes(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Listed>> {
    Ok(ctx.rollback.compared())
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
    errors: Vec<Text>,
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
    fn merging_keeps_the_rest() {
        let mut a = json!({"x": 1, "o": {"a": 1, "b": 2}, "l": [1, 2]});
        merge(&mut a, json!({"o": {"b": 3}, "l": [9]}));
        assert_eq!(a, json!({"x": 1, "o": {"a": 1, "b": 3}, "l": [9]}));
    }

    #[test]
    fn opens_only_safe_targets() {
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
