//! Rules of the audit. Pure functions: they receive readings and return findings, which makes them testable.

use super::{Action, Finding, Severity};
use crate::core::cpuinfo;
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
    let sticks = s.sticks().count();
    // Next to the CPU, at the speed and in the channels that the maker chose: there is nothing to adjust or to add.
    let fixed = s.ram_is_low_power();
    let mut out = vec![];
    let why = Key::audit_ram_why;
    match s.ram_speed() {
        Some((cur, rated)) if fixed && cur < rated => {
            out.push(Finding::new("ram.speed", Ok, msg::audit_ram_at(cur), msg::audit_ram_fixed(rated)).why(why))
        }
        Some((cur, rated)) if (cur as f64) < rated as f64 * 0.97 => {
            let four = sticks >= 4 && s.sticks().any(|m| m.kind == Some("DDR5"));
            let how = match () {
                _ if notebook => Key::audit_ram_laptop,
                _ if four => Key::audit_ram_four,
                _ => Key::audit_ram_xmp,
            };
            out.push(
                Finding::new(
                    "ram.speed",
                    if notebook || four { Info } else { Warn },
                    msg::audit_ram_at(cur),
                    msg::audit_ram_rated(rated, how),
                )
                .why(why)
                .act(Action::tab(msg::action_bios_guide(), "bench.bios")),
            );
        }
        Some((cur, _)) => out.push(Finding::new("ram.speed", Ok, msg::audit_ram_ok(), format!("{cur} MT/s")).why(why)),
        None => out.push(Finding::new("ram.speed", Unknown, msg::audit_ram_unknown(), msg::audit_ram_unknown_text())),
    }
    // A virtual machine lists one module of an unknown type.
    let known = !fixed && s.sticks().all(|m| m.kind.is_some());
    let alone = sticks == 1 && s.memory.len() > 1;
    if known && (alone || (sticks > 1 && s.ram_channels() == Some(1))) {
        out.push(
            Finding::new(
                "ram.channel",
                Warn,
                msg::audit_channel(),
                if alone { msg::audit_channel_one() } else { msg::audit_channel_same() },
            )
            .why(Key::audit_channel_why)
            .act(Action::tab(msg::action_modules(), "hw.system")),
        );
    }
    out
}

pub fn monitors(list: &[Monitor], on_battery: bool) -> Vec<Finding> {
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
            if let Some(high) = m.dynamic_hz.filter(|h| *h > m.current.hz) {
                return Finding::new(
                    format!("monitor.{}", m.device),
                    Ok,
                    msg::audit_hz_dynamic(&m.name),
                    msg::audit_hz_dynamic_text(m.current.hz, high),
                )
                .why(why);
            }
            // 59.94 Hz shows up as 59; a difference of 1 Hz isn't a problem.
            if m.current.hz + 1 < m.max_hz {
                let (width, height) = (m.current.width, m.current.height);
                Finding::new(
                    format!("monitor.{}", m.device),
                    if on_battery { Info } else { Warn },
                    msg::audit_hz_low(&m.name, m.current.hz),
                    if on_battery {
                        msg::audit_hz_battery(m.max_hz, width, height)
                    } else {
                        msg::audit_hz_accepts(m.max_hz, width, height)
                    },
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
                // Half of the lanes is common in boards that share them with an M.2 drive, and games barely notice.
                let half = l.width >= 8;
                Finding::new(
                    format!("pcie.{}", g.id),
                    if half { Info } else { Warn },
                    msg::audit_pcie_few(&g.name, l.width),
                    if half { msg::audit_pcie_half(text) } else { msg::audit_pcie_slot(text) },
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
    const GB: u64 = 1 << 30;
    let free = |b: u64| msg::audit_space_free(size(b));
    let why = Key::audit_space_why;
    let mut out: Vec<Finding> = v
        .iter()
        // The recovery partitions of the makers have a few GB and are born full.
        .filter(|v| v.kind == "fixed" && (v.system || v.total >= 32 * GB))
        // A tenth of a large drive is still a lot of room.
        .filter(|v| v.free < (v.total / 10).min(50 * GB))
        .map(|v| {
            let critical = v.system && v.free < (v.total / 25).min(10 * GB);
            Finding::new(
                format!("space.{}", v.letter),
                if critical { Critical } else { Warn },
                msg::audit_space_low(&v.letter, num(v.used_pct().min(99.0), 0)),
                free(v.free),
            )
            .why(why)
            .act(Action::tab(msg::action_free_space(), "tools.cleaner"))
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
    let count = |s| d.iter().filter(|r| !r.disk.removable && r.smart.status == s).count();
    let (healthy, silent) = (count(Health::Healthy), count(Health::Unknown));
    if out.is_empty() && healthy > 0 {
        let text = msg::audit_disks_ok(healthy);
        let text = if silent > 0 { msg::audit_disks_some(text, silent) } else { text };
        out.push(Finding::new("disk", Ok, msg::audit_disks(), text));
    } else if out.is_empty() && silent > 0 {
        out.push(
            Finding::new("disk", Unknown, msg::audit_disks_unknown(), msg::audit_disks_unknown_text(silent))
                .act(Action::tab(msg::action_disk(), "hw.disks")),
        );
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
    /// Maximum processor state when plugged in, in %.
    pub max_ac: Option<u32>,
    pub mode: Option<PowerMode>,
    pub on_ac: Option<bool>,
    /// alkaline's Eco Mode is on: the limit is its work.
    pub eco: bool,
    pub base_mhz: Option<u32>,
}

impl PlanState {
    pub fn read(eco: bool) -> Self {
        let guid = power::active().unwrap_or_default();
        Self {
            name: power::list().into_iter().find(|s| s.active).map(|s| s.name).unwrap_or_default(),
            max_ac: power::cpu_cap(&guid).map(|v| v.0),
            mode: power::mode(),
            on_ac: power::status().on_ac,
            eco,
            base_mhz: cpuinfo::base_mhz(),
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
        if p.eco {
            return vec![Finding::new("power.plan", Ok, msg::audit_eco_on(), msg::audit_eco_on_text(m))
                .why(Key::audit_eco_on_why)
                .act(Action::tab(msg::action_eco(), "bench.eco"))];
        }
        let base = match p.base_mhz {
            Some(mhz) => msg::audit_base_clock(num(f64::from(mhz) / 1000.0, 1)),
            None => Key::audit_base_clock_unknown.into(),
        };
        return vec![Finding::new("power.plan", sev, msg::audit_cpu_limited(m), msg::audit_plan_limits(&p.name))
            .why(msg::audit_cpu_limited_why(m, base))
            .act(Action::fix(msg::action_full_cpu(), "power:cpu_max".into()))];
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

/// Only judges the idle temperature with at least 30 s of low load measured, and after the PC cools down.
pub fn temperatures(h: &[Point], notebook: bool) -> Vec<Finding> {
    let tail = &h[h.len().saturating_sub(120)..];
    // Many graphics cards of desktop PCs only turn their fans on at about 60 °C.
    let (cpu_max, gpu_max) = if notebook { (72.0, 68.0) } else { (62.0, 64.0) };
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
        let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
        let (before, now) = v.split_at(v.len() / 2);
        let avg = mean(now);
        // Still falling after a game: the number says nothing about the PC at rest.
        if mean(before) > avg + 1.5 {
            return;
        }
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
/// Error that the PCI Express bus noticed and corrected by itself.
const PCIE_CORRECTED: u32 = 17;
/// Most events read of each kind.
const MOST: usize = 300;

pub fn recent_events() -> Option<Vec<Event>> {
    let read = |sources: &[(&str, &[u32])]| eventlog::query("System", &eventlog::xpath(sources, 30), MOST).ok();
    // Apart, because some PCs record thousands of corrected errors a day and would leave the blue screens out.
    let mut all = read(&[(BUGCHECK, &[1001]), (KERNEL_POWER, &[41])])?;
    all.extend(read(&[(WHEA, &[])])?);
    Some(all)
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
    // From 4 on they are notices.
    let whea: Vec<_> = ev.iter().filter(|e| e.provider == WHEA && (1..=3).contains(&e.level)).collect();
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
        let harmless = !fatal && whea.iter().all(|e| e.id == PCIE_CORRECTED);
        out.push(
            Finding::new(
                "crash.whea",
                match () {
                    _ if fatal => Critical,
                    _ if harmless => Info,
                    _ => Warn,
                },
                if whea.len() < MOST { msg::audit_whea(whea.len()) } else { msg::audit_whea_many(MOST) },
                if harmless { msg::audit_whea_corrected() } else { msg::audit_whea_text() },
            )
            .why(if harmless { Key::audit_whea_corrected_why } else { Key::audit_whea_why })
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
            } else if w >= 20.0 {
                Finding::new(
                    format!("battery.{}", b.name),
                    Ok,
                    msg::audit_battery(num(keep, 0)),
                    msg::audit_battery_used(),
                )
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

/// `failing`: devices with errors and whether a program created them. `None` when Windows didn't list the devices.
///
/// `old`: graphics cards with a newer version in the last query, with the installed one and the available one.
pub fn drivers(failing: Option<&[(String, bool)]>, old: &[(String, String, String)]) -> Vec<Finding> {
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
    let Some(failing) = failing else { return out };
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
    use crate::core::sys::storage::{PcieLink, Smart};
    use crate::core::value::SensorValue;

    #[test]
    fn failing_and_outdated_drivers() {
        let ok = drivers(Some(&[]), &[]);
        assert!(ok.len() == 1 && ok[0].severity == Ok);
        // Windows didn't list any device: nothing to say about them.
        assert!(drivers(None, &[]).is_empty());
        let old = [("RTX 3060".to_string(), "610.47".to_string(), "621.47".to_string())];
        let names = ["A", "B", "C", "D"].map(|n| (n.to_string(), false));
        let f = drivers(Some(&names), &old);
        assert_eq!(f[0].summary, "RTX 3060: 610.47 installed, 621.47 available.");
        assert_eq!(f[0].severity, Info);
        assert_eq!(f[1].title, "4 devices with errors");
        assert_eq!(f[1].summary, "A, B, C, and 1 more");
        let f = drivers(Some(&[("Virtual microphone".into(), true)]), &[]);
        assert_eq!(f[1].title, "1 virtual device with errors");
        assert_eq!((f[0].severity, f[1].severity), (Ok, Info));
    }

    fn dimm(ch: char, speed: u32, conf: u32, part: &str) -> Dimm {
        Dimm {
            size: Some(8 << 30),
            kind: Some("DDR4"),
            channel: Some((0, ch)),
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
        let stick = || dimm('A', 3200, 3200, "");
        let of = |m: Vec<Dimm>| sev(&ram(&sm(m), false), "ram.channel").copied();
        assert_eq!(of(vec![stick(), Dimm::default()]), Some(Warn));
        assert_eq!(of(vec![stick(), stick()]), Some(Warn));
        // Without another slot there is nothing to fix.
        assert_eq!(of(vec![stick()]), None);
        // The second controller of the newer Intel CPUs also calls its channel A.
        assert_eq!(of(vec![stick(), Dimm { channel: Some((1, 'A')), ..stick() }]), None);
        // A virtual machine doesn't say which memory it has.
        assert_eq!(of(vec![Dimm { kind: None, ..stick() }, Dimm::default()]), None);
    }

    #[test]
    fn memory_that_nobody_can_adjust_is_not_a_problem() {
        let chip = |i: u8| Dimm {
            kind: Some("LPDDR5"),
            width: Some(16),
            channel: Some((i / 4, char::from(b'A' + i % 4))),
            ..dimm('A', 6400, 5200, "")
        };
        let f = ram(&sm((0..8).map(chip).collect()), true);
        assert_eq!((f.len(), f[0].severity), (1, Ok));
        assert_eq!(f[0].title, "RAM at 5200 MT/s");
        // Four DDR5 modules rarely reach the speed of the kit.
        let four: Vec<_> =
            ['A', 'A', 'B', 'B'].map(|c| Dimm { kind: Some("DDR5"), ..dimm(c, 4800, 4800, "F5-6000J3038F16G") }).into();
        assert_eq!(sev(&ram(&sm(four[..2].to_vec()), false), "ram.speed"), Some(&Warn));
        assert_eq!(sev(&ram(&sm(four), false), "ram.speed"), Some(&Info));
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
            dynamic_hz: None,
            native: None,
            rates: vec![],
            hdr: None,
        };
        let f = monitors(&[m(60, 165)], false);
        assert_eq!(f[0].severity, Warn);
        assert_eq!(f[0].action.as_ref().unwrap().target, r"display:\\.\DISPLAY1");
        assert_eq!(monitors(&[m(59, 60)], false)[0].severity, Ok);
        // On battery, the laptop itself may have lowered it.
        let f = monitors(&[m(60, 165)], true);
        assert!(f[0].severity == Info && f[0].action.is_some());
        // Windows changes between the two rates by itself, and programs only see the lower one.
        let f = monitors(&[Monitor { dynamic_hz: Some(120), ..m(60, 120) }], false);
        assert_eq!((f[0].severity, &f[0].action), (Ok, &None));
        assert_eq!(f[0].summary, "Windows switches between 60 and 120 Hz by itself.");
    }

    #[test]
    fn lanes_of_the_graphics_card() {
        let sheet = |width| Sheet {
            name: "RTX".into(),
            link: Some(PcieLink { gen: 4, width, max_gen: 4, max_width: 16 }),
            ..Default::default()
        };
        let of = |width, notebook| pcie(&[sheet(width)], notebook)[0].severity;
        assert_eq!((of(16, false), of(8, false), of(4, false)), (Ok, Info, Warn));
        assert_eq!((of(8, true), of(4, true)), (Ok, Ok));
        assert!(pcie(&[Sheet { integrated: true, ..sheet(4) }], false).is_empty());
    }

    #[test]
    fn disk_space() {
        const GB: u64 = 1 << 30;
        let v = |total: u64, free: u64, system| Volume {
            letter: "C:".into(),
            total: total * GB,
            free: free * GB,
            kind: "fixed",
            system,
            ..Default::default()
        };
        let of = |v: Volume| volumes(&[v]).first().map(|f| f.severity);
        assert_eq!(of(v(100, 50, true)), Some(Ok));
        assert_eq!(of(v(100, 8, true)), Some(Warn));
        assert_eq!(of(v(100, 2, true)), Some(Critical));
        assert_eq!(of(v(100, 2, false)), Some(Warn));
        // 5% of a large drive is still a lot of room.
        assert_eq!(of(v(4000, 200, true)), Some(Ok));
        assert_eq!(of(v(4000, 40, true)), Some(Warn));
        // The maker's recovery partition is born full.
        assert_eq!(of(v(15, 1, false)), None);
        assert_eq!(of(v(29, 1, true)), Some(Critical));
    }

    #[test]
    fn drives_without_a_reading_are_not_healthy() {
        let d = |status| DiskReport {
            disk: Default::default(),
            smart: Smart { status, ..Smart::blank(SensorValue::Unsupported) },
        };
        let of = |l: &[Health]| disks(&l.iter().map(|h| d(*h)).collect::<Vec<_>>());
        assert_eq!(of(&[Health::Healthy; 2])[0].summary, "2 healthy drives");
        let f = of(&[Health::Healthy, Health::Unknown]);
        assert_eq!((f.len(), f[0].severity), (1, Ok));
        assert_eq!(f[0].summary, "1 healthy drive. 1 doesn't report its health.");
        let f = of(&[Health::Unknown]);
        assert_eq!((f.len(), f[0].severity), (1, Unknown));
        assert_eq!(of(&[Health::Critical, Health::Unknown])[0].severity, Critical);
        assert!(of(&[]).is_empty());
    }

    fn plan(guid: &str, max: u32, mode: PowerMode) -> PlanState {
        PlanState {
            guid: guid.into(),
            name: "P".into(),
            max_ac: Some(max),
            mode: Some(mode),
            on_ac: Some(true),
            eco: false,
            base_mhz: Some(2304),
        }
    }

    #[test]
    fn power_plan_states() {
        let s = |p: PlanState, nb| power_plan(&p, nb)[0].severity;
        assert_eq!(s(plan(power::POWER_SAVER, 100, PowerMode::Balanced), false), Warn);
        assert_eq!(s(plan(power::BALANCED, 99, PowerMode::Balanced), true), Info);
        assert_eq!(s(plan(power::BALANCED, 100, PowerMode::Efficiency), false), Info);
        assert_eq!(s(plan(power::BALANCED, 100, PowerMode::Balanced), false), Ok);
    }

    #[test]
    fn a_limited_cpu_explains_itself_and_has_a_fix() {
        let f = &power_plan(&plan(power::BALANCED, 99, PowerMode::Balanced), true)[0];
        assert_eq!(f.title, "CPU limited to 99%");
        assert_eq!(f.summary, "Turbo off in the plan \"P\".");
        for part in ["is at 99%", "2.3 GHz", "on purpose", "back to 100%"] {
            assert!(f.impact.has(part), "{part}: {:?}", f.impact);
        }
        let a = f.action.as_ref().unwrap();
        assert_eq!((a.kind, a.target.as_str()), ("fix", "power:cpu_max"));
        // Without the base clock, the sentence still makes sense.
        let p = PlanState { base_mhz: None, ..plan(power::BALANCED, 50, PowerMode::Balanced) };
        assert!(power_plan(&p, false)[0].impact.has("at its base clock or lower"));
    }

    #[test]
    fn eco_mode_is_a_choice_and_not_a_problem() {
        let p = PlanState { eco: true, ..plan(power::BALANCED, 80, PowerMode::Balanced) };
        let f = &power_plan(&p, false)[0];
        assert_eq!((f.severity, f.action.as_ref().unwrap().target.as_str()), (Ok, "bench.eco"));
        assert!(f.title == "Eco Mode is on" && f.summary.has("80%"));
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
    fn a_pc_that_is_still_cooling_down_is_not_judged() {
        let pt = |t: f32| Point { gpu_temp: Some(t), gpu_load: Some(2.0), ..Default::default() };
        // Right after closing a game: 82 °C falling to 58 °C in two minutes.
        let cooling: Vec<_> = (0..120).map(|i| pt(82.0 - i as f32 * 0.2)).collect();
        assert!(temperatures(&cooling, false).is_empty());
        // Small variations of an idle PC don't get in the way.
        let steady: Vec<_> = (0..120).map(|i| pt(if i % 2 == 0 { 71.0 } else { 70.0 })).collect();
        assert_eq!(temperatures(&steady, false)[0].severity, Warn);
        // Many graphics cards stop their fans when idle.
        assert_eq!(temperatures(&vec![pt(61.0); 120], false)[0].severity, Ok);
    }

    fn event(p: &str, level: u8, id: u32, code: &str) -> Event {
        Event {
            provider: p.into(),
            level,
            id,
            ts: now_ms(),
            data: [("BugcheckCode".to_string(), code.to_string())].into(),
            ..Default::default()
        }
    }

    #[test]
    fn crash_events() {
        let e = |p, level, code| event(p, level, 19, code);
        assert_eq!(events(&None)[0].severity, Unknown);
        assert_eq!(events(&Some(vec![]))[0].severity, Ok);
        let f =
            events(&Some(vec![e(BUGCHECK, 2, ""), e(KERNEL_POWER, 1, "159"), e(KERNEL_POWER, 1, "0"), e(WHEA, 3, "")]));
        assert_eq!(sev(&f, "crash.bsod"), Some(&Critical));
        // Event 41 with a code is the same blue screen and doesn't count again.
        assert!(f.iter().any(|x| x.id == "crash.power" && x.title.has("1 ")));
        assert_eq!(sev(&f, "crash.whea"), Some(&Warn));
    }

    #[test]
    fn hardware_errors_by_seriousness() {
        let of = |l: Vec<Event>| events(&Some(l)).remove(0);
        // Notices aren't errors.
        assert_eq!(of(vec![event(WHEA, 4, 5, "")]).id, "crash");
        // The bus noticed and repeated the data by itself.
        let f = of(vec![event(WHEA, 3, PCIE_CORRECTED, ""); 3]);
        assert_eq!((f.severity, f.title.has("3 hardware errors")), (Info, true));
        assert_eq!(of(vec![event(WHEA, 3, PCIE_CORRECTED, ""), event(WHEA, 3, 19, "")]).severity, Warn);
        assert_eq!(of(vec![event(WHEA, 3, PCIE_CORRECTED, ""), event(WHEA, 2, 18, "")]).severity, Critical);
        // The reading stops at a limit: the count says so.
        assert!(of(vec![event(WHEA, 3, PCIE_CORRECTED, ""); MOST]).title.has("or more"));
    }

    #[test]
    fn wear_of_the_battery() {
        let of = |wear| {
            let b = Battery { wear_pct: SensorValue::of(wear), ..Default::default() };
            batteries(&[b]).remove(0)
        };
        assert_eq!((of(5.0).severity, of(45.0).severity, of(70.0).severity), (Ok, Info, Warn));
        assert_eq!(of(5.0).title, "Healthy battery");
        // Not a problem yet, but "healthy" would hide it.
        let f = of(30.0);
        assert_eq!((f.severity, f.title.has("70%")), (Ok, true));
    }
}
