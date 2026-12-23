//! Power (or clock) limit of the graphics card.
//!
//! The driver forgets the limit when the PC restarts. With "keep", alkaline applies it again when it opens in Full
//! Mode.

use crate::core::gpuctl::{self, GpuCtl, Preset, Unit};
use crate::core::paths::{read_json, write_json};
use crate::core::rollback::{Change, Entry};
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::msg;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

const MODULE: &str = "tuning";
const FILE: &str = "tuning.json";
/// When Windows starts, the card's driver may take a while to respond.
const SETTLE: Duration = Duration::from_secs(8);

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    /// Limits that must be back in effect after a restart, by card.
    keep: BTreeMap<String, Kept>,
}

/// The unit goes with the value: a new driver may start refusing watts, and 120 W can't turn into 120 MHz.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Kept {
    value: f64,
    unit: Unit,
}

static LOCK: Mutex<()> = Mutex::new(());

fn store(ctx: &Ctx) -> Store {
    read_json(&ctx.paths.file(FILE)).unwrap_or_default()
}

#[derive(Serialize)]
pub struct Level {
    id: Preset,
    /// Value in the card's unit. At the default, the factory value itself.
    value: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    #[serde(flatten)]
    ctl: GpuCtl,
    levels: Vec<Level>,
    /// The limit in effect was applied by this screen.
    changed: bool,
    keep: bool,
    /// Who controls the limit now, when it isn't this screen.
    held_by: Option<&'static str>,
}

fn holder(module: &str) -> Option<&'static str> {
    match module {
        "eco" => Some("eco"),
        "profiles" => Some("profiles"),
        _ => None,
    }
}

/// Newest change, still in effect, to the limit of this card.
fn latest(ctx: &Ctx, key: &str) -> Option<Entry> {
    ctx.rollback
        .list()
        .into_iter()
        .find(|e| e.is_active() && matches!(&e.change, Change::GpuLimit { gpu, .. } if gpu == key))
}

/// Queries the cards. On hybrid laptops this wakes the dedicated GPU, so it only happens with the screen open.
pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Row>> {
    let keep = store(ctx).keep;
    Ok(gpuctl::list()?
        .into_iter()
        .map(|ctl| {
            let top = latest(ctx, &ctl.key);
            let levels = ctl.limit.as_ref().map_or_else(Vec::new, |l| {
                let mut v: Vec<Level> = Preset::ALL
                    .into_iter()
                    .filter(|p| *p == Preset::Standard || p.value(l).is_some())
                    .map(|id| Level { id, value: id.value(l).unwrap_or(l.default) })
                    .collect();
                // On cards with a short range, two levels may land on the same value.
                v.dedup_by_key(|x| x.value);
                v
            });
            Row {
                levels,
                changed: top.as_ref().is_some_and(|e| e.module == MODULE),
                held_by: top.as_ref().and_then(|e| holder(&e.module)),
                keep: keep.contains_key(&ctl.key),
                ctl,
            }
        })
        .collect())
}

#[derive(Deserialize)]
pub struct SetArgs {
    gpu: String,
    /// `None` returns to the card's default.
    value: Option<f64>,
    /// Unit of the limit shown on the screen.
    unit: Unit,
    /// Apply again after the PC restarts.
    #[serde(default)]
    keep: bool,
}

pub fn set(ctx: &Arc<Ctx>, a: SetArgs) -> Res<Vec<Row>> {
    ctx.require_admin(msg::tuning_admin())?;
    let _g = LOCK.lock();
    match latest(ctx, &a.gpu).and_then(|e| holder(&e.module)) {
        Some("eco") => return Err(ApiError::invalid(msg::tuning_held_eco())),
        Some(_) => return Err(ApiError::invalid(msg::tuning_held_profile())),
        None => {}
    }
    let applied = apply(ctx, &a.gpu, a.value.map(|value| Kept { value, unit: a.unit }))?;
    let mut s = store(ctx);
    match applied.filter(|_| a.keep) {
        Some(v) => s.keep.insert(a.gpu, v),
        None => s.keep.remove(&a.gpu),
    };
    write_json(&ctx.paths.file(FILE), &s)?;
    status(ctx, ())
}

/// Changes the limit always starting from the original, so that the history has a single line per card.
fn apply(ctx: &Ctx, key: &str, want: Option<Kept>) -> Res<Option<Kept>> {
    let g = gpuctl::find(key)?;
    let l = g.limit.ok_or_else(|| ApiError::unsupported(g.note.unwrap_or_default()))?;
    if want.is_some_and(|w| w.unit != l.unit) {
        return Err(ApiError::invalid(msg::tuning_unit()));
    }
    let v = want.map(|w| l.fit(w.value)).filter(|v| (v - l.default).abs() >= l.step / 2.0);
    let ours = |e: &Entry| e.module == MODULE && matches!(&e.change, Change::GpuLimit { gpu, .. } if gpu == key);
    if let (_, Some(e)) = {
        let (n, errors) = ctx.rollback.revert_where(ours);
        (n, errors.into_iter().next())
    } {
        return Err(ApiError::new(e));
    }
    let title = match v {
        Some(v) => msg::tuning_limited(&g.name, l.unit.show(v)),
        None => msg::tuning_factory(&g.name),
    };
    ctx.rollback.apply(MODULE, &title, Change::gpu_limit(key, v)?)?;
    Ok(v.map(|value| Kept { value, unit: l.unit }))
}

/// Applies again the limits that the person asked to keep.
pub fn start(ctx: &Arc<Ctx>) {
    // From oldest to newest: the last limit applied to each card counts.
    for e in ctx.rollback.list().into_iter().rev().filter(Entry::is_active) {
        if let Change::GpuLimit { gpu, after, unit: Unit::Mhz, .. } = e.change {
            gpuctl::remember_clock(&gpu, after);
        }
    }
    let keep = store(ctx).keep;
    if !ctx.elevated || keep.is_empty() {
        return;
    }
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new().name("limite-gpu".into()).spawn(move || {
        std::thread::sleep(SETTLE);
        let _g = LOCK.lock();
        for (gpu, k) in keep {
            if latest(&ctx, &gpu).is_none() {
                if k.unit == Unit::Mhz {
                    gpuctl::remember_clock(&gpu, None);
                }
                if let Err(e) = apply(&ctx, &gpu, Some(k)) {
                    eprintln!("alkaline: the limit of {gpu} didn't come back: {e}");
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};

    #[test]
    fn without_control_there_are_no_levels_and_the_change_fails_clearly() {
        let ctx = Ctx::new(Paths::at(temp_dir("tuning")));
        assert!(status(&ctx, ())
            .unwrap()
            .iter()
            .all(|r| r.ctl.limit.is_some() || (r.levels.is_empty() && r.ctl.note.is_some())));
        let args = SetArgs { gpu: "10de:0000@9".into(), value: Some(100.0), unit: Unit::Watts, keep: true };
        let e = set(&ctx, args);
        assert!(e.is_err());
        assert!(store(&ctx).keep.is_empty(), "a failure can't stay stored for the next time it opens");
    }
}
