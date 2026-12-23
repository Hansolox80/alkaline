//! Programs that start with Windows. Turning one off uses the same mechanism as Task Manager: nothing is deleted.

mod impact;
mod sources;

use crate::core::rollback::Change;
use crate::core::sys::tasks;
use crate::core::win::boot_time_ms;
use crate::core::{eventlog, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use impact::Impact;
use serde::{Deserialize, Serialize};
use sources::Place;
use std::sync::Arc;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    id: String,
    name: String,
    /// Maker stored in the file or author of the task.
    publisher: Option<String>,
    command: Text,
    /// Program that opens, when it can be identified.
    path: Option<String>,
    /// The program no longer exists: the entry is left over from an uninstall.
    missing: bool,
    /// `run`, `folder`, `task` or `app`
    source: &'static str,
    /// Applies to every user of the PC.
    machine: bool,
    enabled: bool,
    needs_admin: bool,
    /// Changed by alkaline and not undone yet.
    changed: bool,
    impact: Option<Impact>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct List {
    items: Vec<Item>,
    boot: Option<Boot>,
    /// The impact measurement is in a folder that only the Administrator can read.
    impact_needs_admin: bool,
}

/// Last startup measured by Windows itself.
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Boot {
    ts: u64,
    total_ms: u64,
    /// After the desktop appears, until the PC goes idle.
    after_desktop_ms: u64,
    /// It's from the last time the PC was turned on. Windows doesn't measure them all and can go months without
    /// measuring.
    current: bool,
}

pub fn list(ctx: &Arc<Ctx>, _: ()) -> Res<List> {
    let measured = impact::read();
    let active: Vec<Text> = ctx.rollback.active_of("startup").into_iter().map(|e| e.target).collect();
    let mut items: Vec<Item> = sources::all()
        .into_iter()
        .map(|s| Item {
            changed: s.place.target().is_some_and(|t| active.contains(&t)),
            impact: s.path.as_ref().and_then(|p| impact::of(&measured, p)),
            enabled: s.enabled,
            needs_admin: s.place.needs_admin() && !ctx.elevated,
            id: s.place.id(),
            source: s.place.kind(),
            machine: s.place.machine(),
            name: s.name,
            publisher: s.publisher,
            command: s.command,
            path: s.path,
            missing: s.missing,
        })
        .collect();
    items.sort_by_key(|i| i.name.to_lowercase());
    Ok(List { items, boot: boot(), impact_needs_admin: !ctx.elevated })
}

fn boot() -> Option<Boot> {
    let l = eventlog::query("Microsoft-Windows-Diagnostics-Performance/Operational", "*[System[EventID=100]]", 1);
    let e = l.ok()?.into_iter().next()?;
    let n = |k: &str| e.data.get(k)?.parse::<u64>().ok();
    // The measurement is written a few minutes after turning on. The margin covers clock adjustments.
    let current = e.ts + 60_000 >= boot_time_ms();
    Some(Boot { ts: e.ts, total_ms: n("BootTime")?, after_desktop_ms: n("BootPostBootTime")?, current })
}

#[derive(Deserialize)]
pub struct SetArgs {
    id: String,
    on: bool,
}

/// Turns an entry on or off, with a record to undo it.
pub fn set(ctx: &Arc<Ctx>, a: SetArgs) -> Res<List> {
    let s = sources::all()
        .into_iter()
        .find(|s| s.place.id() == a.id)
        .ok_or_else(|| ApiError::invalid(msg::startup_gone()))?;
    if s.place.needs_admin() {
        ctx.require_admin(msg::startup_admin())?;
    }
    if s.enabled != a.on {
        let title = if a.on { msg::startup_on(&s.name) } else { msg::startup_off(&s.name) };
        put(ctx, &s.place, title, a.on)?;
    }
    list(ctx, ())
}

fn put(ctx: &Ctx, place: &Place, title: Text, on: bool) -> Res<()> {
    let change = match place {
        Place::Task(path) => Change::task(path, on)?,
        _ => {
            let (hive, path, name) = place.switch().ok_or_else(|| ApiError::unsupported(msg::startup_no_switch()))?;
            let now = crate::core::reg::read(hive, &path, &name)?;
            Change::registry(hive, &path, &name, Some(place.value(on, now.as_ref())))?
        }
    };
    // If it was like this before alkaline, undoing returns the exact original value.
    if let Some(old) = ctx.rollback.find_active(&change.target()) {
        if place.was_on(&old.change) == Some(on) {
            return ctx.rollback.revert(old.id);
        }
    }
    ctx.rollback.apply("startup", title, change)?;
    // The task may refuse silently when it belongs to another user.
    if let Place::Task(path) = place {
        if tasks::is_enabled(path)? != on {
            return Err(ApiError::new(msg::startup_refused()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::reg::{self, Hive, RegValue};

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    #[test]
    fn turns_off_and_on_without_deleting() {
        let ctx = Ctx::new(Paths::at(temp_dir("startup")));
        let name = "alkaline-test";
        reg::write(Hive::Hkcu, RUN, name, &RegValue::Sz(r#""C:\windows\notepad.exe" /background"#.into())).unwrap();
        let find = |l: List| l.items.into_iter().find(|i| i.command.contains("/background")).unwrap();
        let i = find(list(&ctx, ()).unwrap());
        assert!(i.enabled && !i.changed && !i.missing && i.source == "run", "{i:?}");
        let i = find(set(&ctx, SetArgs { id: i.id, on: false }).unwrap());
        assert!(!i.enabled && i.changed);
        // The entry stays in place, only marked as turned off.
        assert!(reg::read_str(Hive::Hkcu, RUN, name).is_some());
        let i = find(set(&ctx, SetArgs { id: i.id, on: true }).unwrap());
        assert!(i.enabled && !i.changed);
        assert_eq!(ctx.rollback.active_count(), 0);
        reg::delete_value(Hive::Hkcu, RUN, name).unwrap();
        assert_eq!(set(&ctx, SetArgs { id: "run|x".into(), on: true }).unwrap_err().code, "invalid");
    }
}
