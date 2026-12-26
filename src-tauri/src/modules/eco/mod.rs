//! Eco Mode: limits the CPU clock through the power plan and the GPU's power draw through the driver. Turning it off
//! gives everything back.

use crate::core::gpuctl;
use crate::core::paths::{read_json, write_json};
use crate::core::rollback::Change;
use crate::core::sys::power::{self, PROC_MAX_STATES, SUB_PROCESSOR};
use crate::core::win::{boot_id, boot_time_ms, now_ms};
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const MODULE: &str = "eco";
const FILE: &str = "eco.json";
const SETTLE: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Light,
    #[default]
    Quiet,
    Minimum,
}

impl Level {
    /// Maximum processor state, in %. Below 100 the turbo is no longer used.
    fn cpu(self) -> u32 {
        match self {
            Self::Light => 99,
            Self::Quiet => 80,
            Self::Minimum => 50,
        }
    }
    /// Fraction of the graphics card's factory power limit.
    fn gpu(self) -> f64 {
        match self {
            Self::Light => 0.85,
            Self::Quiet => 0.7,
            Self::Minimum => 0.5,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    on: bool,
    level: Level,
    since: u64,
    /// Changes recorded in the history. Empty = the PC was already within the limits of the level.
    entries: Vec<u64>,
    /// Power plan in which the limit was applied.
    plan: String,
    /// Why a card was left out. The CPU limit still applies.
    gpu_error: Option<Text>,
}

static LOCK: Mutex<()> = Mutex::new(());
/// The tray menu asks for the state every second; the disk is only read the first time.
static CACHE: Mutex<Option<(PathBuf, Store)>> = Mutex::new(None);

fn read(ctx: &Ctx) -> Store {
    let path = ctx.paths.undo.join(FILE);
    let mut c = CACHE.lock();
    match c.as_ref() {
        Some((p, s)) if *p == path => s.clone(),
        _ => {
            let s: Store = read_json(&path).unwrap_or_default();
            *c = Some((path, s.clone()));
            s
        }
    }
}

fn write(ctx: &Ctx, s: &Store) -> Res<()> {
    let path = ctx.paths.undo.join(FILE);
    write_json(&path, s).map_err(|e| ApiError::from(e).context(msg::eco_not_saved()))?;
    *CACHE.lock() = Some((path, s.clone()));
    Ok(())
}

/// Undoing through the history also counts: without active changes, the mode is off.
fn is_active(ctx: &Ctx, s: &Store) -> bool {
    s.on && (s.entries.is_empty() || !ctx.rollback.active_of(MODULE).is_empty())
}

pub fn is_on(ctx: &Ctx) -> bool {
    is_active(ctx, &read(ctx))
}

/// Level in effect. `None` = off.
pub fn level(ctx: &Ctx) -> Option<Level> {
    let s = read(ctx);
    is_active(ctx, &s).then_some(s.level)
}

pub fn turn(ctx: &Arc<Ctx>, level: Option<Level>) -> Res<()> {
    if level.is_none() && !is_on(ctx) {
        return Ok(());
    }
    set(ctx, SetArgs { on: level.is_some(), level }).map(|_| ())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cut {
    level: Level,
    cpu_percent: u32,
    gpu_percent: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limited {
    name: String,
    /// Limit requested by Eco Mode, already with the unit.
    value: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    on: bool,
    level: Level,
    since: Option<u64>,
    levels: Vec<Cut>,
    /// Maximum processor state in effect now: (plugged in, on battery), in %.
    cpu: Option<(u32, u32)>,
    /// The power plan changed after the mode was turned on; the CPU limit stayed in the previous plan.
    other_plan: bool,
    /// Cards limited by the mode.
    gpus: Vec<Limited>,
    /// The GPU limit needs alkaline's Full Mode.
    gpu_needs_admin: bool,
    gpu_error: Option<Text>,
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let s = read(ctx);
    let on = is_active(ctx, &s);
    let plan = power::active().unwrap_or_default();
    let cpu = power::cpu_cap(&plan);
    let gpus = ctx.rollback.active_of(MODULE).into_iter().filter_map(|e| match e.change {
        Change::GpuLimit { name, after: Some(v), unit, .. } => Some(Limited { name, value: unit.show(v) }),
        _ => None,
    });
    Ok(Status {
        level: s.level,
        since: on.then_some(s.since),
        levels: [Level::Light, Level::Quiet, Level::Minimum]
            .map(|level| Cut { level, cpu_percent: level.cpu(), gpu_percent: (level.gpu() * 100.0).round() as u32 })
            .into(),
        cpu,
        other_plan: on && !s.plan.is_empty() && s.plan != plan,
        gpus: gpus.collect(),
        gpu_needs_admin: !ctx.elevated,
        gpu_error: s.gpu_error.filter(|_| on),
        on,
    })
}

#[derive(Deserialize)]
pub struct SetArgs {
    on: bool,
    /// Missing = the last level used.
    #[serde(default)]
    level: Option<Level>,
}

pub fn set(ctx: &Arc<Ctx>, a: SetArgs) -> Res<Status> {
    let _g = LOCK.lock();
    let mut s = read(ctx);
    let level = a.level.unwrap_or(s.level);
    // Changing the level always starts from the original values.
    let was_on = is_active(ctx, &s);
    undo(ctx)?;
    let since = if was_on { s.since } else { now_ms() };
    s = Store { level, ..Default::default() };
    if a.on {
        match apply(ctx, level) {
            Ok(done) => s = Store { on: true, level, since, ..done },
            Err(e) => {
                let _ = undo(ctx);
                write(ctx, &s)?;
                return Err(e);
            }
        }
    }
    write(ctx, &s)?;
    status(ctx, ())
}

/// Toggles with the last level used. It's what the tray menu calls.
pub fn toggle(ctx: &Arc<Ctx>) -> Res<Status> {
    set(ctx, SetArgs { on: !is_on(ctx), level: None })
}

fn undo(ctx: &Ctx) -> Res<()> {
    match ctx.rollback.revert_all(Some(MODULE)).1.into_iter().next() {
        Some(e) => Err(ApiError::new(e)),
        None => Ok(()),
    }
}

/// Returns the plan used and the changes made. Never raises a limit that is already lower.
fn apply(ctx: &Ctx, level: Level) -> Res<Store> {
    let plan = power::active()?;
    let max = level.cpu();
    let limits = PROC_MAX_STATES.into_iter().filter_map(|setting| {
        let (ac, dc) = power::read_setting(&plan, SUB_PROCESSOR, setting).ok()?;
        Some(Change::power_setting(&plan, SUB_PROCESSOR, setting, (ac.min(max), dc.min(max))))
    });
    let limits = limits.collect::<Res<_>>()?;
    let entries = ctx.rollback.apply_many(MODULE, msg::eco_cpu(max), limits, false)?;
    let mut s = Store { entries, ..Default::default() };
    s.plan = plan;
    if ctx.elevated {
        limit_gpus(ctx, level, &mut s);
    }
    Ok(s)
}

/// A card that refuses the limit doesn't stop the mode: the CPU and the other cards stay limited, and the screen says
/// so.
fn limit_gpus(ctx: &Ctx, level: Level, s: &mut Store) {
    s.gpu_error = None;
    for g in gpuctl::list().unwrap_or_default().into_iter().filter(|g| g.limit.is_some()) {
        let limited = gpuctl::or_by_clock(|| {
            let g = gpuctl::find(&g.key)?;
            let l = g.limit.ok_or_else(|| ApiError::unsupported(g.note.unwrap_or_default()))?;
            let v = l.at(level.gpu()).min(l.current);
            let title = msg::eco_gpu(g.name, l.unit.show(v));
            ctx.rollback.apply(MODULE, &title, Change::gpu_limit(&g.key, Some(v))?)
        });
        match limited {
            Ok(id) => s.entries.extend(id),
            Err(e) => s.gpu_error = Some(msg::eco_gpu_refused(g.name, e.message)),
        }
    }
}

/// The CPU limit survives a restart of the PC; the GPU's doesn't. With the mode on, it comes back here.
pub fn start(ctx: &Arc<Ctx>) {
    if !ctx.elevated || !needs_gpu(ctx, &read(ctx)) {
        return;
    }
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new().name("eco-mode".into()).spawn(move || {
        std::thread::sleep(SETTLE);
        let _g = LOCK.lock();
        let mut s = read(&ctx);
        if !needs_gpu(&ctx, &s) {
            return;
        }
        let level = s.level;
        limit_gpus(&ctx, level, &mut s);
        let _ = write(&ctx, &s);
    });
}

/// The mode is on and the graphics card has no limit, because the PC restarted or because Full Mode was missing.
fn needs_gpu(ctx: &Ctx, s: &Store) -> bool {
    let gpu: Vec<_> = ctx
        .rollback
        .list()
        .into_iter()
        .filter(|e| s.entries.contains(&e.id) && matches!(e.change, Change::GpuLimit { .. }))
        .collect();
    // Undone before the last boot = undone by the person. That is respected.
    let boot = boot_time_ms().saturating_sub(60_000);
    let expired =
        !gpu.is_empty() && gpu.iter().all(|e| e.reverted_ts.is_some_and(|t| t >= boot && e.boot != Some(boot_id())));
    s.on && (expired || (gpu.is_empty() && is_active(ctx, s)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::pretend;
    use crate::core::sys::power::BALANCED;
    use crate::core::sys::tweaks::factory_windows;

    #[test]
    fn the_limit_of_every_kind_of_core_is_one_line_in_the_history() {
        let _windows = factory_windows();
        // On battery this plan is already below the limit, and it stays there.
        for s in PROC_MAX_STATES {
            pretend::put(&format!("power:{BALANCED}:{s}"), &(100u32, 60u32));
        }
        let ctx = Ctx::with_rights(Paths::at(temp_dir("eco-lines")), false);
        turn(&ctx, Some(Level::Quiet)).unwrap();
        assert_eq!(power::cpu_cap(BALANCED), Some((80, 60)));
        assert!(is_on(&ctx) && ctx.rollback.active_count(Some(MODULE)) == 1);
        turn(&ctx, Some(Level::Minimum)).unwrap();
        assert_eq!((power::cpu_cap(BALANCED), ctx.rollback.active_count(Some(MODULE))), (Some((50, 50)), 1));
        turn(&ctx, None).unwrap();
        assert_eq!((power::cpu_cap(BALANCED), is_on(&ctx)), (Some((100, 60)), false));
    }

    #[test]
    fn levels_get_stronger_in_order() {
        let l = [Level::Light, Level::Quiet, Level::Minimum];
        assert!(l.windows(2).all(|w| w[0].cpu() > w[1].cpu() && w[0].gpu() > w[1].gpu()));
        // Any level turns the turbo off.
        assert!(l.iter().all(|l| l.cpu() < 100));
    }

    #[test]
    fn undoing_through_the_history_turns_the_mode_off() {
        let ctx = Ctx::new(Paths::at(temp_dir("eco")));
        assert!(!is_on(&ctx));
        // The PC was already within the limit: nothing to undo, but the mode is on.
        write(&ctx, &Store { on: true, ..Default::default() }).unwrap();
        assert!(is_on(&ctx));
        // The recorded changes no longer hold.
        write(&ctx, &Store { on: true, entries: vec![7], ..Default::default() }).unwrap();
        assert!(!is_on(&ctx));
        let s = status(&ctx, ()).unwrap();
        assert!(!s.on && s.since.is_none() && s.levels.len() == 3);
    }
}
