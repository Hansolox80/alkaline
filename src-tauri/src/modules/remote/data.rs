//! What leaves this PC: the complete reading for the phone and the compact line for a display.

use crate::core::telemetry::{Fps, Io, Snapshot};
use crate::core::{fps, Ctx, SensorValue};
use crate::i18n::{msg, Text};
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

/// A reading for the phone.
#[derive(Serialize)]
pub struct Live<'a> {
    t: u64,
    cpu: Chip,
    gpu: Option<Chip>,
    /// Bytes in use and total.
    ram: [f64; 2],
    vram: Option<[f64; 2]>,
    /// Bytes per second: received and sent.
    net: [Option<f64>; 2],
    /// Bytes per second read and written, and % of the time busy.
    disk: [Option<f64>; 3],
    fps: Option<&'a Fps>,
    battery: Option<u8>,
    plugged: Option<bool>,
}

fn flow(io: &Io) -> [Option<f64>; 2] {
    [&io.down, &io.up].map(|v| v.get().map(f64::round))
}

impl<'a> Live<'a> {
    pub fn of(s: &'a Snapshot) -> Self {
        let g = s.gpu();
        let vram = g.and_then(|g| Some([g.vram_used.get()?, g.vram_total.get()?])).filter(|v| v[1] > 0.0);
        let [read, write] = flow(&s.disk);
        Self {
            t: s.ts,
            cpu: Chip {
                load: short(&s.cpu.load),
                temp: short(&s.cpu.temp),
                clock: short(&s.cpu.clock_mhz),
                power: short(&s.cpu.power_w),
                why: why(&s.cpu.temp),
            },
            gpu: g.map(|g| Chip {
                load: short(&g.load),
                temp: short(&g.temp),
                clock: short(&g.core_mhz),
                power: short(&g.power_w),
                why: why(&g.temp),
            }),
            ram: [s.ram.used, s.ram.total],
            vram,
            net: flow(&s.net),
            disk: [read, write, short(&s.disk_active)],
            fps: s.fps.as_ref(),
            battery: s.battery_percent,
            plugged: s.on_ac,
        }
    }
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
        let s = snap();
        let j = serde_json::to_value(Live::of(&s)).unwrap();
        assert_eq!(j["cpu"]["load"], 12.3);
        assert!(j["cpu"]["temp"].is_null());
        assert!(j["cpu"]["why"].as_str().unwrap().contains("Full Mode"));
        assert!(j["gpu"].get("why").is_none());
        assert_eq!(j["vram"], serde_json::json!([3.0, 6.0]));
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
