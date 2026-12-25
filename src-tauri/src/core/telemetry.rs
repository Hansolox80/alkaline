//! The single telemetry loop. Every consumer (interface, Black Box, overlay, remote dashboard...) reads from here.

use super::config::Config;
use super::pdh::{Counter, Query};
use super::providers::battery::{self, Battery};
use super::providers::cpu::{CpuLive, CpuSampler};
use super::providers::gpu::{GpuHub, GpuLive};
use super::providers::net::{self, Rate};
use super::providers::sidecar::Sidecar;
use super::providers::vendor::Vendor;
use super::providers::{HardwareSensorProvider, Kind, ProviderState, ProviderStatus, Reading};
use super::sys::power;
use super::value::{SensorValue, WARMING_UP};
use super::win::{self, now_ms};
use super::wmi::Wmi;
use crate::i18n::{msg, Text};
use parking_lot::{Mutex, MutexGuard, RwLock};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const HISTORY: usize = 900;
const SENSOR_HISTORY: usize = 300;
const GB: f64 = 1_073_741_824.0;
const MIN_INTERVAL: u64 = 500;
const STEADY_INTERVAL: u64 = 1000;

/// Everything in bytes, except `load`, in %.
#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Ram {
    pub used: f64,
    pub total: f64,
    pub load: f64,
    /// Memory promised to the open programs, which may be in RAM or in the page file. `null` = Windows didn't say.
    pub committed: Option<f64>,
    pub commit_limit: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Io {
    /// Bytes/s received or read.
    pub down: SensorValue,
    /// Bytes/s sent or written.
    pub up: SensorValue,
}

impl Default for Io {
    fn default() -> Self {
        let w = SensorValue::unavailable(WARMING_UP);
        Self { down: w.clone(), up: w }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Power {
    /// Sum of what has a sensor: CPU and dedicated GPUs. On battery, it's the measured discharge.
    pub measured_w: SensorValue,
    /// `battery` (measurement of the whole PC) or `components` (sum + base value).
    pub source: &'static str,
    /// Draw at the wall, already counting the rest of the PC and the efficiency of the power supply.
    pub wall_w: SensorValue,
    /// Components without a power reading on this PC.
    pub missing: Vec<&'static str>,
    pub cost_hour: SensorValue,
    pub cost_month: SensorValue,
}

impl Default for Power {
    fn default() -> Self {
        let w = SensorValue::unavailable(WARMING_UP);
        Self {
            measured_w: w.clone(),
            source: "components",
            wall_w: w.clone(),
            missing: vec![],
            cost_hour: w.clone(),
            cost_month: w,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fps {
    pub process: String,
    pub pid: u32,
    pub fps: f64,
    pub frametime_ms: f64,
    pub low1: Option<f64>,
    pub low01: Option<f64>,
}

/// The managed AI server, while it's on.
#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AiLive {
    pub model: String,
    /// It's answering someone.
    pub active: bool,
    /// Tokens per second of the current answer or of the last one.
    pub speed: Option<f64>,
    /// Bytes on the card.
    pub vram: Option<f64>,
    /// Tokens of the conversation, and how many fit.
    pub used: u32,
    pub context: u32,
    /// A temperature is above the limit of the person.
    pub hot: bool,
    /// Part of the model doesn't fit on the card.
    pub spilled: bool,
}

#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub ts: u64,
    pub cpu: CpuLive,
    pub gpus: Vec<GpuLive>,
    pub primary_gpu: usize,
    pub ram: Ram,
    pub net: Io,
    pub disk: Io,
    pub disk_active: SensorValue,
    pub power: Power,
    pub battery_percent: Option<u8>,
    pub on_ac: Option<bool>,
    pub fps: Option<Fps>,
    pub ai: Option<AiLive>,
}

impl Snapshot {
    pub fn gpu(&self) -> Option<&GpuLive> {
        self.gpus.get(self.primary_gpu)
    }
}

/// Compact point of the history used in the main charts.
#[derive(Clone, Copy, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub ts: u64,
    pub cpu_temp: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub gpu_hotspot: Option<f32>,
    pub cpu_load: Option<f32>,
    pub gpu_load: Option<f32>,
    pub ram_load: f32,
    pub wall_w: Option<f32>,
}

impl Point {
    fn of(s: &Snapshot) -> Self {
        let f = |v: &SensorValue| v.get().map(|x| x as f32);
        let g = s.gpu();
        Self {
            ts: s.ts,
            cpu_temp: f(&s.cpu.temp),
            gpu_temp: g.and_then(|g| f(&g.temp)),
            gpu_hotspot: g.and_then(|g| f(&g.hotspot)),
            cpu_load: f(&s.cpu.load),
            gpu_load: g.and_then(|g| f(&g.load)),
            ram_load: s.ram.load as f32,
            wall_w: f(&s.power.wall_w),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct SensorRow {
    #[serde(flatten)]
    pub reading: Reading,
    pub unit: &'static str,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

#[derive(Default)]
struct Track {
    min: f64,
    max: f64,
    hist: VecDeque<f32>,
}

/// Lowest, highest and short history of each sensor since the app opened (or since the last reset).
#[derive(Default)]
pub struct SensorTable {
    rows: Vec<Reading>,
    tracks: HashMap<String, Track>,
}

impl SensorTable {
    fn update(&mut self, rows: Vec<Reading>) {
        for r in &rows {
            let v = r.value.get();
            match self.tracks.get_mut(&r.id) {
                Some(t) => {
                    if let Some(v) = v {
                        t.min = t.min.min(v);
                        t.max = t.max.max(v);
                    }
                    if t.hist.len() == SENSOR_HISTORY {
                        t.hist.pop_front();
                    }
                    t.hist.push_back(v.map(|x| x as f32).unwrap_or(f32::NAN));
                }
                None => {
                    if let Some(v) = v {
                        self.tracks.insert(r.id.clone(), Track { min: v, max: v, hist: VecDeque::from([v as f32]) });
                    }
                }
            }
        }
        self.rows = rows;
    }

    pub fn list(&self) -> Vec<SensorRow> {
        self.rows
            .iter()
            .map(|r| {
                let t = self.tracks.get(&r.id);
                SensorRow { unit: r.kind.unit(), min: t.map(|t| t.min), max: t.map(|t| t.max), reading: r.clone() }
            })
            .collect()
    }

    /// Current reading of a sensor.
    pub fn value(&self, id: &str) -> Option<f64> {
        self.rows.iter().find(|r| r.id == id).and_then(|r| r.value.get())
    }

    pub fn of_kind(&self, kind: Kind) -> Vec<Reading> {
        self.rows.iter().filter(|r| r.kind == kind).cloned().collect()
    }

    pub fn reset(&mut self) {
        self.tracks.clear();
    }

    pub fn history(&self, id: &str) -> Vec<Option<f32>> {
        self.tracks.get(id).map(|t| t.hist.iter().map(|v| v.is_finite().then_some(*v)).collect()).unwrap_or_default()
    }
}

type Subscriber = Box<dyn Fn(&Arc<Snapshot>) + Send + Sync>;

pub struct Hub {
    latest: RwLock<Arc<Snapshot>>,
    history: Mutex<VecDeque<Point>>,
    pub table: Mutex<SensorTable>,
    pub gpus: Mutex<GpuHub>,
    pub sidecar: Mutex<Sidecar>,
    pub vendor: Mutex<Vendor>,
    batteries: RwLock<Vec<Battery>>,
    /// Filled in by the frame tracker while it is active.
    pub fps: RwLock<Option<Fps>>,
    /// Filled in by the AI server while it is on.
    pub ai: RwLock<Option<AiLive>>,
    subscribers: RwLock<Vec<Subscriber>>,
    interval_ms: AtomicU64,
    /// How many tests are asking for readings at the fastest pace right now.
    fast: AtomicUsize,
    /// How many controls need one reading per second, even if the person chose a slow pace.
    steady: AtomicUsize,
    stop: AtomicBool,
    running: AtomicBool,
}

impl Hub {
    pub fn new(wmi: Arc<Wmi>, cfg: &Config, elevated: bool) -> Self {
        let mut gpus = GpuHub::new();
        gpus.wake_dgpu = cfg.wake_dgpu;
        Self {
            latest: RwLock::default(),
            history: Mutex::default(),
            table: Mutex::default(),
            gpus: Mutex::new(gpus),
            sidecar: Mutex::new(Sidecar::start(elevated)),
            vendor: Mutex::new(Vendor::start(wmi, elevated)),
            batteries: RwLock::default(),
            fps: RwLock::default(),
            ai: RwLock::default(),
            subscribers: RwLock::default(),
            interval_ms: AtomicU64::new(cfg.interval_ms),
            fast: AtomicUsize::new(0),
            steady: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            running: AtomicBool::new(false),
        }
    }

    /// The graphics cards with the library of their maker, if they are awake.
    pub fn cards(&self) -> MutexGuard<'_, GpuHub> {
        let mut g = self.gpus.lock();
        g.load();
        g
    }

    pub fn latest(&self) -> Arc<Snapshot> {
        self.latest.read().clone()
    }

    pub fn history(&self) -> Vec<Point> {
        self.history.lock().iter().copied().collect()
    }

    pub fn batteries(&self) -> Vec<Battery> {
        self.batteries.read().clone()
    }

    /// Registers a consumer. The callback runs on the telemetry thread and has to be quick.
    pub fn subscribe(&self, f: impl Fn(&Arc<Snapshot>) + Send + Sync + 'static) {
        self.subscribers.write().push(Box::new(f));
    }

    pub fn set_interval(&self, ms: u64) {
        self.interval_ms.store(ms.clamp(MIN_INTERVAL, 10_000), Ordering::Relaxed);
        self.apply_interval();
    }

    fn interval(&self) -> u64 {
        if self.fast.load(Ordering::Relaxed) > 0 {
            return MIN_INTERVAL;
        }
        let ms = self.interval_ms.load(Ordering::Relaxed);
        if self.steady.load(Ordering::Relaxed) > 0 {
            ms.min(STEADY_INTERVAL)
        } else {
            ms
        }
    }

    fn apply_interval(&self) {
        let ms = self.interval();
        self.sidecar.lock().set_interval(ms);
        self.vendor.lock().set_interval(ms * 2);
    }

    /// Starts the deep sensors again, after what they need was installed. Only in Full Mode, and never over a working one.
    pub fn reload_sidecar(&self) {
        {
            let mut s = self.sidecar.lock();
            if s.state() == ProviderState::Active {
                return;
            }
            *s = Sidecar::start(true);
        }
        self.apply_interval();
    }

    /// Reads at the fastest pace while the returned value exists. A thermal cutoff can't wait 10 s for a reading.
    pub fn fast(self: &Arc<Self>) -> Fast {
        self.fast.fetch_add(1, Ordering::Relaxed);
        self.apply_interval();
        Fast(self.clone())
    }

    /// Guarantees one reading per second while the returned value exists.
    pub fn steady(self: &Arc<Self>) -> Steady {
        self.steady.fetch_add(1, Ordering::Relaxed);
        self.apply_interval();
        Steady(self.clone())
    }

    pub fn statuses(&self) -> Vec<ProviderStatus> {
        let mut v = vec![ProviderStatus {
            id: "windows",
            name: msg::provider_windows(),
            state: ProviderState::Active,
            detail: msg::provider_windows_detail(),
        }];
        v.extend(self.cards().statuses());
        v.push(self.vendor.lock().status());
        v.push(self.sidecar.lock().status());
        v
    }

    pub fn start(self: &Arc<Self>, config: impl Fn() -> Config + Send + 'static) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let hub = self.clone();
        std::thread::Builder::new()
            .name("telemetry".into())
            .spawn(move || {
                let mut s = Sampler::new();
                let mut next = Instant::now();
                while !hub.stop.load(Ordering::Relaxed) {
                    // A failure in one source can't silence all the others or blind the thermal cutoffs.
                    let done = catch_unwind(AssertUnwindSafe(|| {
                        let snap = Arc::new(s.tick(&hub, &config()));
                        *hub.latest.write() = snap.clone();
                        {
                            let mut h = hub.history.lock();
                            if h.len() == HISTORY {
                                h.pop_front();
                            }
                            h.push_back(Point::of(&snap));
                        }
                        for f in hub.subscribers.read().iter() {
                            f(&snap);
                        }
                    }));
                    if done.is_err() {
                        s = Sampler::new();
                    }
                    next += Duration::from_millis(hub.interval());
                    let now = Instant::now();
                    if next <= now {
                        // The PC slept or a source fell behind: goes back to the pace without firing a burst of
                        // readings.
                        next = now + Duration::from_millis(100);
                    }
                    while Instant::now() < next && !hub.stop.load(Ordering::Relaxed) {
                        let left = next.saturating_duration_since(Instant::now());
                        std::thread::sleep(left.min(Duration::from_millis(200)));
                    }
                }
            })
            .expect("telemetry thread");
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// See [`Hub::fast`].
pub struct Fast(Arc<Hub>);

/// See [`Hub::steady`].
pub struct Steady(Arc<Hub>);

impl Drop for Steady {
    fn drop(&mut self) {
        self.0.steady.fetch_sub(1, Ordering::Relaxed);
        self.0.apply_interval();
    }
}

impl Drop for Fast {
    fn drop(&mut self) {
        self.0.fast.fetch_sub(1, Ordering::Relaxed);
        self.0.apply_interval();
    }
}

struct Sampler {
    cpu: CpuSampler,
    net: Rate,
    disk: Option<Query>,
    c_read: Option<Counter>,
    c_write: Option<Counter>,
    c_idle: Option<Counter>,
    slow_at: Option<Instant>,
}

impl Sampler {
    fn new() -> Self {
        let mut disk = Query::new();
        let mut add = |p: &str| disk.as_mut().and_then(|q| q.add(p));
        Self {
            cpu: CpuSampler::new(),
            net: Rate::default(),
            c_read: add(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec"),
            c_write: add(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec"),
            c_idle: add(r"\PhysicalDisk(_Total)\% Idle Time"),
            disk,
            slow_at: None,
        }
    }

    fn tick(&mut self, hub: &Hub, cfg: &Config) -> Snapshot {
        if self.slow_at.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            self.slow_at = Some(Instant::now());
            *hub.batteries.write() = battery::read_all();
        }
        let mut s = Snapshot {
            ts: now_ms(),
            cpu: self.cpu.sample(),
            ram: ram(),
            fps: hub.fps.read().clone(),
            ai: hub.ai.read().clone(),
            ..Default::default()
        };
        let mut extra: Vec<Reading> = vec![];
        {
            let mut side = hub.sidecar.lock();
            let mut vendor = hub.vendor.lock();
            side.poll(&mut extra);
            vendor.poll(&mut extra);
            merge_cpu(&mut s.cpu, &side, &vendor, cfg);
        }
        {
            let mut g = hub.gpus.lock();
            g.wake_dgpu = cfg.wake_dgpu;
            s.gpus = g.sample();
            s.primary_gpu = GpuHub::primary(&s.gpus);
        }
        let (down, up) = net::totals();
        if let Some((d, u)) = self.net.update(down, up) {
            s.net = Io { down: SensorValue::of(d), up: SensorValue::of(u) };
        }
        if let Some(q) = self.disk.as_mut() {
            if q.collect() {
                let v = |c| SensorValue::from_opt(q.value(c), SensorValue::unavailable(msg::sensor_disk_counter()));
                s.disk = Io { down: v(self.c_read), up: v(self.c_write) };
                s.disk_active = v(self.c_idle).map(|i| (100.0 - i).clamp(0.0, 100.0));
            }
        }
        let ps = power::status();
        s.on_ac = ps.on_ac;
        s.battery_percent = ps.battery_percent;
        let bats = hub.batteries.read().clone();
        s.power = estimate_power(&s, &bats, cfg);

        let mut rows = native_rows(&s, &self.cpu, &bats);
        rows.extend(extra);
        hub.table.lock().update(rows);
        s
    }
}

/// Picks the best CPU temperature: sidecar (core) → manufacturer's firmware. Without either there is no reading: the ACPI
/// zones measure the motherboard, and trusting one would blind the thermal cutoffs.
fn merge_cpu(c: &mut CpuLive, side: &Sidecar, vendor: &Vendor, _cfg: &Config) {
    if let Some(t) = side.cpu_temp() {
        c.temp = SensorValue::of(t);
        c.temp_source = Some(msg::sensor_cpu_internal());
    } else if let Some(t) = vendor.cpu_temp() {
        c.temp = SensorValue::of(t);
        c.temp_source = Some(msg::sensor_firmware("Alienware"));
    } else {
        c.temp = no_cpu_temp(side.status().state);
        c.temp_source = None;
    }
    if let Some(w) = side.cpu_power() {
        c.power_w = SensorValue::of(w);
    }
    if let Some(l) = side.cpu_limits() {
        c.limits_known = true;
        c.limits = l;
    }
}

/// Why there is no CPU temperature, from the state of the deep sensors.
fn no_cpu_temp(sidecar: ProviderState) -> SensorValue {
    match sidecar {
        ProviderState::RequiresAdmin => SensorValue::RequiresAdmin,
        ProviderState::MissingComponent => SensorValue::unavailable(msg::sensor_no_pawnio()),
        _ => SensorValue::unavailable(msg::sensor_no_temp()),
    }
}

fn ram() -> Ram {
    let (total, free) = win::memory();
    if total == 0 {
        return Ram::default();
    }
    let (total, used) = (total as f64, (total - free) as f64);
    let (committed, commit_limit) = win::commit().map(|(now, most)| (now as f64, most as f64)).unzip();
    Ram { used, total, load: used / total * 100.0, committed, commit_limit }
}

/// Power draw and cost. Only adds up what was measured; the rest of the PC goes in as the configurable base value.
pub fn estimate_power(s: &Snapshot, bats: &[Battery], cfg: &Config) -> Power {
    let discharge: f64 = bats.iter().filter_map(|b| b.rate_w.get()).filter(|r| *r < 0.0).map(|r| -r).sum();
    let on_battery = s.on_ac == Some(false) && discharge > 0.5;
    let mut p = Power::default();
    let wall = if on_battery {
        p.source = "battery";
        p.measured_w = SensorValue::of(discharge);
        // When charging back, this energy goes through the efficiency of the power supply.
        discharge / (cfg.psu_efficiency / 100.0)
    } else {
        // Without the first reading of the CPU, the sum would be below the real value.
        if s.cpu.power_w == SensorValue::unavailable(WARMING_UP) {
            return p;
        }
        let mut sum = 0.0;
        let mut any = false;
        match s.cpu.power_w.get() {
            Some(w) => {
                sum += w;
                any = true;
            }
            None => p.missing.push("CPU"),
        }
        for g in s.gpus.iter().filter(|g| !g.integrated && !g.asleep) {
            match g.power_w.get() {
                Some(w) => {
                    sum += w;
                    any = true;
                }
                None => p.missing.push("GPU"),
            }
        }
        if !any {
            p.measured_w = SensorValue::unavailable(msg::sensor_no_power());
            p.wall_w = p.measured_w.clone();
            p.cost_hour = p.measured_w.clone();
            p.cost_month = p.measured_w.clone();
            return p;
        }
        p.measured_w = SensorValue::of(sum);
        (sum + cfg.base_watts()) / (cfg.psu_efficiency / 100.0)
    };
    p.wall_w = SensorValue::of(wall);
    let hour = cost_per_hour(wall, cfg.kwh_price);
    p.cost_hour = SensorValue::of(hour);
    p.cost_month = SensorValue::of(hour * cfg.hours_per_day * 30.0);
    p
}

pub fn cost_per_hour(watts: f64, kwh_price: f64) -> f64 {
    watts / 1000.0 * kwh_price
}

fn native_rows(s: &Snapshot, cpu: &CpuSampler, bats: &[Battery]) -> Vec<Reading> {
    const W: &str = "Windows";
    let mut v = vec![];
    let c = &s.cpu;
    let hw = &c.name;
    v.push(Reading::new("cpu/temp", hw, Text::plain("CPU"), Kind::Temperature, c.temp.clone(), W));
    v.push(Reading::new("cpu/load", hw, msg::sensor_load_total(), Kind::Load, c.load.clone(), W));
    v.push(Reading::new("cpu/clock", hw, msg::sensor_clock_max(), Kind::Clock, c.clock_mhz.clone(), W));
    v.push(Reading::new("cpu/clockavg", hw, msg::sensor_clock_avg(), Kind::Clock, c.clock_avg_mhz.clone(), W));
    v.push(Reading::new("cpu/power", hw, msg::sensor_cpu_package(), Kind::Power, c.power_w.clone(), W));
    for (i, l) in c.cores.iter().enumerate() {
        v.push(Reading::new(
            format!("cpu/load/{i}"),
            hw,
            msg::sensor_logical_core(i),
            Kind::Load,
            SensorValue::of(*l as f64),
            W,
        ));
    }
    for (i, m) in c.core_clocks.iter().enumerate() {
        v.push(Reading::new(
            format!("cpu/clock/{i}"),
            hw,
            msg::sensor_logical_core(i),
            Kind::Clock,
            SensorValue::of(*m as f64),
            W,
        ));
    }
    for (n, w) in cpu.rails.iter() {
        v.push(Reading::new(format!("cpu/rail/{n}"), hw, rail_name(n), Kind::Power, rail_power(n, w), W));
    }
    for (n, t) in cpu.thermal.iter() {
        let short = n.trim_start_matches(r"\_TZ.").to_string();
        v.push(Reading::new(
            format!("acpi/{short}"),
            msg::sensor_acpi_zones(),
            short,
            Kind::Temperature,
            SensorValue::of(t),
            "ACPI",
        ));
    }
    for g in &s.gpus {
        v.extend(g.readings());
    }
    v.push(Reading::new(
        "ram/used",
        msg::sensor_ram(),
        msg::sensor_in_use(),
        Kind::Data,
        SensorValue::of(s.ram.used / GB),
        W,
    ));
    v.push(Reading::new(
        "ram/load",
        msg::sensor_ram(),
        msg::sensor_occupied(),
        Kind::Load,
        SensorValue::of(s.ram.load),
        W,
    ));
    let mb = |x: &SensorValue| x.clone().map(|b| b / 1e6);
    v.push(Reading::new(
        "net/down",
        msg::sensor_network(),
        msg::sensor_receiving(),
        Kind::Throughput,
        mb(&s.net.down),
        W,
    ));
    v.push(Reading::new("net/up", msg::sensor_network(), msg::sensor_sending(), Kind::Throughput, mb(&s.net.up), W));
    v.push(Reading::new(
        "disk/read",
        msg::sensor_drives(),
        msg::sensor_reading(),
        Kind::Throughput,
        mb(&s.disk.down),
        W,
    ));
    v.push(Reading::new(
        "disk/write",
        msg::sensor_drives(),
        msg::sensor_writing(),
        Kind::Throughput,
        mb(&s.disk.up),
        W,
    ));
    v.push(Reading::new(
        "disk/active",
        msg::sensor_drives(),
        msg::sensor_active_time(),
        Kind::Load,
        s.disk_active.clone(),
        W,
    ));
    for (i, b) in bats.iter().enumerate() {
        v.push(Reading::new(
            format!("bat/{i}/rate"),
            &b.name,
            msg::sensor_battery_rate(),
            Kind::Power,
            b.rate_w.clone(),
            W,
        ));
        v.push(Reading::new(
            format!("bat/{i}/volt"),
            &b.name,
            msg::sensor_voltage(),
            Kind::Voltage,
            b.voltage_v.clone(),
            W,
        ));
    }
    v
}

/// Memory that is on always uses energy: zero means that the processor doesn't measure this channel.
fn rail_power(n: &str, w: f64) -> SensorValue {
    if w == 0.0 && n.to_uppercase().ends_with("_DRAM") {
        SensorValue::Unsupported
    } else {
        SensorValue::of(w)
    }
}

fn rail_name(n: &str) -> Text {
    let u = n.to_uppercase();
    let s = u.rsplit('_').next().unwrap_or(&u);
    match s {
        "PKG" => msg::sensor_rail_package(),
        "PP0" => msg::sensor_rail_cores(),
        "PP1" => msg::sensor_rail_igpu(),
        "DRAM" => msg::sensor_rail_ram(),
        "PSYS" => msg::sensor_rail_platform(),
        _ => Text::plain(n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(cpu: Option<f64>) -> Snapshot {
        let mut s = Snapshot::default();
        s.cpu.power_w = SensorValue::from_opt(cpu, SensorValue::Unsupported);
        s
    }

    /// Motherboards whose ACPI zone is stuck (27.85 °C on a B760M, idle or at 125 W) looked like a cold CPU.
    #[test]
    fn a_thermal_zone_never_passes_as_the_cpu_temperature() {
        let side = Sidecar::start(false);
        let vendor = Vendor::start(Arc::default(), false);
        let mut c = CpuLive { temp: SensorValue::of(27.85), ..Default::default() };
        merge_cpu(&mut c, &side, &vendor, &Config::default());
        assert_eq!(c.temp, SensorValue::RequiresAdmin);
        assert!(c.temp_source.is_none());
        // In Full Mode, each state of the deep sensors gives its own reason.
        assert_eq!(no_cpu_temp(ProviderState::MissingComponent), SensorValue::unavailable(msg::sensor_no_pawnio()));
        for s in [ProviderState::Active, ProviderState::Failed, ProviderState::NotPresent] {
            assert_eq!(no_cpu_temp(s), SensorValue::unavailable(msg::sensor_no_temp()));
        }
    }

    #[test]
    fn a_memory_channel_without_measurement_does_not_become_zero_watts() {
        assert!(matches!(rail_power("RAPL_Package0_DRAM", 0.0), SensorValue::Unsupported));
        assert_eq!(rail_power("RAPL_Package0_DRAM", 2.5).get(), Some(2.5));
        // Integrated graphics that are off really use zero.
        assert_eq!(rail_power("RAPL_Package0_PP1", 0.0).get(), Some(0.0));
    }

    #[test]
    fn cost_of_the_reference() {
        // 275 W at 0.85/kWh ≈ 0.23 per hour
        assert!((cost_per_hour(275.0, 0.85) - 0.23375).abs() < 1e-9);
    }

    #[test]
    fn draw_adds_the_base_and_applies_the_efficiency() {
        let cfg = Config {
            other_watts: Some(40.0),
            psu_efficiency: 80.0,
            kwh_price: 1.0,
            hours_per_day: 10.0,
            ..Default::default()
        };
        let p = estimate_power(&snap(Some(60.0)), &[], &cfg);
        assert_eq!(p.wall_w, SensorValue::of(125.0));
        assert_eq!(p.cost_hour, SensorValue::of(0.125));
        assert_eq!(p.cost_month, SensorValue::of(37.5));
        assert!(p.missing.is_empty());
    }

    #[test]
    fn without_a_power_sensor_no_number_is_made_up() {
        let p = estimate_power(&snap(None), &[], &Config::default());
        assert!(!p.wall_w.is_available());
        assert!(!p.cost_hour.is_available());
        assert_eq!(p.missing, vec!["CPU"]);
    }

    #[test]
    fn min_max_and_history() {
        let mut t = SensorTable::default();
        let r = |v: SensorValue| vec![Reading::new("a", "h", "n", Kind::Load, v, "t")];
        t.update(r(SensorValue::RequiresAdmin));
        assert_eq!(t.list()[0].min, None);
        for v in [5.0, 9.0, 1.0] {
            t.update(r(SensorValue::of(v)));
        }
        t.update(r(SensorValue::Unsupported));
        let l = &t.list()[0];
        assert_eq!((l.min, l.max), (Some(1.0), Some(9.0)));
        assert_eq!(t.history("a"), vec![Some(5.0), Some(9.0), Some(1.0), None]);
        t.reset();
        assert_eq!(t.list()[0].max, None);
    }
}
