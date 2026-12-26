//! What leaves this PC: the complete reading for the phone and the compact line for a display.

use crate::core::branding::{brand, APP_NAME};
use crate::core::fmt::num;
use crate::core::providers::cpu::CpuLive;
use crate::core::sys::storage::Health;
use crate::core::telemetry::{AiLive, Fps, Io, Point, Snapshot};
use crate::core::{fps, Ctx, SensorValue};
use crate::i18n::{msg, Text};
use crate::modules::disks::{self, Disks};
use crate::modules::system;
use parking_lot::{Condvar, Mutex};
use serde::Serialize;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Hands each new reading to whoever is waiting.
#[derive(Default)]
pub struct Feed {
    last: Mutex<(u64, Arc<Snapshot>)>,
    ready: Condvar,
}

impl Feed {
    /// Waits for a reading newer than `seen`. `None` = the time ran out.
    pub fn next(&self, seen: &mut u64, wait: Duration) -> Option<Arc<Snapshot>> {
        let mut g = self.last.lock();
        if g.0 == *seen {
            self.ready.wait_for(&mut g, wait);
        }
        (g.0 != *seen).then(|| {
            *seen = g.0;
            g.1.clone()
        })
    }

    fn push(&self, s: &Arc<Snapshot>) {
        let mut g = self.last.lock();
        *g = (g.0 + 1, s.clone());
        self.ready.notify_all();
    }
}

/// The telemetry subscription happens on first use.
pub fn feed(ctx: &Ctx) -> &'static Feed {
    static FEED: OnceLock<Feed> = OnceLock::new();
    static SUBSCRIBED: OnceLock<()> = OnceLock::new();
    let f = FEED.get_or_init(Feed::default);
    SUBSCRIBED.get_or_init(|| ctx.hub.subscribe(|s| FEED.get().into_iter().for_each(|f| f.push(s))));
    f
}

/// Keeps the FPS meter on while someone follows from outside. Without Admin it doesn't exist.
pub fn keep_fps(ctx: &Ctx) {
    static FAILED: Mutex<Option<Instant>> = Mutex::new(None);
    if !ctx.elevated || FAILED.lock().is_some_and(|t| t.elapsed() < Duration::from_secs(20)) {
        return;
    }
    let failed = fps::watch(&ctx.hub).is_err();
    *FAILED.lock() = failed.then(Instant::now);
}

fn short(v: &SensorValue) -> Option<f64> {
    v.get().map(|v| (v * 10.0).round() / 10.0)
}

fn why(v: &SensorValue) -> Option<Text> {
    match v {
        SensorValue::Available(_) => None,
        SensorValue::RequiresAdmin => Some(msg::remote_needs_admin()),
        SensorValue::Unsupported => Some(msg::remote_unsupported()),
        SensorValue::Unavailable(r) => Some(r.clone()),
    }
}

/// What the clock of the CPU is up against.
#[derive(Debug, PartialEq, Serialize)]
struct Held {
    on: bool,
    text: Text,
}

/// The same answer as the card of the Overview. Without access to the registers, Windows still tells when it limits the
/// maximum frequency.
fn held(c: &CpuLive) -> Option<Held> {
    if c.limits_known {
        let names: Vec<Text> = c.limits.iter().map(|l| l.name().into()).collect();
        let text = if names.is_empty() { msg::remote_held_none() } else { Text::join(&names, ", ") };
        return Some(Held { on: !names.is_empty(), text });
    }
    let p = c.perf_limit.get()?;
    let on = p < 100.0;
    let text = if on { msg::remote_held_windows(num(p, 0)) } else { msg::remote_held_windows_none() };
    Some(Held { on, text })
}

/// CPU or GPU. A missing reading goes as `null`, with the reason for the temperature in `why`.
#[derive(Serialize)]
struct Chip {
    load: Option<f64>,
    temp: Option<f64>,
    clock: Option<f64>,
    power: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<Text>,
}

#[derive(Serialize)]
struct Cpu {
    #[serde(flatten)]
    chip: Chip,
    held: Option<Held>,
}

#[derive(Serialize)]
struct Gpu {
    #[serde(flatten)]
    chip: Chip,
    hotspot: Option<f64>,
    /// Bytes in use and total.
    vram: Option<[f64; 2]>,
    /// Turned off by Windows to save power: there is nothing to read.
    asleep: bool,
}

/// Draw of the whole PC. An estimate, except on battery.
#[derive(Serialize)]
struct Energy<'a> {
    watts: Option<f64>,
    /// Per hour, in the currency of the app.
    cost: Option<f64>,
    measured: bool,
    /// Parts without a reading: the real value is higher.
    missing: &'a [&'static str],
}

/// A reading for the phone.
#[derive(Serialize)]
pub struct Live<'a> {
    t: u64,
    cpu: Cpu,
    gpu: Option<Gpu>,
    /// Bytes in use, total and promised to the programs.
    ram: [Option<f64>; 3],
    /// Bytes per second: received and sent.
    net: [Option<f64>; 2],
    /// Bytes per second read and written, and % of the time busy.
    disk: [Option<f64>; 3],
    energy: Energy<'a>,
    fps: Option<&'a Fps>,
    /// The AI server of alkaline, while it has a model open.
    ai: Option<&'a AiLive>,
    battery: Option<u8>,
    plugged: Option<bool>,
}

fn flow(io: &Io) -> [Option<f64>; 2] {
    [&io.down, &io.up].map(|v| v.get().map(f64::round))
}

impl<'a> Live<'a> {
    pub fn of(s: &'a Snapshot) -> Self {
        let [read, write] = flow(&s.disk);
        let known = |v: f64| (v > 0.0).then_some(v);
        Self {
            t: s.ts,
            cpu: Cpu {
                chip: Chip {
                    load: short(&s.cpu.load),
                    temp: short(&s.cpu.temp),
                    clock: short(&s.cpu.clock_mhz),
                    power: short(&s.cpu.power_w),
                    why: why(&s.cpu.temp),
                },
                held: held(&s.cpu),
            },
            gpu: s.gpu().map(|g| Gpu {
                chip: Chip {
                    load: short(&g.load),
                    temp: short(&g.temp),
                    clock: short(&g.core_mhz),
                    power: short(&g.power_w),
                    why: why(&g.temp).filter(|_| !g.asleep),
                },
                hotspot: short(&g.hotspot),
                vram: g.vram_used.get().zip(g.vram_total.get().and_then(known)).map(|(used, total)| [used, total]),
                asleep: g.asleep,
            }),
            ram: [known(s.ram.total).map(|_| s.ram.used), known(s.ram.total), s.ram.committed],
            net: flow(&s.net),
            disk: [read, write, short(&s.disk_active)],
            energy: Energy {
                watts: short(&s.power.draw_w),
                cost: s.power.cost_hour.get(),
                measured: s.power.source == "battery",
                missing: &s.power.missing,
            },
            fps: s.fps.as_ref(),
            ai: s.ai.as_ref(),
            battery: s.battery_percent,
            plugged: s.on_ac,
        }
    }
}

/// What the page shows and doesn't change at each reading.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Who {
    pc: String,
    /// Without the name, that the page already writes beside it.
    version: &'static str,
    cpu: String,
    cores: Option<Text>,
    gpu: Option<String>,
    ram: Option<String>,
}

impl Who {
    pub fn of(s: &Snapshot) -> Self {
        let (bios, cpu) = system::static_info();
        Self {
            pc: std::env::var("COMPUTERNAME").unwrap_or_default(),
            version: brand().display.trim_start_matches(APP_NAME).trim_start(),
            cpu: cpu.name.clone(),
            cores: (cpu.topology.cores > 0).then(|| msg::remote_cores(cpu.topology.cores)),
            gpu: s.gpu().map(|g| g.name.clone()),
            ram: bios.ram_kit(),
        }
    }
}

/// The drive that Windows starts from, or the first one.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Drive {
    name: String,
    size: u64,
    health: Health,
    /// % of life left, when the drive reports it.
    life: Option<f64>,
    temp: Option<f64>,
    letter: Option<String>,
    /// Bytes.
    free: Option<u64>,
    total: Option<u64>,
}

impl Drive {
    fn of(d: &Disks) -> Option<Self> {
        let main = d.disks.iter().find(|d| d.disk.system).or(d.disks.first())?;
        let volume = d.volumes.iter().find(|v| v.system).or(d.volumes.first()).filter(|v| v.total > 0);
        Some(Self {
            name: main.disk.model.clone(),
            size: main.disk.size,
            health: main.smart.status,
            life: short(&main.smart.life_pct),
            temp: short(&main.smart.temp),
            letter: volume.map(|v| v.letter.clone()),
            free: volume.map(|v| v.free),
            total: volume.map(|v| v.total),
        })
    }
}

/// Health of the main drive. A slow drive would hold the readings back, so it's read apart: once a minute and only while
/// someone follows.
pub fn drive(ctx: &Arc<Ctx>) -> Option<Drive> {
    static LAST: Mutex<Option<Drive>> = Mutex::new(None);
    static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
    let mut asked = ASKED.lock();
    if asked.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
        *asked = Some(Instant::now());
        let ctx = ctx.clone();
        let read = move || *LAST.lock() = disks::list(&ctx, disks::Args::default()).ok().as_ref().and_then(Drive::of);
        let _ = std::thread::Builder::new().name("remote-drive".into()).spawn(read);
    }
    LAST.lock().clone()
}

/// The last minutes, so that the chart starts out filled in: moment, CPU, GPU and hotspot of the GPU.
pub fn past(points: &[Point]) -> Vec<(u64, [Option<i32>; 3])> {
    let whole = |v: Option<f32>| v.map(|v| v.round() as i32);
    points.iter().map(|p| (p.ts, [p.cpu_temp, p.gpu_temp, p.gpu_hotspot].map(whole))).collect()
}

/// One line per second for a microcontroller display: short keys, whole numbers, ASCII only. No reading = `null`.
#[derive(Serialize)]
struct Line {
    /// CPU: load in % and temperature in °C.
    c: Option<i64>,
    ct: Option<i64>,
    /// GPU: load in % and temperature in °C.
    g: Option<i64>,
    gt: Option<i64>,
    /// RAM and video memory in use, in %.
    r: Option<i64>,
    v: Option<i64>,
    /// Network in KB/s: receiving and sending.
    d: Option<i64>,
    u: Option<i64>,
    /// FPS of the open game.
    f: Option<i64>,
}

pub fn line(s: &Snapshot) -> String {
    let int = |v: &SensorValue| v.get().map(|v| v.round() as i64);
    let kb = |v: &SensorValue| v.get().map(|v| (v / 1000.0).round() as i64);
    let part = |used: f64, total: f64| (total > 0.0).then(|| (used / total * 100.0).round() as i64);
    let g = s.gpu();
    let l = Line {
        c: int(&s.cpu.load),
        ct: int(&s.cpu.temp),
        g: g.and_then(|g| int(&g.load)),
        gt: g.and_then(|g| int(&g.temp)),
        r: part(s.ram.used, s.ram.total),
        v: g.and_then(|g| part(g.vram_used.get()?, g.vram_total.get()?)),
        d: kb(&s.net.down),
        u: kb(&s.net.up),
        f: s.fps.as_ref().map(|f| f.fps.round() as i64),
    };
    serde_json::to_string(&l).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::providers::gpu::GpuLive;
    use crate::core::providers::Limit;
    use crate::core::sys::storage::{PhysicalDisk, Smart, Volume};
    use crate::modules::disks::DiskReport;
    use serde_json::{json, Value};
    use std::collections::BTreeSet;

    fn snap() -> Snapshot {
        let mut s = Snapshot::default();
        s.cpu.load = SensorValue::of(12.34);
        s.cpu.temp = SensorValue::RequiresAdmin;
        s.ram = crate::core::telemetry::Ram { used: 10.0, total: 16.0, load: 62.5, ..Default::default() };
        s.net.down = SensorValue::of(1_234_567.0);
        s.net.up = SensorValue::of(400.0);
        s.gpus.push(GpuLive {
            load: SensorValue::of(97.6),
            temp: SensorValue::of(71.0),
            vram_used: SensorValue::of(3.0),
            vram_total: SensorValue::of(6.0),
            ..GpuLive::for_test()
        });
        s
    }

    #[test]
    fn line_for_the_display() {
        let l = line(&snap());
        assert_eq!(l, r#"{"c":12,"ct":null,"g":98,"gt":71,"r":63,"v":50,"d":1235,"u":0,"f":null}"#);
        assert!(l.is_ascii());
        // Everything at its maximum still fits in an Arduino's usual 128-byte buffer.
        let mut s = snap();
        s.cpu.temp = SensorValue::of(100.0);
        s.net.up = SensorValue::of(1.25e9);
        s.net.down = SensorValue::of(1.25e9);
        s.fps = Some(Fps { process: "x".into(), pid: 1, fps: 1000.0, frametime_ms: 1.0, low1: None, low01: None });
        assert!(line(&s).len() < 100, "{}", line(&s));
    }

    #[test]
    fn the_reading_for_the_phone_says_why_something_is_missing() {
        let mut s = snap();
        let j = serde_json::to_value(Live::of(&s)).unwrap();
        assert_eq!(j["cpu"]["load"], 12.3);
        assert!(j["cpu"]["temp"].is_null());
        assert!(j["cpu"]["why"].as_str().unwrap().contains("Full Mode"));
        assert!(j["gpu"].get("why").is_none());
        assert_eq!(j["gpu"]["vram"], json!([3.0, 6.0]));
        assert_eq!(j["ram"], json!([10.0, 16.0, null]));
        assert_eq!(j["energy"], json!({ "watts": null, "cost": null, "measured": false, "missing": [] }));
        assert!(j["ai"].is_null() && j["fps"].is_null());

        // A card that is asleep has no reading, and that isn't a failure.
        (s.gpus[0].asleep, s.gpus[0].temp) = (true, SensorValue::Unsupported);
        let j = serde_json::to_value(Live::of(&s)).unwrap();
        assert!(j["gpu"]["asleep"] == true && j["gpu"].get("why").is_none());
    }

    fn disk(model: &str, system: bool) -> DiskReport {
        DiskReport {
            disk: PhysicalDisk { model: model.into(), size: 512, system, ..Default::default() },
            smart: Smart {
                status: Health::Healthy,
                life_pct: SensorValue::of(97.0),
                ..Smart::blank(SensorValue::Unsupported)
            },
        }
    }

    /// Names of everything in a message, at any depth.
    fn names(v: &Value, to: &mut BTreeSet<String>) {
        match v {
            Value::Object(o) => o.iter().for_each(|(k, v)| {
                to.insert(k.clone());
                names(v, to);
            }),
            Value::Array(a) => a.iter().for_each(|v| names(v, to)),
            _ => {}
        }
    }

    /// A reading renamed here would only disappear from the phone, without an error anywhere.
    #[test]
    fn the_page_knows_every_reading_by_its_name() {
        let mut s = snap();
        s.fps = Some(Fps { process: "x".into(), pid: 1, fps: 60.0, frametime_ms: 16.7, low1: None, low01: None });
        s.ai = Some(AiLive::default());
        let messages = [
            serde_json::to_value(Live::of(&s)).unwrap(),
            serde_json::to_value(Who::default()).unwrap(),
            serde_json::to_value(Drive::of(&Disks { disks: vec![disk("A", true)], volumes: vec![] })).unwrap(),
        ];
        let mut sent = BTreeSet::new();
        messages.iter().for_each(|m| names(m, &mut sent));
        assert!(sent.len() > 45, "{sent:?}");
        let page: BTreeSet<&str> = include_str!("page.html").split(|c: char| !c.is_ascii_alphanumeric()).collect();
        // The number of the process only matters on the PC.
        let lost: Vec<_> = sent.iter().filter(|n| !page.contains(n.as_str()) && *n != "pid").collect();
        assert!(lost.is_empty(), "{lost:?}");
    }

    #[test]
    fn the_phone_knows_what_holds_the_cpu_back() {
        let mut c = CpuLive::default();
        assert_eq!(held(&c), None, "nobody can tell");
        let of = |c: &CpuLive| held(c).map(|h| (h.on, h.text.to_string())).unwrap();
        c.perf_limit = SensorValue::of(100.0);
        assert_eq!(of(&c), (false, "None from Windows".into()));
        c.perf_limit = SensorValue::of(71.6);
        assert_eq!(of(&c), (true, "limited to 72% by Windows".into()));
        // The registers of the CPU say more than Windows.
        c.limits_known = true;
        assert_eq!(of(&c), (false, "None".into()));
        c.limits = vec![Limit::Thermal, Limit::Power];
        assert_eq!(of(&c), (true, "temperature, power limit".into()));
    }

    #[test]
    fn the_card_of_the_drive_is_the_one_of_windows() {
        let volume =
            |letter: &str, system| Volume { letter: letter.into(), total: 100, free: 25, system, ..Default::default() };
        let mut d = Disks {
            disks: vec![disk("A", false), disk("B", true)],
            volumes: vec![volume("D:", false), volume("C:", true)],
        };
        let j = serde_json::to_value(Drive::of(&d)).unwrap();
        assert_eq!(
            (&j["name"], &j["letter"], &j["health"], &j["life"]),
            (&json!("B"), &json!("C:"), &json!("healthy"), &json!(97.0))
        );
        assert!(j["temp"].is_null());
        d.disks.pop();
        d.volumes.clear();
        let j = serde_json::to_value(Drive::of(&d)).unwrap();
        assert!(j["name"] == "A" && j["letter"].is_null() && j["total"].is_null());
        d.disks.clear();
        assert_eq!(Drive::of(&d), None);
    }

    #[test]
    fn the_chart_of_the_phone_starts_with_the_last_minutes() {
        let p = Point { ts: 5, cpu_temp: Some(65.6), gpu_hotspot: Some(71.2), ..Default::default() };
        assert_eq!(serde_json::to_value(past(&[p])).unwrap(), json!([[5, [66, null, 71]]]));
    }

    #[test]
    fn each_reading_arrives_once() {
        let f = Feed::default();
        let mut seen = 0;
        assert!(f.next(&mut seen, Duration::from_millis(5)).is_none());
        f.push(&Arc::new(snap()));
        assert!(f.next(&mut seen, Duration::ZERO).is_some());
        assert!(f.next(&mut seen, Duration::from_millis(5)).is_none());
    }
}
