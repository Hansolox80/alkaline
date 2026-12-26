//! Automatic health audit. An aggregator module: it queries the others and points to the fixes.

mod checks;

use crate::core::sys::display;
use crate::core::sys::power::{self, PROC_MAX_STATES, SUB_PROCESSOR};
use crate::core::sys::tweaks::{records_background, Tweak};
use crate::core::{rollback::Change, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use crate::modules::{disks, drivers, eco, gpu, system};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Critical,
    Warn,
    Info,
    /// Not enough data to judge. It doesn't change the score.
    Unknown,
    Ok,
}

impl Severity {
    fn weight(self) -> i32 {
        match self {
            Self::Critical => 20,
            Self::Warn => 8,
            Self::Info => 2,
            Self::Unknown | Self::Ok => 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    pub label: Text,
    /// `fix` (applies with rollback), `tab` (opens a tab of the app) or `uri` (opens in Windows).
    pub kind: &'static str,
    pub target: String,
    pub needs_admin: bool,
    pub needs_reboot: bool,
}

impl Action {
    pub fn tab(label: impl Into<Text>, tab: &str) -> Option<Self> {
        Some(Self { label: label.into(), kind: "tab", target: tab.into(), needs_admin: false, needs_reboot: false })
    }
    pub fn fix(label: impl Into<Text>, target: String) -> Option<Self> {
        Some(Self { label: label.into(), kind: "fix", target, needs_admin: false, needs_reboot: false })
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Finding {
    pub id: String,
    pub severity: Severity,
    pub title: Text,
    pub summary: Text,
    /// Why this matters for performance, stability or lifespan.
    pub impact: Text,
    pub action: Option<Action>,
}

impl Finding {
    fn new(id: impl Into<String>, severity: Severity, title: impl Into<Text>, summary: impl Into<Text>) -> Self {
        Self {
            id: id.into(),
            severity,
            title: title.into(),
            summary: summary.into(),
            impact: Text::EMPTY,
            action: None,
        }
    }
    fn why(mut self, s: impl Into<Text>) -> Self {
        self.impact = s.into();
        self
    }
    fn act(mut self, a: Option<Action>) -> Self {
        self.action = a;
        self
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Audit {
    pub ts: u64,
    pub score: i32,
    /// Most of the items couldn't be checked, so the score says little and isn't shown.
    pub partial: bool,
    pub findings: Vec<Finding>,
}

fn score(f: &[Finding]) -> i32 {
    (100 - f.iter().map(|x| x.severity.weight()).sum::<i32>()).max(0)
}

fn partial(f: &[Finding]) -> bool {
    f.iter().filter(|x| x.severity == Severity::Unknown).count() * 2 > f.len()
}

static LAST: Mutex<Option<Audit>> = Mutex::new(None);

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Args {
    force: bool,
}

pub fn audit(ctx: &Arc<Ctx>, a: Args) -> Res<Audit> {
    run_audit(ctx, a.force)
}

pub fn run_audit(ctx: &Arc<Ctx>, force: bool) -> Res<Audit> {
    let mut last = LAST.lock();
    if let Some(x) = last.as_ref() {
        // Reopening the screen doesn't need to repeat queries from a few seconds ago.
        if !force && crate::core::win::now_ms().saturating_sub(x.ts) < 60_000 {
            return Ok(x.clone());
        }
    }
    let r = run(ctx);
    *last = Some(r.clone());
    Ok(r)
}

fn run(ctx: &Arc<Ctx>) -> Audit {
    let (sm, _) = system::static_info();
    let snap = ctx.hub.latest();
    let ps = power::status();
    let notebook = sm.is_portable || ps.has_battery;
    let mut f = vec![];
    f.extend(checks::events(&checks::recent_events()));
    f.extend(checks::ram(sm, notebook));
    f.extend(checks::monitors(&display::monitors(), notebook && ps.on_ac == Some(false)));
    f.extend(checks::pcie(&gpu::sheets(ctx, false), notebook));
    if let Ok(d) = disks::list(ctx, Default::default()) {
        f.extend(checks::volumes(&d.volumes));
        f.extend(checks::disks(&d.disks));
    }
    for t in [Tweak::GameMode, Tweak::Hags, Tweak::DisableGameDvr] {
        // Recording only costs performance when continuous capture is on, not for being available.
        let on = if t == Tweak::DisableGameDvr { Ok(!records_background()) } else { t.is_on() };
        f.extend(checks::tweak(t, on));
    }
    f.extend(checks::power_plan(&checks::PlanState::read(eco::is_on(ctx)), notebook));
    f.extend(checks::temperatures(&ctx.hub.history(), notebook));
    f.extend(checks::batteries(&ctx.hub.batteries()));
    f.extend(checks::drivers(drivers::failing().as_deref(), &drivers::outdated(ctx)));
    f.extend(checks::ram_pressure(snap.ram.load, snap.ram.total));
    // Most serious first; the internal order of each level is kept.
    f.sort_by_key(|x| x.severity);
    Audit { ts: crate::core::win::now_ms(), score: score(&f), partial: partial(&f), findings: f }
}

#[derive(Deserialize)]
pub struct FixArgs {
    target: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fixed {
    pub changed: usize,
    pub needs_reboot: bool,
}

/// Applies a 1-click fix. All of them go through the rollback.
pub fn fix(ctx: &Arc<Ctx>, a: FixArgs) -> Res<Fixed> {
    apply_fix(ctx, "overview", &a.target)
}

/// `module` is who appears in the history as the author of the change.
pub fn apply_fix(ctx: &Arc<Ctx>, module: &str, target: &str) -> Res<Fixed> {
    let bad = || ApiError::invalid(msg::newpc_bad_fix());
    let (kind, arg) = target.split_once(':').ok_or_else(bad)?;
    let r = match kind {
        "display" => {
            let m = display::monitors().into_iter().find(|m| m.device == arg).ok_or_else(bad)?;
            let mode = display::Mode { hz: m.max_hz, ..m.current };
            let title = msg::display_rate(&m.name, m.max_hz);
            let id = ctx.rollback.apply(module, &title, Change::display(arg, mode)?)?;
            Fixed { changed: id.is_some() as usize, needs_reboot: false }
        }
        "power" if arg == "cpu_max" => {
            let plan = power::active()?;
            let set = |(setting, values)| Change::power_setting(&plan, SUB_PROCESSOR, setting, values);
            let full = at_full(|s| power::read_setting(&plan, SUB_PROCESSOR, s).ok());
            let changes = full.into_iter().map(set).collect::<Res<_>>()?;
            let ids = ctx.rollback.apply_many(module, msg::audit_cpu_full(), changes, false)?;
            Fixed { changed: !ids.is_empty() as usize, needs_reboot: false }
        }
        "tweak" => {
            let t: Tweak = serde_json::from_value(arg.into()).map_err(|_| bad())?;
            if t.needs_admin() {
                ctx.require_admin(msg::audit_this_tweak())?;
            }
            let changed = t.set(&ctx.rollback, module, true)? > 0;
            Fixed { changed: changed as usize, needs_reboot: t.needs_reboot() }
        }
        _ => return Err(bad()),
    };
    *LAST.lock() = None;
    Ok(r)
}

/// What to write so that nothing in the plan holds the CPU back when plugged in: (setting, (plugged in, battery)). The
/// value on battery stays as it is.
fn at_full(read: impl Fn(&str) -> Option<(u32, u32)>) -> Vec<(&'static str, (u32, u32))> {
    PROC_MAX_STATES.into_iter().filter_map(|s| read(s).filter(|v| v.0 < 100).map(|v| (s, (100, v.1)))).collect()
}

/// The next audit reads everything again.
pub fn forget() {
    *LAST.lock() = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::pretend;
    use crate::core::sys::power::BALANCED;
    use crate::core::sys::tweaks::factory_windows;

    #[test]
    fn a_fix_counts_once_even_when_it_writes_several_values() {
        let _windows = factory_windows();
        for s in PROC_MAX_STATES {
            pretend::put(&format!("power:{BALANCED}:{s}"), &(99u32, 100u32));
        }
        let ctx = Ctx::with_rights(Paths::at(temp_dir("audit-fix")), true);
        let mut lines = 0;
        for target in ["power:cpu_max", "tweak:disable_game_dvr"] {
            lines += 1;
            assert_eq!(apply_fix(&ctx, "audit", target).unwrap().changed, 1, "{target}");
            assert_eq!(ctx.rollback.active_count(None), lines, "{target}");
            assert_eq!(apply_fix(&ctx, "audit", target).unwrap().changed, 0, "{target}: nothing left to fix");
        }
        assert_eq!(power::cpu_cap(BALANCED), Some((100, 100)));
        assert_eq!(ctx.rollback.revert_all(Some("audit")), (2, vec![]));
        assert_eq!(power::cpu_cap(BALANCED), Some((99, 100)));
    }

    #[test]
    fn the_score_adds_weights_and_is_never_negative() {
        let f = |s| Finding::new("x", s, Text::EMPTY, Text::EMPTY);
        assert_eq!(score(&[f(Severity::Ok), f(Severity::Unknown)]), 100);
        assert_eq!(score(&[f(Severity::Critical), f(Severity::Warn), f(Severity::Info)]), 70);
        assert_eq!(score(&vec![f(Severity::Critical); 9]), 0);
    }

    /// With seven items unread and three fine, the screen said "100, Excellent".
    #[test]
    fn a_score_of_what_was_mostly_not_checked_is_partial() {
        let f = |s| Finding::new("x", s, Text::EMPTY, Text::EMPTY);
        assert!(partial(&[f(Severity::Ok), f(Severity::Unknown), f(Severity::Unknown)]));
        assert!(!partial(&[f(Severity::Ok), f(Severity::Unknown)]));
        assert!(!partial(&[f(Severity::Critical), f(Severity::Warn), f(Severity::Unknown)]));
        assert!(!partial(&[]));
    }

    #[test]
    fn the_full_speed_only_touches_what_is_plugged_in() {
        let [all, performance, third] = PROC_MAX_STATES;
        let read = |s: &str| match s {
            _ if s == all => Some((99, 60)),
            _ if s == performance => Some((100, 80)),
            _ => None,
        };
        assert_eq!(at_full(read), [(all, (100, 60))]);
        assert_eq!(at_full(|s| (s == third).then_some((50, 50))), [(third, (100, 50))]);
        assert!(at_full(|_| Some((100, 100))).is_empty());
    }

    #[test]
    fn serious_ones_come_first() {
        let mut v = [Severity::Ok, Severity::Unknown, Severity::Info, Severity::Critical, Severity::Warn];
        v.sort();
        assert_eq!(v, [Severity::Critical, Severity::Warn, Severity::Info, Severity::Unknown, Severity::Ok]);
    }
}
