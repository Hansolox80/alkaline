//! What a snapshot stores: facts with a stable identifier, so that two snapshots can be compared line by line.

use crate::core::fmt::Day;
use crate::core::sys::devices::{self, Device};
use crate::core::sys::display::Mode;
use crate::core::sys::power::{self, PowerMode};
use crate::core::sys::tweaks;
use crate::core::Ctx;
use crate::i18n::{msg, Arg, Key, Text};
use crate::modules::{bench, gpu, stress, system};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use windows::Win32::Devices::DeviceAndDriverInstallation::{GUID_DEVCLASS_MEDIA, GUID_DEVCLASS_NET};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Group {
    #[default]
    Hardware,
    Versions,
    Settings,
    Idle,
    Load,
    Scores,
}

/// Which way is better. Power draw and load have none: using less can be good or bad.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Better {
    Lower,
    Higher,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Fact {
    /// The same in every snapshot that measures the same thing in the same way.
    pub id: String,
    pub group: Group,
    /// Subtitle inside the group: which test and with which options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<Text>,
    pub label: Text,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<Text>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub better: Option<Better>,
}

impl Fact {
    pub fn text(group: Group, id: impl Into<String>, label: impl Into<Text>, text: impl Into<Text>) -> Self {
        Self { group, id: id.into(), label: label.into(), text: Some(text.into()), ..Default::default() }
    }
    pub fn value(group: Group, id: impl Into<String>, label: impl Into<Text>, value: f64, unit: &str) -> Self {
        let value = Some((value * 1000.0).round() / 1000.0);
        Self { group, id: id.into(), label: label.into(), value, unit: Some(unit.into()), ..Default::default() }
    }
    fn better(self, b: Better) -> Self {
        Self { better: Some(b), ..self }
    }
    fn section(self, s: &Text) -> Self {
        Self { section: Some(s.clone()), ..self }
    }
}

fn gib(bytes: u64) -> String {
    format!("{} GB", (bytes as f64 / (1u64 << 30) as f64).round())
}

/// 0 and 1 Hz mean "driver default" to Windows.
fn resolution(m: Mode) -> Text {
    if m.hz > 1 {
        msg::fact_mode(m.width, m.height, m.hz)
    } else {
        Text::plain(format!("{}×{}", m.width, m.height))
    }
}

/// "31.0.15 (Mar 9, 2025)"
fn dated(version: &str, date: Option<Day>) -> Text {
    date.map_or_else(|| Text::plain(version), |d| msg::fact_dated(version, d))
}

fn on_off(v: bool) -> Key {
    if v {
        Key::on
    } else {
        Key::off
    }
}

pub fn hardware(ctx: &Arc<Ctx>) -> Vec<Fact> {
    use Group::*;
    let mut out = vec![];
    let Ok(s) = system::info(ctx, ()) else { return out };
    let sheets = gpu::list(ctx, ()).unwrap_or_default();
    let t = &s.cpu.topology;
    out.push(Fact::text(Hardware, "cpu", Key::fact_cpu, msg::fact_cpu_text(&s.cpu.name, t.cores, t.threads)));
    // The dedicated ones come first, so that a card swap shows on the same line.
    let mut gpus: Vec<_> = sheets.iter().collect();
    gpus.sort_by_key(|g| g.integrated);
    for (i, g) in gpus.iter().enumerate() {
        let text = if g.integrated {
            msg::fact_integrated(&g.name)
        } else {
            Text::plain(format!("{} ({})", g.name, gib(g.vram_bytes)))
        };
        out.push(Fact::text(Hardware, format!("gpu.{i}"), Key::fact_gpu, text));
    }
    let m = &s.memory;
    if m.installed > 0 {
        let sticks = s.smbios.memory.iter().filter(|m| m.size.is_some()).count();
        let size =
            [Some(gib(m.installed)), m.kind.map(String::from)].into_iter().flatten().collect::<Vec<_>>().join(" ");
        out.push(Fact::text(Hardware, "ram", Key::sensor_ram, msg::fact_ram(size, sticks)));
    }
    let board = system::board_name(&s.smbios);
    if !board.is_empty() {
        out.push(Fact::text(Hardware, "board", Key::fact_board, board));
    }
    for d in s.disks.iter().filter(|d| !d.removable) {
        out.push(Fact::text(
            Hardware,
            format!("disk.{}", d.index),
            Key::fact_disk,
            Text::plain(format!("{} ({} GB)", d.model, d.size / 1_000_000_000)),
        ));
    }

    out.push(Fact::text(Versions, "windows", Text::plain("Windows"), s.os.label()));
    if let Some(v) = &s.smbios.bios_version {
        let date = s.smbios.bios_date.as_deref().and_then(Day::parse);
        out.push(Fact::text(Versions, "bios", Text::plain("BIOS"), dated(v, date)));
    }
    if let Some(v) = &s.cpu.microcode {
        out.push(Fact::text(Versions, "microcode", Key::fact_microcode, v.clone()));
    }
    for (i, g) in gpus.iter().enumerate() {
        if let Some(v) = g.driver_public.as_ref().or(g.driver_version.as_ref()) {
            out.push(Fact::text(
                Versions,
                format!("gpu.{i}.driver"),
                msg::fact_driver(short_gpu(&g.name)),
                dated(v, g.driver_date_ms.map(Day::of_utc)),
            ));
        }
        if let Some(v) = &g.vbios {
            out.push(Fact::text(Versions, format!("gpu.{i}.vbios"), msg::fact_vbios(short_gpu(&g.name)), v.clone()));
        }
    }
    let class = |c| devices::instance_ids(None, Some(&c), true);
    let devices = [GUID_DEVCLASS_NET, GUID_DEVCLASS_MEDIA].into_iter().flat_map(class);
    out.extend(drivers(devices.filter_map(|id| devices::describe(&id))));

    if let Some(v) = m.configured {
        out.push(Fact::value(Settings, "ram.speed", Key::fact_ram_speed, v as f64, "MT/s").better(Better::Higher));
    }
    if let Some(n) = m.channels {
        let name = match n {
            1 => msg::fact_channel_one(),
            2 => msg::fact_channel_two(),
            n => msg::fact_channels(n),
        };
        out.push(Fact::text(Settings, "ram.channels", Key::fact_ram_channels, name));
    }
    let active = power::active().ok();
    if let Some(p) = power::list().into_iter().find(|p| Some(&p.guid) == active.as_ref()) {
        out.push(Fact::text(Settings, "power.plan", Key::fact_plan, p.name));
    }
    if let Some(p) = power::mode() {
        let name = match p {
            PowerMode::Efficiency => Key::fact_efficiency,
            PowerMode::Balanced => Key::fact_balanced,
            PowerMode::Performance => Key::fact_performance,
        };
        out.push(Fact::text(Settings, "power.mode", Key::fact_power_mode, name));
    }
    if let Some(ac) = power::status().on_ac.filter(|_| power::status().has_battery) {
        out.push(Fact::text(
            Settings,
            "power.source",
            Key::fact_source,
            if ac { Key::fact_outlet } else { Key::kind_battery },
        ));
    }
    // The power plan already came above, with its name.
    for t in tweaks::ALL.into_iter().filter(|t| *t != tweaks::Tweak::PowerPlan) {
        let Ok(now) = t.read() else { continue };
        let value: Text = match now.choice {
            Some(c) if t.choices().len() > 2 => c.name().into(),
            Some(c) => Text::from(if c == tweaks::Choice::On { Key::yes } else { Key::no }),
            None => now.note.unwrap_or_default(),
        };
        let id = serde_json::to_value(t).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
        out.push(Fact::text(Settings, format!("tweak.{id}"), t.title(), value));
    }
    for (i, g) in gpus.iter().enumerate().filter(|(_, g)| !g.integrated) {
        if let Some(v) = g.rebar {
            out.push(Fact::text(Settings, format!("gpu.{i}.rebar"), Text::plain("Resizable BAR"), on_off(v)));
        }
        if let Some(l) = &g.limits {
            out.push(Fact::value(Settings, format!("gpu.{i}.limit"), Key::fact_gpu_limit, l.current_w, "W"));
        }
    }
    if let Some(v) = s.os.hvci {
        out.push(Fact::text(Settings, "hvci", Key::fact_hvci, on_off(v)));
    }
    for (i, m) in s.monitors.iter().enumerate() {
        let c = m.current;
        out.push(Fact::text(Settings, format!("monitor.{i}"), m.name.clone(), resolution(c)));
    }
    out
}

/// "NVIDIA GeForce RTX 3060 Laptop GPU" → "RTX 3060 Laptop"
fn short_gpu(name: &str) -> String {
    let drop = ["NVIDIA", "GeForce", "AMD", "Radeon(TM)", "Intel(R)", "Graphics", "GPU", "(TM)"];
    let v: Vec<&str> = name.split_whitespace().filter(|w| !drop.contains(w)).collect();
    if v.is_empty() {
        name.into()
    } else {
        v.join(" ")
    }
}

/// Two equal devices use the same driver, and the comparison finds each line by its id.
fn drivers(list: impl Iterator<Item = Device>) -> Vec<Fact> {
    let mut out: Vec<Fact> = vec![];
    for f in list.filter_map(|d| driver(&d)) {
        if out.iter().all(|x| x.id != f.id) {
            out.push(f);
        }
    }
    out
}

/// Only devices from makers: Windows' generic ones change together with Windows itself.
fn driver(d: &Device) -> Option<Fact> {
    let bus = d.instance_id.split('\\').next()?;
    if !["PCI", "HDAUDIO", "INTELAUDIO", "USB"].contains(&bus) || d.manufacturer.as_deref() == Some("Microsoft") {
        return None;
    }
    // VEN/DEV identify the model; the rest changes when the device moves to another slot.
    let model: String = d.instance_id.split('\\').nth(1)?.split('&').take(4).collect::<Vec<_>>().join("&");
    Some(Fact::text(
        Group::Versions,
        format!("driver.{bus}.{model}"),
        msg::fact_driver(&d.name),
        d.driver_version.clone()?,
    ))
}

/// Averages of the idle PC.
#[derive(Clone, Debug, Default)]
pub struct Idle {
    seconds: u32,
    samples: Vec<[Option<f64>; 6]>,
    gpu_asleep: u32,
}

const IDLE: [(&str, Key, &str, Option<Better>); 6] = [
    ("cpu.temp", Key::fact_cpu_temp, "°C", Some(Better::Lower)),
    ("gpu.temp", Key::fact_gpu_temp, "°C", Some(Better::Lower)),
    ("cpu.w", Key::fact_cpu_power, "W", None),
    ("gpu.w", Key::fact_gpu_power, "W", None),
    ("cpu.load", Key::fact_cpu_load, "%", None),
    ("ram", Key::fact_ram_used, "GB", None),
];

impl Idle {
    pub fn new(seconds: u32) -> Self {
        Self { seconds, ..Default::default() }
    }
    pub fn push(&mut self, s: &crate::core::telemetry::Snapshot) {
        let g = s.gpu();
        self.gpu_asleep += g.is_some_and(|g| g.asleep) as u32;
        self.samples.push([
            s.cpu.temp.get(),
            g.and_then(|g| g.temp.get()),
            s.cpu.power_w.get(),
            g.and_then(|g| g.power_w.get()),
            s.cpu.load.get(),
            Some(s.ram.used / (1u64 << 30) as f64).filter(|v| *v > 0.0),
        ]);
    }
    pub fn mean(&self, i: usize) -> Option<f64> {
        mean(self.samples.iter().filter_map(|s| s[i]))
    }
    pub fn facts(&self) -> Vec<Fact> {
        let section = msg::fact_average(crate::core::outcome::span(self.seconds as f64));
        let mut out: Vec<Fact> = IDLE
            .iter()
            .enumerate()
            .filter_map(|(i, (id, label, unit, better))| {
                let f = Fact::value(Group::Idle, format!("idle.{id}"), *label, self.mean(i)?, unit).section(&section);
                Some(Fact { better: *better, ..f })
            })
            .collect();
        if self.mean(1).is_none() && self.gpu_asleep > 0 {
            let f = Fact::text(Group::Idle, "idle.gpu.temp", Key::fact_gpu_temp, Key::fact_gpu_asleep);
            out.insert(out.len().min(1), f.section(&section));
        }
        out
    }
}

fn mean(v: impl Iterator<Item = f64>) -> Option<f64> {
    let (n, sum) = v.fold((0u32, 0.0), |(n, s), x| (n + 1, s + x));
    (n > 0).then(|| sum / n as f64)
}

/// Second half of the test: the temperature is already close to its final value.
fn settled(v: &[Option<f32>]) -> Option<f64> {
    mean(v[v.len() / 2..].iter().flatten().map(|x| *x as f64))
}

pub fn load(s: &stress::State, what: (bool, bool), seconds: u32) -> Vec<Fact> {
    use Better::*;
    let (key, name) = match what {
        (true, true) => ("both", vec!["CPU", "GPU"]),
        (true, false) => ("cpu", vec!["CPU"]),
        _ => ("gpu", vec!["GPU"]),
    };
    let name = Arg::List(name.into_iter().map(Text::plain).collect());
    let section = msg::fact_load(name, crate::core::outcome::span(seconds as f64));
    let c = &s.series;
    let p = &s.peak;
    let mut out = vec![];
    let mut add = |on: bool, id: &str, label: Key, v: Option<f64>, unit: &str, better: Option<Better>| {
        if let Some(v) = v.filter(|_| on) {
            let f = Fact::value(Group::Load, format!("load.{key}.{seconds}.{id}"), label, v, unit).section(&section);
            out.push(Fact { better, ..f });
        }
    };
    add(what.0, "cpu.temp", Key::fact_cpu_temp, settled(&c.cpu_temp), "°C", Some(Lower));
    add(what.0, "cpu.peak", Key::fact_cpu_peak, p.cpu_temp, "°C", Some(Lower));
    add(what.0, "cpu.mhz", Key::fact_cpu_clock, settled(&c.cpu_mhz), "MHz", Some(Higher));
    add(what.0, "cpu.w", Key::fact_cpu_power, settled(&c.cpu_w), "W", None);
    add(what.1, "gpu.temp", Key::fact_gpu_temp, settled(&c.gpu_temp), "°C", Some(Lower));
    add(what.1, "gpu.peak", Key::fact_gpu_peak, p.gpu_temp, "°C", Some(Lower));
    add(what.1, "gpu.hotspot", Key::fact_gpu_hotspot, p.gpu_hotspot, "°C", Some(Lower));
    add(what.1, "gpu.mhz", Key::fact_gpu_clock, settled(&c.gpu_mhz), "MHz", Some(Higher));
    add(what.1, "gpu.w", Key::fact_gpu_power, settled(&c.gpu_w), "W", None);
    if let Some(e) = &s.end {
        out.push(
            Fact::text(Group::Load, format!("load.{key}.{seconds}.end"), Key::fact_result, e.title.clone())
                .section(&section),
        );
    }
    out
}

pub fn score(e: &bench::Entry) -> Vec<Fact> {
    let section = Text::join(&[e.id.title().into(), e.config.clone()], " · ");
    let mut out = vec![];
    // In the CPU tests the score is already the first measurement.
    if let Some(v) = e.score.filter(|v| !e.metrics.iter().any(|m| m.value.round() == *v)) {
        out.push(
            Fact::value(Group::Scores, format!("{}|score", e.key), Key::fact_score, v, "pts").better(Better::Higher),
        );
    }
    out.extend(e.metrics.iter().map(|m| {
        let f = Fact::value(Group::Scores, format!("{}|{}", e.key, m.id), m.label.clone(), m.value, &m.unit);
        f.better(if m.lower { Better::Lower } else { Better::Higher })
    }));
    out.into_iter().map(|f| f.section(&section)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::telemetry::Snapshot;
    use crate::core::SensorValue;

    #[test]
    fn idle_uses_the_average_and_ignores_missing_readings() {
        let mut i = Idle::new(30);
        for t in [40.0, 42.0, 44.0] {
            let mut s = Snapshot::default();
            s.cpu.temp = SensorValue::of(t);
            i.push(&s);
        }
        i.push(&Snapshot::default());
        let f = i.facts();
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!((f[0].id.as_str(), f[0].value, f[0].better), ("idle.cpu.temp", Some(42.0), Some(Better::Lower)));
        assert_eq!(f[0].section.as_ref().unwrap(), &"Average of 30 s");
    }

    #[test]
    fn load_uses_the_second_half() {
        let v: Vec<Option<f32>> = [50.0, 60.0, 80.0, 82.0].map(Some).to_vec();
        assert_eq!(settled(&v), Some(81.0));
        assert_eq!(settled(&[]), None);
        assert_eq!(settled(&[None, None]), None);
    }

    #[test]
    fn the_score_does_not_repeat() {
        let e = |score| bench::Entry {
            key: "render|both|15".into(),
            config: "All and one core · 15 s".into(),
            score: Some(score),
            metrics: vec![bench::Metric::new("multi", "Multi-core", 1492.3, "pts")],
            ..Default::default()
        };
        assert_eq!(score(&e(1492.0)).len(), 1);
        let v = score(&e(9000.0));
        assert_eq!(
            v.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(),
            ["render|both|15|score", "render|both|15|multi"]
        );
        assert_eq!(v[0].section.as_ref().unwrap().to_string(), "CPU render · All and one core · 15 s");
    }

    #[test]
    fn short_name_of_the_gpu() {
        assert_eq!(short_gpu("NVIDIA GeForce RTX 3060 Laptop GPU"), "RTX 3060 Laptop");
        assert_eq!(short_gpu("Intel(R) UHD Graphics"), "UHD");
        assert_eq!(short_gpu("NVIDIA GPU"), "NVIDIA GPU");
    }

    fn d(id: &str, maker: &str) -> Device {
        Device {
            instance_id: id.into(),
            name: "Board".into(),
            class: String::new(),
            manufacturer: Some(maker.into()),
            present: true,
            problem: 0,
            driver_version: Some("1.2".into()),
            driver_date_ms: None,
            last_arrival_ms: None,
        }
    }

    #[test]
    fn two_equal_devices_are_one_line() {
        let two = [r"PCI\VEN_8086&DEV_1533\1", r"PCI\VEN_8086&DEV_1533\2", r"PCI\VEN_8086&DEV_15F3\3"];
        let ids: Vec<String> = drivers(two.iter().map(|id| d(id, "Intel"))).into_iter().map(|f| f.id).collect();
        assert_eq!(ids, ["driver.PCI.VEN_8086&DEV_1533", "driver.PCI.VEN_8086&DEV_15F3"]);
    }

    #[test]
    fn a_generic_driver_stays_out() {
        let f = driver(&d(r"PCI\VEN_8086&DEV_2725&SUBSYS_0024&REV_1A\4&1a", "Intel")).unwrap();
        assert_eq!(f.id, "driver.PCI.VEN_8086&DEV_2725&SUBSYS_0024&REV_1A");
        assert!(driver(&d(r"ROOT\KDNIC\0000", "Microsoft")).is_none());
        assert!(driver(&d(r"PCI\VEN_1&DEV_2\3", "Microsoft")).is_none());
    }
}
