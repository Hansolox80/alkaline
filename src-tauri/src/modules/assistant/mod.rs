//! "New PC" assistant: what to check after building, buying or reinstalling a PC.
//!
//! An aggregator module. The state of each item comes from the audit, the Windows tweaks and the test history; only the
//! manual tests keep a mark made by the person.

use crate::core::fmt::temp;
use crate::core::load::Kind;
use crate::core::outcome::Outcome;
use crate::core::paths::{read_json, write_json};
use crate::core::sys::power;
use crate::core::sys::tweaks::Tweak;
use crate::core::win::now_ms;
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Key, Text};
use crate::modules::overview::{self, Action, Finding, Severity};
use crate::modules::{gpu, stress};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

const MODULE: &str = "assistant";
const FILE: &str = "assistant.json";
/// Duration of the thermal validation, in seconds.
const THERMAL: u32 = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Group {
    Screen,
    Performance,
    Bios,
    Drivers,
    Devices,
    Thermal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Done,
    Todo,
    /// This PC doesn't say.
    Unknown,
}

#[derive(Clone, Debug, Serialize)]
pub struct Step {
    id: String,
    group: Group,
    title: Text,
    why: Text,
    state: State,
    /// What was read on this PC.
    found: Text,
    action: Option<Action>,
    /// Only the person can tell whether it's right.
    manual: bool,
    /// When it was checked.
    ts: Option<u64>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    /// Manual tests that were checked, and when.
    marks: BTreeMap<String, u64>,
}

static LOCK: Mutex<()> = Mutex::new(());

fn store(ctx: &Ctx) -> Store {
    read_json(&ctx.paths.file(FILE)).unwrap_or_default()
}

/// (code, title, why check it, button, tab)
const MANUAL: [(&str, Key, Key, Key, &str); 6] = [
    ("pixels", Key::newpc_pixels, Key::newpc_pixels_why, Key::newpc_pixels_go, "net.monitor"),
    ("keyboard", Key::newpc_keyboard, Key::newpc_keyboard_why, Key::newpc_keyboard_go, "net.keyboard"),
    ("mouse", Key::newpc_mouse, Key::newpc_mouse_why, Key::newpc_mouse_go, "net.mouse"),
    ("audio", Key::newpc_audio, Key::newpc_audio_why, Key::newpc_audio_go, "net.audio"),
    ("microphone", Key::newpc_microphone, Key::newpc_microphone_why, Key::newpc_microphone_go, "net.audio"),
    ("gamepad", Key::newpc_gamepad, Key::newpc_gamepad_why, Key::newpc_gamepad_go, "net.gamepad"),
];

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Args {
    force: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    steps: Vec<Step>,
    notebook: bool,
    /// Tweaks applied by the assistant that can still be undone.
    changes: usize,
}

pub fn status(ctx: &Arc<Ctx>, a: Args) -> Res<Status> {
    let audit = overview::run_audit(ctx, a.force)?;
    let marks = store(ctx).marks;
    let mut steps: Vec<Step> = audit.findings.iter().filter_map(from_finding).collect();
    steps.extend([Tweak::WindowedOptimizations, Tweak::DisableMouseAccel].into_iter().filter_map(from_tweak));
    steps.extend(rebar(ctx));
    steps.extend(MANUAL.iter().map(|(id, title, why, label, tab)| {
        let ts = marks.get(*id).copied();
        Step {
            id: (*id).into(),
            group: if *id == "pixels" { Group::Screen } else { Group::Devices },
            title: (*title).into(),
            why: (*why).into(),
            state: if ts.is_some() { State::Done } else { State::Todo },
            found: if ts.is_some() { Key::newpc_checked } else { Key::newpc_unchecked }.into(),
            action: Action::tab(*label, tab),
            manual: true,
            ts,
        }
    }));
    steps.push(thermal(&stress::history(ctx, ())?));
    steps.sort_by_key(|s| s.group as u8);
    Ok(Status { steps, notebook: power::status().has_battery, changes: ctx.rollback.active_count(Some(MODULE)) })
}

/// Only the findings that are part of setting up a new PC.
fn from_finding(f: &Finding) -> Option<Step> {
    let group = match f.id.split('.').next()? {
        "monitor" => Group::Screen,
        "tweak" | "power" => Group::Performance,
        "ram" if f.id != "ram.usage" => Group::Bios,
        "pcie" => Group::Bios,
        "drivers" => Group::Drivers,
        _ => return None,
    };
    Some(Step {
        id: f.id.clone(),
        group,
        title: f.title.clone(),
        why: f.impact.clone(),
        state: match f.severity {
            Severity::Ok => State::Done,
            Severity::Unknown => State::Unknown,
            _ => State::Todo,
        },
        found: f.summary.clone(),
        action: f.action.clone(),
        manual: false,
        ts: None,
    })
}

fn from_tweak(t: Tweak) -> Option<Step> {
    let on = t.is_on().ok()?;
    let id = serde_json::to_value(t).ok()?.as_str()?.to_string();
    let (ok, todo) = match t {
        Tweak::DisableMouseAccel => (Key::newpc_accel_off, Key::newpc_accel_on),
        _ => (Key::tweak_windowed, Key::newpc_windowed_off),
    };
    Some(Step {
        group: if t == Tweak::DisableMouseAccel { Group::Screen } else { Group::Performance },
        title: if on { ok } else { todo }.into(),
        why: t.detail().into(),
        state: if on { State::Done } else { State::Todo },
        found: if on { Key::newpc_recommended } else { Key::newpc_default }.into(),
        action: (!on)
            .then(|| {
                Action::fix(
                    if t == Tweak::DisableMouseAccel { Key::action_turn_off } else { Key::action_turn_on },
                    format!("tweak:{id}"),
                )
            })
            .flatten(),
        id: format!("tweak.{id}"),
        manual: false,
        ts: None,
    })
}

fn rebar(ctx: &Arc<Ctx>) -> Vec<Step> {
    gpu::sheets(ctx, false)
        .into_iter()
        .filter(|g| !g.integrated)
        .filter_map(|g| {
            let on = g.rebar?;
            Some(Step {
                id: format!("rebar.{}", g.id),
                group: Group::Bios,
                title: if on { Key::newpc_rebar_on } else { Key::newpc_rebar_off }.into(),
                why: msg::newpc_rebar_why(),
                state: if on { State::Done } else { State::Todo },
                found: g.name.into(),
                action: (!on).then(|| Action::tab(Key::action_bios_guide, "bench.bios")).flatten(),
                manual: false,
                ts: None,
            })
        })
        .collect()
}

/// The last complete CPU test of at least two minutes.
fn thermal(history: &[stress::Entry]) -> Step {
    let last =
        history.iter().find(|e| e.cpu && (e.end.outcome == Outcome::Failed || e.elapsed + 1.0 >= f64::from(THERMAL)));
    let mut s = Step {
        id: "thermal".into(),
        group: Group::Thermal,
        title: msg::newpc_thermal(),
        why: msg::newpc_thermal_why(),
        state: State::Todo,
        found: msg::newpc_thermal_todo(),
        action: None,
        manual: false,
        ts: last.map(|e| e.ts),
    };
    if let Some(e) = last {
        let t = |n: &str, v: Option<f64>| v.map(|v| msg::newpc_reached(Text::plain(n), temp(v)));
        // A test without the CPU temperature says nothing about the cooling.
        let cpu = t("CPU", e.peak.cpu_temp).unwrap_or_else(msg::newpc_thermal_unread);
        let temps: Vec<Text> = [Some(cpu), t("GPU", e.peak.gpu_temp)].into_iter().flatten().collect();
        let done = e.end.outcome != Outcome::Failed && e.peak.cpu_temp.is_some();
        s.state = if done { State::Done } else { State::Todo };
        s.found = Text::join(&[e.end.title.clone(), Text::join(&temps, ", ")], ". ");
    }
    s
}

#[derive(Deserialize)]
pub struct ApplyArgs {
    /// Targets in the format of the audit, such as `tweak:game_mode`.
    targets: Vec<String>,
}

#[derive(Serialize)]
pub struct Failure {
    target: String,
    message: Text,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    changed: usize,
    needs_reboot: bool,
    failed: Vec<Failure>,
}

/// Applies several fixes. The failure of one doesn't stop the others.
pub fn apply(ctx: &Arc<Ctx>, a: ApplyArgs) -> Res<Applied> {
    let mut out = Applied { changed: 0, needs_reboot: false, failed: vec![] };
    for target in a.targets {
        // The display's refresh rate has its own confirmation, with an automatic way back.
        if !target.starts_with("tweak:") {
            return Err(ApiError::invalid(msg::newpc_bad_fix()));
        }
        match overview::apply_fix(ctx, MODULE, &target) {
            Ok(r) => {
                out.changed += r.changed;
                out.needs_reboot |= r.needs_reboot && r.changed > 0;
            }
            Err(e) => out.failed.push(Failure { target, message: e.message }),
        }
    }
    Ok(out)
}

pub fn undo(ctx: &Arc<Ctx>, _: ()) -> Res<usize> {
    let (n, errors) = ctx.rollback.revert_all(Some(MODULE));
    overview::forget();
    errors.into_iter().next().map_or(Ok(n), |e| Err(ApiError::new(e)))
}

#[derive(Deserialize)]
pub struct MarkArgs {
    id: String,
    done: bool,
}

pub fn mark(ctx: &Arc<Ctx>, a: MarkArgs) -> Res<()> {
    if !MANUAL.iter().any(|m| m.0 == a.id) {
        return Err(ApiError::invalid(msg::newpc_bad_test()));
    }
    let _g = LOCK.lock();
    let mut s = store(ctx);
    if a.done {
        s.marks.insert(a.id, now_ms());
    } else {
        s.marks.remove(&a.id);
    }
    write_json(&ctx.paths.file(FILE), &s)?;
    Ok(())
}

/// Two minutes of CPU and GPU together. The progress comes out in `stress.status`.
pub fn validate(ctx: &Arc<Ctx>, _: ()) -> Res<()> {
    let notebook = power::status().has_battery;
    let gpu = ctx.hub.gpus.lock().adapters.iter().any(|a| !a.integrated);
    stress::start(ctx, validation(notebook, gpu))
}

fn validation(notebook: bool, gpu: bool) -> stress::StartArgs {
    stress::StartArgs {
        cpu: true,
        gpu,
        kind: Kind::default(),
        threads: 0,
        seconds: THERMAL,
        // Laptop CPUs work near 95 °C by design; there, the cutoff only catches what goes beyond that.
        cpu_limit: if notebook { 101.0 } else { 95.0 },
        gpu_limit: 90.0,
        // Without a temperature there is nothing to validate, and nobody agreed to a test without the cutoff.
        allow_blind: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::outcome::End;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::sys::tweaks;

    #[test]
    fn marks_manual_tests_and_saves_them() {
        let ctx = Ctx::new(Paths::at(temp_dir("assistant")));
        mark(&ctx, MarkArgs { id: "audio".into(), done: true }).unwrap();
        let s = status(&ctx, Args::default()).unwrap();
        let find = |id: &str| s.steps.iter().find(|x| x.id == id).unwrap();
        assert_eq!((find("audio").state, find("keyboard").state), (State::Done, State::Todo));
        assert!(find("audio").ts.is_some());
        assert_eq!(find("thermal").state, State::Todo);
        // The groups come out in the order in which the person should follow them.
        assert!(s.steps.windows(2).all(|w| w[0].group as u8 <= w[1].group as u8));
        assert!(mark(&ctx, MarkArgs { id: "x".into(), done: true }).is_err());
    }

    #[test]
    fn applies_and_undoes_in_the_name_of_the_assistant() {
        let _g = tweaks::TEST.lock();
        let ctx = Ctx::new(Paths::at(temp_dir("assistant2")));
        let t = Tweak::WindowedOptimizations;
        let before = t.is_on().unwrap();
        // The setup has a record of its own: in the same history, going back to the factory value would close the
        // change.
        let prep = Ctx::new(Paths::at(temp_dir("assistant-setup")));
        t.set(&prep.rollback, "setup", false).unwrap();
        let r = apply(&ctx, ApplyArgs { targets: vec!["tweak:windowed_optimizations".into()] }).unwrap();
        assert!(r.failed.is_empty() && t.is_on().unwrap());
        assert_eq!(ctx.rollback.active_of(MODULE).len(), 1);
        undo(&ctx, ()).unwrap();
        assert!(!t.is_on().unwrap() && ctx.rollback.active_of(MODULE).is_empty());
        prep.rollback.revert_all(None);
        assert_eq!(t.is_on().unwrap(), before);
        assert!(apply(&ctx, ApplyArgs { targets: vec!["display:x".into()] }).is_err());
    }

    #[test]
    fn a_tweak_counts_once_whatever_the_number_of_values() {
        let _windows = tweaks::factory_windows();
        let ctx = Ctx::with_rights(Paths::at(temp_dir("assistant3")), true);
        let targets = ["tweak:disable_game_dvr", "tweak:disable_mouse_accel"].map(String::from).to_vec();
        assert_eq!(apply(&ctx, ApplyArgs { targets }).unwrap().changed, 2);
        assert_eq!(status(&ctx, Args::default()).unwrap().changes, 2);
        assert_eq!(undo(&ctx, ()).unwrap(), 2);
        assert_eq!(status(&ctx, Args::default()).unwrap().changes, 0);
    }

    #[test]
    fn the_thermal_validation_uses_the_last_complete_test() {
        let e = |elapsed, outcome, temp| stress::Entry {
            ts: 5,
            cpu: true,
            gpu: true,
            kind: Kind::default(),
            planned: 120,
            elapsed,
            peak: stress::Peak { cpu_temp: Some(temp), gpu_temp: Some(70.0), ..Default::default() },
            end: End::new(outcome, Text::plain("Test finished"), ""),
        };
        // Interrupted near the start doesn't count.
        assert_eq!(thermal(&[e(10.0, Outcome::Stopped, 60.0)]).state, State::Todo);
        let s = thermal(&[e(10.0, Outcome::Stopped, 60.0), e(120.0, Outcome::Passed, 88.4)]);
        assert_eq!(s.state, State::Done);
        assert_eq!(s.found, "Test finished. CPU up to 88 °C, GPU up to 70 °C");
        // A thermal cutoff needs attention even if it was quick.
        assert_eq!(thermal(&[e(12.0, Outcome::Failed, 101.0)]).state, State::Todo);
        // Passing without having read the CPU temperature validates nothing.
        let mut blind = e(120.0, Outcome::Passed, 0.0);
        blind.peak.cpu_temp = None;
        let s = thermal(&[blind]);
        assert_eq!(s.state, State::Todo);
        assert_eq!(s.found, "Test finished. CPU temperature not read, GPU up to 70 °C");
    }

    #[test]
    fn the_thermal_validation_never_runs_without_a_sensor() {
        assert!(!validation(true, true).allow_blind && !validation(false, false).allow_blind);
    }
}
