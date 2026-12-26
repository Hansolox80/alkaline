//! Tweaks that live in the power plan. They only touch the plan in use and, except for the turbo, only what counts with the
//! PC plugged in.

use super::{Choice, Reading, Tweak};
use crate::core::cpuinfo;
use crate::core::error::{ApiError, Res};
use crate::core::fmt::num;
use crate::core::providers::cpu::cpu_name;
use crate::core::rollback::Change;
use crate::core::sys::power::{self, *};
use crate::i18n::{msg, Key};
use std::sync::OnceLock;

/// The plan in use. Empty when Windows doesn't say: then there is nothing to read or to write in it.
pub fn active_plan() -> String {
    power::active().unwrap_or_default()
}

/// The plan of each choice. On the PCs that hide it, a copy that only starts to exist when it's turned on.
pub fn plan_for(to: Choice) -> Res<String> {
    match to {
        Choice::High => power::plan_of(HIGH_PERFORMANCE),
        Choice::Ultimate => power::plan_of(ULTIMATE),
        _ => Ok(BALANCED.to_string()),
    }
}

pub fn plan() -> Res<Reading> {
    let now = power::active()?;
    let is = |t: &str| now == t || copy_of(t).is_ok_and(|c| c == now);
    // Copies made by `powercfg -duplicatescheme` have an identifier of their own and the name of the plan that they came
    // from, in the language of Windows.
    let name = power::name_of(&now);
    let plain = name.to_string().to_lowercase();
    let named = |all: [&str; 2]| all.iter().any(|n| plain.contains(n));
    let choice = if now == BALANCED {
        Choice::Balanced
    } else if is(HIGH_PERFORMANCE) || named(["alto desempenho", "high performance"]) {
        Choice::High
    } else if is(ULTIMATE) || named(["desempenho máximo", "ultimate performance"]) {
        Choice::Ultimate
    } else {
        return Ok(Reading::default().note(msg::tweak_plan_other(name)));
    };
    Ok(Reading::of(choice))
}

fn missing() -> ApiError {
    ApiError::unsupported(msg::tweak_no_setting())
}

fn factory(plan: &str, sub: &str, setting: &str) -> Res<(u32, u32)> {
    power::default_setting(plan, sub, setting).ok_or_else(|| ApiError::unsupported(msg::tweak_no_default()))
}

/// Settings of the processor that this Windows has: on hybrid CPUs, one for each type of core.
fn present(plan: &str, all: &[&'static str]) -> Vec<(&'static str, (u32, u32))> {
    all.iter().filter_map(|s| Some((*s, power::upcoming_setting(plan, SUB_PROCESSOR, s).ok()?))).collect()
}

/* ───────────── What a device saves when idle ───────────── */

fn place(t: Tweak) -> (&'static str, &'static str) {
    if t == Tweak::UsbSuspend {
        (SUB_USB, USB_SUSPEND)
    } else {
        (SUB_PCIE, PCIE_ASPM)
    }
}

/// Settings in which 0 is off.
pub fn plugged(t: Tweak) -> Res<Reading> {
    let ((sub, setting), plan) = (place(t), power::active()?);
    let now = power::read_setting(&plan, sub, setting).map_err(|_| missing())?;
    let r = Reading::toggle(now.0 == 0);
    let same = now.0 == 0 && power::default_setting(&plan, sub, setting).is_some_and(|d| d.0 == 0);
    Ok(if same { r.fixed(Key::tweak_already) } else { r })
}

pub fn plugged_change(t: Tweak, plan: &str, on: bool) -> Res<Change> {
    let (sub, setting) = place(t);
    let battery = power::upcoming_setting(plan, sub, setting).map_err(|_| missing())?.1;
    let ac = if on { 0 } else { factory(plan, sub, setting)?.0 };
    Change::power_setting(plan, sub, setting, (ac, battery))
}

/* ───────────── Core parking ───────────── */

/// Ryzen processors with two groups of cores and 3D cache in one of them: Windows parks the other group during a game.
fn needs_parking(name: &str, cores: u32) -> bool {
    name.to_uppercase().contains("X3D") && cores > 8
}

pub fn parking() -> Res<Reading> {
    static NEEDS: OnceLock<bool> = OnceLock::new();
    if *NEEDS.get_or_init(|| needs_parking(&cpu_name(), cpuinfo::topology().cores)) {
        return Err(ApiError::unsupported(msg::tweak_parking_x3d()));
    }
    let plan = power::active()?;
    let now = present(&plan, &PROC_MIN_CORES);
    if now.is_empty() {
        return Err(missing());
    }
    let on = now.iter().all(|(_, v)| v.0 >= 100);
    let factory = |s: &str| power::default_setting(&plan, SUB_PROCESSOR, s).is_some_and(|d| d.0 >= 100);
    let r = Reading::toggle(on);
    Ok(if on && now.iter().all(|(s, _)| factory(s)) { r.fixed(Key::tweak_already) } else { r })
}

pub fn parking_changes(plan: &str, on: bool) -> Res<Vec<Change>> {
    present(plan, &PROC_MIN_CORES)
        .into_iter()
        .map(|(s, (_, battery))| {
            let ac = if on { 100 } else { factory(plan, SUB_PROCESSOR, s)?.0 };
            Change::power_setting(plan, SUB_PROCESSOR, s, (ac, battery))
        })
        .collect()
}

/* ───────────── Turbo ───────────── */

/// Halfway between the base and the highest clock, where most of the speed is and little of the heat.
fn halfway(base: u32, turbo: Option<u32>) -> Option<u32> {
    // Without knowing the turbo, a little above the base.
    let top = turbo.unwrap_or(base + base / 5);
    Some((base + top) / 2 / 100 * 100).filter(|mhz| *mhz > base)
}

/// Clock of the "Efficient" choice on this CPU.
fn efficient() -> Option<u32> {
    #[cfg(test)]
    if let Some(mhz) = crate::core::pretend::get("turbo:efficient") {
        return mhz;
    }
    static MHZ: OnceLock<Option<u32>> = OnceLock::new();
    *MHZ.get_or_init(|| {
        let base = cpuinfo::base_mhz()?;
        halfway(base, cpuinfo::turbo_mhz(base))
    })
}

fn has_turbo() -> bool {
    #[cfg(test)]
    if let Some(yes) = crate::core::pretend::get("turbo:exists") {
        return yes;
    }
    cpuinfo::has_turbo()
}

pub fn turbo() -> Res<Reading> {
    let plan = power::active()?;
    let boost = power::read_setting(&plan, SUB_PROCESSOR, PROC_BOOST).map_err(|_| missing())?.0;
    if boost != 0 && !has_turbo() {
        return Err(ApiError::unsupported(msg::tweak_no_turbo()));
    }
    let limit = present(&plan, &PROC_MAX_CLOCKS).iter().map(|(_, v)| v.0).filter(|mhz| *mhz > 0).min();
    let mhz = |v: u32| num(v as f64, 0);
    let r = match limit {
        _ if boost == 0 => Reading::of(Choice::Off),
        None => Reading::of(Choice::Default),
        Some(n) if Some(n) == efficient() => Reading::of(Choice::Efficient),
        Some(n) => return Ok(Reading::default().note(msg::tweak_turbo_other(mhz(n)))),
    };
    Ok(match (power::cpu_cap(&plan), efficient()) {
        (Some((held, _)), _) if held < 100 => r.note(msg::tweak_turbo_held(held)),
        (_, Some(n)) => r.note(msg::tweak_turbo_cap(mhz(n))),
        _ => r,
    })
}

pub fn turbo_changes(plan: &str, to: Choice) -> Res<Vec<Change>> {
    let limit = match to {
        Choice::Efficient => efficient().ok_or_else(|| ApiError::unsupported(msg::tweak_no_clock()))?,
        _ => 0,
    };
    let boost = match (to, power::upcoming_setting(plan, SUB_PROCESSOR, PROC_BOOST).map_err(|_| missing())?) {
        (Choice::Off, _) => (0, 0),
        // A turbo that is on stays in the mode that it has.
        (Choice::Efficient, now) if now.0 != 0 => now,
        _ => factory(plan, SUB_PROCESSOR, PROC_BOOST)?,
    };
    let mut out = vec![Change::power_setting(plan, SUB_PROCESSOR, PROC_BOOST, boost)?];
    for (s, _) in present(plan, &PROC_MAX_CLOCKS) {
        out.push(Change::power_setting(plan, SUB_PROCESSOR, s, (limit, limit))?);
    }
    if to == Choice::Efficient && out.len() == 1 {
        return Err(missing());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn efficient_is_halfway_to_the_turbo() {
        // Core i7-11800H: 2.3 GHz with turbo up to 4.6.
        assert_eq!(halfway(2300, Some(4600)), Some(3400));
        assert_eq!(halfway(3700, Some(5600)), Some(4600));
        // Without knowing the turbo, it stays close to the base.
        assert_eq!(halfway(3000, None), Some(3300));
        // Too close to make a difference.
        assert_eq!(halfway(3000, Some(3100)), None);
    }

    #[test]
    fn the_ryzens_with_two_groups_of_cores_keep_parking() {
        assert!(needs_parking("AMD Ryzen 9 7950X3D 16-Core Processor", 16));
        assert!(!needs_parking("AMD Ryzen 7 9800X3D 8-Core Processor", 8));
        assert!(!needs_parking("11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz", 8));
    }
}
