//! Rules of the audit. Pure functions: they receive readings and return findings, which makes them testable.

use super::{Action, Finding, Severity};
use crate::core::error::Res;
use crate::core::eventlog::{self, Event};
use crate::core::fmt::{num, size, temp};
use crate::core::providers::battery::Battery;
use crate::core::smbios::Smbios;
use crate::core::sys::display::Monitor;
use crate::core::sys::power::{self, PowerMode};
use crate::core::sys::storage::{Health, Volume};
use crate::core::sys::tweaks::Tweak;
use crate::core::telemetry::Point;
use crate::core::win::{local_day, now_ms};
use crate::i18n::{msg, Key, Text};
use crate::modules::disks::DiskReport;
use crate::modules::gpu::Sheet;
use Severity::*;

pub fn ram(s: &Smbios, notebook: bool) -> Vec<Finding> {
    let sticks: Vec<_> = s.memory.iter().filter(|m| m.size.is_some()).collect();
    let mut out = vec![];
    let why = Key::audit_ram_why;
    match s.ram_speed() {
        Some((cur, rated)) => {
            if (cur as f64) < rated as f64 * 0.97 {
                let how = if notebook { Key::audit_ram_laptop } else { Key::audit_ram_xmp };
                out.push(
                    Finding::new(
                        "ram.speed",
                        if notebook { Info } else { Warn },
                        msg::audit_ram_at(cur),
                        msg::audit_ram_rated(rated, how),
                    )
                    .why(why)
                    .act(Action::tab(msg::action_bios_guide(), "bench.bios")),
                );
            } else {
                out.push(Finding::new("ram.speed", Ok, msg::audit_ram_ok(), format!("{cur} MT/s")).why(why));
            }
        }
        None => out.push(Finding::new("ram.speed", Unknown, msg::audit_ram_unknown(), msg::audit_ram_unknown_text())),
    }
    let channels: std::collections::BTreeSet<_> = sticks.iter().filter_map(|m| m.channel).collect();
    let one =
        sticks.len() == 1 || (sticks.len() > 1 && channels.len() == 1 && sticks.iter().all(|m| m.channel.is_some()));
    if one {
        out.push(
            Finding::new(
                "ram.channel",
                Warn,
                msg::audit_channel(),
                if sticks.len() == 1 { msg::audit_channel_one() } else { msg::audit_channel_same() },
            )
            .why(Key::audit_channel_why)
            .act(Action::tab(msg::action_modules(), "hw.system")),
        );
    }
    out
}

pub fn monitors(list: &[Monitor]) -> Vec<Finding> {
    let why = Key::audit_hz_why;
    list.iter()
        .map(|m| {
            // 0 and 1 mean "driver default", common in remote access and virtual machines.
            if m.current.hz <= 1 {
                return Finding::new(
                    format!("monitor.{}", m.device),
                    Unknown,
                    msg::audit_hz_unknown(&m.name),
                    msg::audit_hz_unknown_text(),
                );
            }
            // 59.94 Hz shows up as 59; a difference of 1 Hz isn't a problem.
            if m.current.hz + 1 < m.max_hz {
                Finding::new(
                    format!("monitor.{}", m.device),
                    Warn,
                    msg::audit_hz_low(&m.name, m.current.hz),
                    msg::audit_hz_accepts(m.max_hz, m.current.width, m.current.height),
                )
                .why(why)
                .act(Action::fix(msg::audit_hz_use(m.max_hz), format!("display:{}", m.device)))
            } else {
                Finding::new(
                    format!("monitor.{}", m.device),
                    Ok,
                    msg::audit_hz_ok(&m.name),
                    msg::audit_hz_at(m.current.hz, m.current.width, m.current.height),
                )
                .why(why)
            }
        })
        .collect()
}

pub fn pcie(gpus: &[Sheet], notebook: bool) -> Vec<Finding> {
    let why = Key::audit_pcie_why;
    gpus.iter()
        .filter(|g| !g.integrated)
        .filter_map(|g| {
            let l = g.link?;
            // The generation drops by itself with the GPU idle; only the width points to a connection problem.
            let text = msg::audit_pcie_lanes(l.width, l.max_width);
            Some(if l.width < l.max_width && notebook {
                Finding::new(
                    format!("pcie.{}", g.id),
                    Ok,
                    msg::audit_pcie_few(&g.name, l.width),
                    msg::audit_pcie_laptop(text),
                )
                .why(why)
            } else if l.width < l.max_width {
                Finding::new(
                    format!("pcie.{}", g.id),
                    Warn,
                    msg::audit_pcie_few(&g.name, l.width),
                    msg::audit_pcie_slot(text),
                )
                .why(why)
                .act(Action::tab(msg::action_buses(), "hw.buses"))
            } else {
                Finding::new(format!("pcie.{}", g.id), Ok, msg::audit_pcie_ok(&g.name), text).why(why)
            })
        })
        .collect()
}

pub fn volumes(v: &[Volume]) -> Vec<Finding> {
    let free = |b: u64| msg::audit_space_free(size(b));
    let why = Key::audit_space_why;
    let mut out: Vec<Finding> = v
        .iter()
        .filter(|v| v.kind == "fixed" && v.total > 4 << 30)
        .filter_map(|v| {
            let p = v.used_pct();
            (p >= 90.0).then(|| {
                Finding::new(
                    format!("space.{}", v.letter),
                    if p >= 97.0 && v.system { Critical } else { Warn },
                    msg::audit_space_low(&v.letter, num(p, 0)),
                    free(v.free),
                )
                .why(why)
                .act(Action::tab(msg::action_free_space(), "tools.cleaner"))
            })
        })
        .collect();
    if out.is_empty() {
        if let Some(s) = v.iter().find(|v| v.system && v.total > 0) {
            out.push(
                Finding::new("space", Ok, msg::audit_space_ok(), msg::audit_space_drive(&s.letter, free(s.free)))
                    .why(why),
            );
        }
    }
    out
}

pub fn disks(d: &[DiskReport]) -> Vec<Finding> {
    let mut out = vec![];
    for r in d.iter().filter(|r| !r.disk.removable) {
        let sev = match r.smart.status {
            Health::Critical => Critical,
            Health::Warning => Warn,
            _ => continue,
        };
        out.push(
            Finding::new(
                format!("disk.{}", r.disk.index),
                sev,
                msg::audit_disk(&r.disk.model),
                Text::join(&r.smart.reasons, "; "),
            )
            .why(Key::audit_disk_why)
            .act(Action::tab(msg::action_disk(), "hw.disks")),
        );
    }
    let known: Vec<_> = d.iter().filter(|r| r.smart.status == Health::Healthy).collect();
    if out.is_empty() && !known.is_empty() {
        out.push(Finding::new("disk", Ok, msg::audit_disks(), msg::audit_disks_ok(known.len())));
    }
    out
}

pub fn tweak(t: Tweak, on: Res<bool>) -> Vec<Finding> {
    let name = serde_json::to_value(t).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    let id = format!("tweak.{name}");
    let short = match t {
        Tweak::GameMode => Key::tweak_game_mode_name,
        Tweak::Hags => Key::tweak_hags_name,
        Tweak::DisableGameDvr => Key::tweak_dvr_name,
        _ => t.title(),
    };
    match on {
        // A feature missing from the hardware isn't a problem to fix.
        Err(_) => vec![],
        Result::Ok(true) => {
            // The audit only looks at continuous capture: recording on demand may well still be available.
            let (s, why) = match t {
                Tweak::DisableGameDvr => (Key::state_off, Key::audit_dvr),
                _ => (Key::state_on, t.detail()),
            };
            vec![Finding::new(id, Ok, short, s).why(why)]
        }
        Result::Ok(false) => {
            let (title, label) = if t == Tweak::DisableGameDvr {
                (msg::audit_dvr_on(), Key::action_turn_off)
            } else {
                (msg::audit_tweak_off(short), Key::action_turn_on)
            };
            let mut a = Action::fix(label, format!("tweak:{name}"));
            if let Some(a) = a.as_mut() {
                a.needs_admin = t.needs_admin();
                a.needs_reboot = t.needs_reboot();
            }
            let note = match t {
                Tweak::GameMode => Key::audit_game_mode,
                Tweak::DisableGameDvr => Key::audit_dvr,
                Tweak::Hags => Key::audit_hags,
                _ => t.detail(),
            };
            vec![Finding::new(id, Info, title, note).why(t.detail()).act(a)]
        }
    }
}

pub struct PlanState {
    pub guid: String,
    pub name: String,
    pub max_ac: Option<u32>,
    pub mode: Option<PowerMode>,
    pub on_ac: Option<bool>,
}

impl PlanState {
    pub fn read() -> Self {
        let guid = power::active().unwrap_or_default();
        Self {
            name: power::list().into_iter().find(|s| s.active).map(|s| s.name).unwrap_or_default(),
            max_ac: power::read_setting(&guid, power::SUB_PROCESSOR, power::PROC_MAX_STATE).ok().map(|v| v.0),
            mode: power::mode(),
            on_ac: power::status().on_ac,
            guid,
        }
    }
}

pub fn power_plan(p: &PlanState, notebook: bool) -> Vec<Finding> {
    if p.guid.is_empty() {
        return vec![];
    }
    let why = Key::audit_plan_why;
    let sev = if notebook { Info } else { Warn };
    let act = Action::tab(msg::action_power(), "tools.optimizer");
    if p.guid == power::POWER_SAVER {
        return vec![Finding::new("power.plan", sev, msg::audit_plan_saver(), p.name.clone()).why(why).act(act)];
    }
    if let Some(m) = p.max_ac.filter(|m| *m < 100) {
        let s = msg::audit_plan_limits(&p.name);
        return vec![Finding::new("power.plan", sev, msg::audit_cpu_limited(m), s).why(why).act(act)];
    }
    if p.mode == Some(PowerMode::Efficiency) && p.on_ac != Some(false) {
        let s = msg::audit_efficiency();
        let uri = Action {
            label: msg::action_settings(),
            kind: "uri",
            target: "ms-settings:powersleep".into(),
            needs_admin: false,
            needs_reboot: false,
        };
        return vec![Finding::new("power.plan", Info, msg::audit_eco_mode(), s).why(why).act(Some(uri))];
    }
    vec![Finding::new("power.plan", Ok, msg::audit_plan_ok(), p.name.clone()).why(why)]
}

/// Temperature and load read at the same moment.
type TempLoad = (Option<f32>, Option<f32>);

/// Only judges the idle temperature with at least 30 s of low load measured.
pub fn temperatures(h: &[Point], notebook: bool) -> Vec<Finding> {
    let tail = &h[h.len().saturating_sub(120)..];
    let (cpu_max, gpu_max) = if notebook { (72.0, 68.0) } else { (62.0, 58.0) };
    let mut out = vec![];
    let mut check = |id: &str, name: &str, limit: f32, pick: fn(&Point) -> TempLoad| {
        let v: Vec<f32> = tail
            .iter()
            .filter_map(|p| match pick(p) {
                (Some(t), Some(l)) if l < 15.0 => Some(t),
                _ => None,
            })
            .collect();
        if v.len() < 30 {
            return;
        }
        let avg = v.iter().sum::<f32>() / v.len() as f32;
        out.push(if avg > limit {
            Finding::new(
                format!("temp.{id}"),
                if avg > limit + 12.0 { Critical } else { Warn },
                msg::audit_temp_high(name, temp(f64::from(avg))),
                msg::audit_temp_expected(temp(f64::from(limit))),
            )
            .why(Key::audit_temp_why)
            .act(Action::tab(msg::action_sensors(), "hw.sensors"))
        } else {
            Finding::new(
                format!("temp.{id}"),
                Ok,
                msg::audit_temp_ok(name),
                msg::audit_temp_average(temp(f64::from(avg))),
            )
        });
    };
    check("cpu", "CPU", cpu_max, |p| (p.cpu_temp, p.cpu_load));
    check("gpu", "GPU", gpu_max, |p| (p.gpu_temp, p.gpu_load));
    out
}

const BUGCHECK: &str = "Microsoft-Windows-WER-SystemErrorReporting";
const KERNEL_POWER: &str = "Microsoft-Windows-Kernel-Power";
const WHEA: &str = "Microsoft-Windows-WHEA-Logger";

pub fn recent_events() -> Option<Vec<Event>> {
    let x = eventlog::xpath(&[(BUGCHECK, &[1001]), (KERNEL_POWER, &[41]), (WHEA, &[])], 30);
    eventlog::query("System", &x, 300).ok()
}

pub fn events(ev: &Option<Vec<Event>>) -> Vec<Finding> {
    let Some(ev) = ev else {
        return vec![Finding::new("crash", Unknown, msg::audit_events_unknown(), msg::audit_events_unknown_text())];
    };
    let mut out = vec![];
    let age = |e: &Event| (local_day(now_ms()) - local_day(e.ts)).max(0) as u64;
    let when = |d: u64| match d {
        0 => msg::audit_today(),
        1 => msg::audit_yesterday(),
        n => msg::audit_days_ago(n),
    };
    let bsod: Vec<_> = ev.iter().filter(|e| e.provider == BUGCHECK).collect();
    let lost: Vec<_> = ev
        .iter()
        .filter(|e| e.provider == KERNEL_POWER && e.data.get("BugcheckCode").is_none_or(|c| c == "0"))
        .collect();
    let whea: Vec<_> = ev.iter().filter(|e| e.provider == WHEA).collect();
    if let Some(e) = bsod.first() {
        out.push(
            Finding::new(
                "crash.bsod",
                if age(e) <= 7 { Critical } else { Warn },
                msg::audit_bsods(bsod.len()),
                msg::audit_bsod_last(when(age(e))),
            )
            .why(Key::audit_bsod_why)
            .act(Action::tab(msg::action_translate_crash(), "hw.crashes")),
        );
    }
    if let Some(e) = lost.first() {
        out.push(
            Finding::new(
                "crash.power",
                if lost.len() >= 3 { Warn } else { Info },
                msg::audit_lost(lost.len()),
                msg::audit_lost_last(when(age(e))),
            )
            .why(Key::audit_lost_why)
            .act(Action::tab(msg::action_events(), "hw.crashes")),
        );
    }
    if !whea.is_empty() {
        let fatal = whea.iter().any(|e| e.level <= 2);
        out.push(
            Finding::new(
                "crash.whea",
                if fatal { Critical } else { Warn },
                msg::audit_whea(whea.len()),
                msg::audit_whea_text(),
            )
            .why(Key::audit_whea_why)
            .act(Action::tab(msg::action_events(), "hw.crashes")),
        );
    }
    if out.is_empty() {
        out.push(Finding::new("crash", Ok, msg::audit_no_crashes(), msg::audit_no_crashes_text()));
    }
    out
}

pub fn batteries(b: &[Battery]) -> Vec<Finding> {
    b.iter()
        .filter_map(|b| {
            let w = b.wear_pct.get()?;
            let keep = 100.0 - w;
            Some(if w >= 40.0 {
                Finding::new(
                    format!("battery.{}", b.name),
                    if w >= 60.0 { Warn } else { Info },
                    msg::audit_battery(num(keep, 0)),
                    msg::audit_battery_text(),
                )
                .why(Key::audit_battery_why)
                .act(Action::tab(msg::action_battery(), "hw.energy"))
            } else {
                Finding::new(
                    format!("battery.{}", b.name),
                    Ok,
                    msg::audit_battery_ok(),
                    msg::audit_battery_keeps(num(keep, 0)),
                )
            })
        })
        .collect()
}

/// `failing`: devices with errors and whether a program created them.
///
/// `old`: graphics cards with a newer version in the last query, with the installed one and the available one.
pub fn drivers(failing: &[(String, bool)], old: &[(String, String, String)]) -> Vec<Finding> {
    let open = || Action::tab(msg::action_drivers(), "tools.drivers");
    let mut out: Vec<Finding> = old
        .iter()
        .map(|(name, now, latest)| {
            let text = msg::audit_driver_versions(name, now, latest);
            Finding::new(format!("drivers.gpu.{name}"), Info, msg::audit_driver_old(), text)
                .why(Key::audit_driver_why)
                .act(open())
        })
        .collect();
    let list = |software: bool| {
        let mut names: Vec<Text> = failing.iter().filter(|f| f.1 == software).map(|f| Text::plain(&*f.0)).collect();
        let n = names.len();
        if n > 3 {
            names.truncate(3);
            names.push(msg::list_more(n - 3));
        }
        (n, msg::list(names))
    };
    let (parts, names) = list(false);
    out.push(if parts == 0 {
        Finding::new("drivers", Ok, msg::audit_drivers_ok(), msg::audit_drivers_ok_text())
    } else {
        Finding::new("drivers", Warn, msg::audit_devices(parts), names).why(Key::audit_devices_why).act(open())
    });
    let (virtuals, names) = list(true);
    if virtuals > 0 {
        out.push(
            Finding::new("drivers.software", Info, msg::audit_virtual(virtuals), names)
                .why(Key::audit_virtual_why)
                .act(open()),
        );
    }
    out
}

pub fn ram_pressure(load: f64, total: f64) -> Vec<Finding> {
    if load < 90.0 || total == 0.0 {
        return vec![];
    }
    vec![Finding::new("ram.usage", Warn, msg::audit_ram_full(num(load, 0)), msg::audit_ram_full_text())
        .why(Key::audit_ram_full_why)
        .act(Action::tab(msg::action_processes(), "tools.optimizer"))]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::smbios::Dimm;
    use crate::core::sys::display::Mode;

    #[test]
    fn failing_and_outdated_drivers() {
        let ok = drivers(&[], &[]);
        assert!(ok.len() == 1 && ok[0].severity == Ok);
        let old = [("RTX 3060".to_string(), "610.47".to_string(), "621.47".to_string())];
        let names = ["A", "B", "C", "D"].map(|n| (n.to_string(), false));
        let f = drivers(&names, &old);
        assert_eq!(f[0].summary, "RTX 3060: 610.47 installed, 621.47 available.");
        assert_eq!(f[0].severity, Info);
        assert_eq!(f[1].title, "4 devices with errors");
        assert_eq!(f[1].summary, "A, B, C, and 1 more");
        let f = drivers(&[("Virtual microphone".into(), true)], &[]);
        assert_eq!(f[1].title, "1 virtual device with errors");
        assert_eq!((f[0].severity, f[1].severity), (Ok, Info));
    }

    fn dimm(ch: char, speed: u32, conf: u32, part: &str) -> Dimm {
        Dimm {
            size: Some(8 << 30),
            channel: Some(ch),
            speed: Some(speed),
            configured: Some(conf),
            part: Some(part.into()),
            ..Default::default()
        }
    }
    fn sm(m: Vec<Dimm>) -> Smbios {
        Smbios { memory: m, ..Default::default() }
    }
    fn sev<'a>(f: &'a [Finding], id: &str) -> Option<&'a Severity> {
        f.iter().find(|x| x.id == id).map(|x| &x.severity)
    }

    #[test]
    fn ram_without_xmp() {
        let kit = "CMK16GX4M2B3200C16";
        let s = sm(vec![dimm('A', 2133, 2133, kit), dimm('B', 2133, 2133, kit)]);
        assert_eq!(sev(&ram(&s, false), "ram.speed"), Some(&Warn));
        assert_eq!(sev(&ram(&s, true), "ram.speed"), Some(&Info));
        assert_eq!(sev(&ram(&s, false), "ram.channel"), None);
    }

    #[test]
    fn correct_ram_and_a_bios_that_reports_mhz() {
        let s = sm(vec![dimm('A', 3200, 3200, ""), dimm('B', 3200, 3200, "")]);
        assert_eq!(sev(&ram(&s, false), "ram.speed"), Some(&Ok));
        let s = sm(vec![dimm('A', 3200, 1600, ""), dimm('B', 3200, 1600, "")]);
        assert_eq!(sev(&ram(&s, false), "ram.speed"), Some(&Ok));
        assert_eq!(sev(&ram(&sm(vec![]), false), "ram.speed"), Some(&Unknown));
    }

    #[test]
    fn single_channel_ram() {
        assert_eq!(sev(&ram(&sm(vec![dimm('A', 3200, 3200, "")]), false), "ram.channel"), Some(&Warn));
        let s = sm(vec![dimm('A', 3200, 3200, ""), dimm('A', 3200, 3200, "")]);
        assert_eq!(sev(&ram(&s, false), "ram.channel"), Some(&Warn));
    }

    #[test]
    fn a_monitor_below_its_maximum_has_a_fix() {
        let m = |hz, max| Monitor {
            device: r"\\.\DISPLAY1".into(),
            name: "Display".into(),
            adapter: String::new(),
            primary: true,
            current: Mode { width: 1920, height: 1080, hz, bpp: 32 },
            max_hz: max,
            native: None,
            rates: vec![],
            hdr: None,
        };
        let f = monitors(&[m(60, 165)]);
        assert_eq!(f[0].severity, Warn);
        assert_eq!(f[0].action.as_ref().unwrap().target, r"display:\\.\DISPLAY1");
        assert_eq!(monitors(&[m(59, 60)])[0].severity, Ok);
    }

    #[test]
    fn disk_space() {
        let v = |used: u64, system| Volume {
            letter: "C:".into(),
            total: 100 << 30,
            free: (100 - used) << 30,
            kind: "fixed",
            system,
            ..Default::default()
        };
        assert_eq!(volumes(&[v(50, true)])[0].severity, Ok);
        assert_eq!(volumes(&[v(92, true)])[0].severity, Warn);
        assert_eq!(volumes(&[v(98, true)])[0].severity, Critical);
        assert_eq!(volumes(&[v(98, false)])[0].severity, Warn);
    }

    #[test]
    fn power_plan_states() {
        let p = |guid: &str, max, mode| PlanState {
            guid: guid.into(),
            name: "P".into(),
            max_ac: Some(max),
            mode: Some(mode),
            on_ac: Some(true),
        };
        let s = |p: PlanState, nb| power_plan(&p, nb)[0].severity;
        assert_eq!(s(p(power::POWER_SAVER, 100, PowerMode::Balanced), false), Warn);
        assert_eq!(s(p(power::BALANCED, 99, PowerMode::Balanced), true), Info);
        assert_eq!(s(p(power::BALANCED, 100, PowerMode::Efficiency), false), Info);
        assert_eq!(s(p(power::BALANCED, 100, PowerMode::Balanced), false), Ok);
    }

    #[test]
    fn temperature_only_with_low_load_and_enough_data() {
        let pt = |t, l| Point { cpu_temp: Some(t), cpu_load: Some(l), ..Default::default() };
        assert!(temperatures(&vec![pt(90.0, 5.0); 10], false).is_empty());
        assert!(temperatures(&vec![pt(90.0, 80.0); 100], false).is_empty());
        assert_eq!(temperatures(&vec![pt(65.0, 5.0); 100], false)[0].severity, Warn);
        assert_eq!(temperatures(&vec![pt(65.0, 5.0); 100], true)[0].severity, Ok);
        assert_eq!(temperatures(&vec![pt(90.0, 5.0); 100], false)[0].severity, Critical);
    }

    #[test]
    fn crash_events() {
        let e = |p: &str, level, code: &str| Event {
            provider: p.into(),
            level,
            ts: now_ms(),
            data: [("BugcheckCode".to_string(), code.to_string())].into(),
            ..Default::default()
        };
        assert_eq!(events(&None)[0].severity, Unknown);
        assert_eq!(events(&Some(vec![]))[0].severity, Ok);
        let f =
            events(&Some(vec![e(BUGCHECK, 2, ""), e(KERNEL_POWER, 1, "159"), e(KERNEL_POWER, 1, "0"), e(WHEA, 3, "")]));
        assert_eq!(sev(&f, "crash.bsod"), Some(&Critical));
        // Event 41 with a code is the same blue screen and doesn't count again.
        assert!(f.iter().any(|x| x.id == "crash.power" && x.title.has("1 ")));
        assert_eq!(sev(&f, "crash.whea"), Some(&Warn));
    }
}
