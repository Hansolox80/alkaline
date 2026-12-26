//! Commands of the app itself: live telemetry, settings, window, elevation and change history.

use crate::core::branding::{brand, Brand};
use crate::core::config::Config;
use crate::core::paths::Package;
use crate::core::rollback::Listed;
use crate::core::telemetry::{Point, Snapshot};
use crate::core::win::{reveal, shell_open};
use crate::core::{autostart, dialogs, elevation, errlog, restore, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use parking_lot::Mutex;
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
    package: Package,
    /// Folder of the settings and, inside it, of the histories.
    data_dir: String,
    /// In the portable copy, where what is needed to undo changes in this Windows stays. `null` = in the same folder.
    undo_dir: Option<String>,
    started_ms: u64,
    webview: Option<String>,
    config: Arc<Config>,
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
        package: Package::of_this(),
        data_dir: ctx.paths.settings.to_string_lossy().into_owned(),
        undo_dir: ctx.paths.is_portable().then(|| ctx.paths.undo.to_string_lossy().into_owned()),
        started_ms: ctx.started_ms,
        webview: tauri::webview_version().ok(),
        config: ctx.config(),
        active_changes: ctx.rollback.active_count(None),
        error_log: errlog::existing(&ctx.paths.root).map(|p| p.to_string_lossy().into_owned()),
        lost_history: ctx.rollback.lost().map(|p| p.to_string_lossy().into_owned()),
    })
}

#[derive(Deserialize)]
pub struct LiveArgs {
    /// Returns only the points after this moment.
    #[serde(default)]
    since: u64,
    /// From now on, what is new in each reading goes to the window without it asking.
    #[serde(default)]
    follow: bool,
}

#[derive(Serialize)]
pub struct Live {
    snapshot: Arc<Snapshot>,
    points: Vec<Point>,
}

/// The last reading that the window has, while it follows them, and when it was made.
static WINDOW: Mutex<Option<(u64, Value)>> = Mutex::new(None);

pub fn live(ctx: &Arc<Ctx>, a: LiveArgs) -> Res<Live> {
    let mut window = WINDOW.lock();
    let snapshot = ctx.hub.latest();
    if a.follow {
        *window = Some((snapshot.ts, value_of(&snapshot)));
    }
    Ok(Live { snapshot, points: ctx.hub.history_since(a.since) })
}

pub fn unfollow(_: &Arc<Ctx>, _: ()) -> Res<()> {
    *WINDOW.lock() = None;
    Ok(())
}

/// A place in the reading, such as "gpus.0.temp", and what is there now.
type Change = (String, Value);

/// What the window gets with each reading. `src/lib/telemetry.ts` puts it together with what it has.
#[derive(Serialize)]
struct News {
    /// The reading that the changes go over.
    base: u64,
    changes: Vec<Change>,
    points: Vec<Point>,
    /// Nobody touched the PC for a while: the charts, which cost the most to draw, can wait.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    alone: bool,
}

/// Asking every second would cost more than the readings: each question goes through two other processes and back.
pub fn start(ctx: &Arc<Ctx>) {
    let weak = Arc::downgrade(ctx);
    ctx.hub.subscribe(move |now| {
        let mut window = WINDOW.lock();
        let Some(ctx) = weak.upgrade().filter(|_| window.is_some()) else { return };
        let Some((base, changes)) = news(&mut window, now, ctx.config().interval_ms) else { return };
        let Some(app) = ctx.app() else { return };
        let alone = crate::app::look_around(app);
        let message = serde_json::to_string(&News { base, changes, points: ctx.hub.history_since(base), alone });
        if !message.is_ok_and(|m| crate::app::tell(app, m)) {
            *window = None;
        }
    });
}

fn value_of(s: &Snapshot) -> Value {
    serde_json::to_value(s).unwrap_or_default()
}

/// Names, limits and most of the sensors stay the same from one second to the next: only the rest is sent. `pace` is the
/// one that the person chose, because some tests read faster than that.
fn news(window: &mut Option<(u64, Value)>, now: &Snapshot, pace: u64) -> Option<(u64, Vec<Change>)> {
    let (ts, old) = window.as_mut()?;
    if (*ts..*ts + pace * 9 / 10).contains(&now.ts) {
        return None;
    }
    let new = value_of(now);
    let mut changes = vec![];
    changes_between(old, &new, "", &mut changes);
    *old = new;
    Some((std::mem::replace(ts, now.ts), changes))
}

fn changes_between(old: &Value, new: &Value, at: &str, out: &mut Vec<Change>) {
    let deeper = |k: &str| if at.is_empty() { k.to_string() } else { format!("{at}.{k}") };
    match (old, new) {
        _ if old == new => {}
        // A sensor changes as a whole: its state says what the value is.
        (Value::Object(a), Value::Object(b)) if !b.contains_key("state") && a.keys().eq(b.keys()) => {
            a.iter().zip(b).for_each(|((k, x), (_, y))| changes_between(x, y, &deeper(k), out));
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() && b.iter().all(Value::is_object) => {
            a.iter().zip(b).enumerate().for_each(|(i, (x, y))| changes_between(x, y, &deeper(&i.to_string()), out));
        }
        _ => out.push((at.to_string(), new.clone())),
    }
}

/// Merges only the fields that were sent, so that two screens don't overwrite each other.
pub fn set_config(ctx: &Arc<Ctx>, patch: Value) -> Res<Config> {
    // The page saves the screen where the person stopped. It may be the same one as before, with others in between.
    let screen = patch.get("lastTab").is_some();
    let (mut bad, mut words) = (None, false);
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
    if screen {
        crate::app::screen_opened();
    }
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
    elevation::relaunch_as_admin(&a.tab, a.setup.map(|step| (step, ctx.paths.settings.as_path())))?;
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
        "windowsdefender://coreisolation",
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
    ctx.rollback.revert_group(a.id)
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
    use crate::core::providers::gpu::GpuLive;
    use crate::core::telemetry::Fps;
    use crate::core::value::SensorValue;
    use serde_json::json;

    #[test]
    fn merging_keeps_the_rest() {
        let mut a = json!({"x": 1, "o": {"a": 1, "b": 2}, "l": [1, 2]});
        merge(&mut a, json!({"o": {"b": 3}, "l": [9]}));
        assert_eq!(a, json!({"x": 1, "o": {"a": 1, "b": 3}, "l": [9]}));
    }

    /// What the window does with the changes (`src/lib/patch.ts`).
    fn patched(mut v: Value, changes: &[(String, Value)]) -> Value {
        for (path, new) in changes {
            let at = path.split('.').fold(&mut v, |at, k| match k.parse::<usize>() {
                Ok(i) => &mut at[i],
                Err(_) => &mut at[k],
            });
            *at = new.clone();
        }
        v
    }

    #[test]
    fn only_what_changed_since_the_last_reading_is_sent() {
        let of = SensorValue::of;
        let gpu = |temp| GpuLive { name: "RTX 3060".into(), temp, ..GpuLive::for_test() };
        let mut a = Snapshot { ts: 1000, gpus: vec![gpu(of(50.0)), gpu(of(40.0))], ..Default::default() };
        a.cpu.cores = vec![1.0, 2.0];
        a.power.missing = vec!["CPU"];
        let mut b = a.clone();
        b.ts = 2000;
        b.cpu.load = of(12.0);
        b.cpu.cores = vec![3.0, 2.0];
        b.gpus[1].temp = SensorValue::RequiresAdmin;
        b.power.missing = vec![];
        b.fps =
            Some(Fps { process: "game.exe".into(), pid: 7, fps: 60.0, frametime_ms: 16.6, low1: None, low01: None });
        // The card that is gone takes the whole list with it.
        let mut c = b.clone();
        (c.ts, c.fps) = (3000, None);
        c.gpus.pop();

        let v = |s: &Snapshot| serde_json::to_value(s).unwrap();
        let between = |x: &Snapshot, y: &Snapshot| {
            let mut out = vec![];
            changes_between(&v(x), &v(y), "", &mut out);
            out
        };
        let first = between(&a, &b);
        assert_eq!(patched(v(&a), &first), v(&b));
        assert_eq!(patched(v(&b), &between(&b, &c)), v(&c));
        assert!(between(&c, &c).is_empty());
        let places: Vec<&str> = first.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(places, ["cpu.cores", "cpu.load", "fps", "gpus.1.temp", "power.missing", "ts"]);
    }

    #[test]
    fn a_window_that_follows_the_readings_is_told_only_what_is_new() {
        let s = |ts| Snapshot { ts, ..Default::default() };
        let mut window = None;
        assert_eq!(news(&mut window, &s(500), 1000), None, "nobody follows");
        window = Some((1000, value_of(&s(1000))));
        assert_eq!(news(&mut window, &s(1250), 1000), None, "a test reads faster than the pace of the person");
        assert_eq!(news(&mut window, &s(2010), 1000), Some((1000, vec![("ts".into(), json!(2010))])));
        // A reading a little early isn't left out, or every other one would be.
        assert_eq!(news(&mut window, &s(2990), 1000), Some((2010, vec![("ts".into(), json!(2990))])));
        assert_eq!(news(&mut window, &s(700), 1000), Some((2990, vec![("ts".into(), json!(700))])), "clock set back");
    }

    #[test]
    fn a_message_says_when_nobody_is_at_the_pc_and_nothing_otherwise() {
        let of = |alone| serde_json::to_value(News { base: 7, changes: vec![], points: vec![], alone }).unwrap();
        assert_eq!(of(true), json!({ "base": 7, "changes": [], "points": [], "alone": true }));
        assert_eq!(of(false), json!({ "base": 7, "changes": [], "points": [] }));
    }

    #[test]
    fn opens_only_safe_targets() {
        for ok in [
            "https://www.nvidia.com/pt-br/drivers/",
            "ms-settings:display",
            "devmgmt.msc",
            "windowsdefender://coreisolation",
        ] {
            assert!(is_safe_target(ok), "{ok}");
        }
        for bad in [
            "cmd.exe",
            "file:///C:/x",
            "http://x.com",
            r"C:\Windows\notepad.exe",
            "https://x\" & calc",
            "javascript:1",
            "windowsdefender://x",
        ] {
            assert!(!is_safe_target(bad), "{bad}");
        }
    }
}
