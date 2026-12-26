//! The single telemetry loop. Every consumer (interface, Black Box, overlay, remote dashboard...) reads from here.

use super::config::Config;
use super::pdh::{Counter, Query};
use super::providers::battery::{self, Battery};
use super::providers::cpu::{CpuLive, CpuSampler};
use super::providers::gpu::{GpuHub, GpuLive};
use super::providers::net::Traffic;
use super::providers::sidecar::Sidecar;
use super::providers::vendor::Vendor;
use super::providers::{Hardware, HardwareSensorProvider, Kind, ProviderState, ProviderStatus, Reading};
use super::sys::power;
use super::value::{SensorValue, WARMING_UP};
use super::win::{self, now_ms};
use super::wmi::Wmi;
use crate::i18n::{msg, Key, Text};
use parking_lot::{Condvar, Mutex, MutexGuard, RwLock};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::fmt;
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
    /// Sum of what has a meter: the CPU, the dedicated GPUs and what goes into the battery. On battery, it's the discharge.
    pub measured_w: SensorValue,
    /// `battery` (measurement of the whole PC) or `components` (sum + base value).
    pub source: &'static str,
    /// What the PC draws now. On battery it's the measurement; plugged in, an estimate of the wall, with the rest of the PC and
    /// what the power supply loses.
    pub draw_w: SensorValue,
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
            draw_w: w.clone(),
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

/// The state of the Black Box, for the footer and the Overview.
#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BlackboxLive {
    pub recording: bool,
    pub error: Option<Text>,
    /// How many times something passed a limit in the last 15 min.
    pub anomalies: usize,
    /// Most recent crash, if it happened in the last 24 h.
    pub recent_incident: Option<u64>,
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
    pub blackbox: BlackboxLive,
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
    pub draw_w: Option<f32>,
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
            draw_w: f(&s.power.draw_w),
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
    /// The reading that brought the last value.
    turn: u64,
}

/// What some sensors showed over time: one series for each one, all over the same moments.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Trail {
    pub times: Vec<u64>,
    pub values: Vec<Vec<Option<f32>>>,
}

/// Adds to the end, and lets go of the oldest one when there are `most`. The room doubles as it fills up, and stops there.
fn keep<T>(list: &mut VecDeque<T>, x: T, most: usize) {
    if list.len() == most {
        list.pop_front();
    } else if list.len() == list.capacity() {
        list.reserve_exact(list.len().max(4).min(most - list.len()));
    }
    list.push_back(x);
}

/// Adds the newest point. When the clock of Windows is set back, no chart can hold the two times: only the new one stays.
fn keep_point(history: &mut VecDeque<Point>, p: Point) {
    if history.back().is_some_and(|last| last.ts > p.ts) {
        history.clear();
    }
    keep(history, p, HISTORY);
}

/// Lowest, highest and short history of each sensor since the app opened (or since the last reset).
///
/// The rows barely change from one second to the next. Each one keeps its texts, and only the value is new.
#[derive(Default)]
pub struct SensorTable {
    rows: Vec<Reading>,
    /// Where the next reading goes, while the table is being filled in.
    at: usize,
    tracks: HashMap<String, Track>,
    /// When the last readings were made. The pace isn't always the same: the person changes it, a fan curve needs more, the PC
    /// sleeps.
    times: VecDeque<u64>,
    turn: u64,
}

/// Is `id` what `wanted` writes? Without writing it anywhere.
fn is_same(id: &str, wanted: fmt::Arguments) -> bool {
    struct Left<'a>(&'a str);
    impl fmt::Write for Left<'_> {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            self.0 = self.0.strip_prefix(s).ok_or(fmt::Error)?;
            Ok(())
        }
    }
    let mut left = Left(id);
    fmt::write(&mut left, wanted).is_ok() && left.0.is_empty()
}

impl SensorTable {
    fn start(&mut self) {
        self.at = 0;
    }

    /// Next row of the table. `name` is only asked for when the row is new.
    pub fn put<'a>(
        &mut self,
        id: fmt::Arguments,
        hw: impl Into<Hardware<'a>>,
        kind: Kind,
        value: SensorValue,
        source: &'static str,
        name: impl FnOnce() -> Text,
    ) {
        let (at, hw) = (self.at, hw.into());
        self.at += 1;
        match self.rows[at..].iter().position(|r| is_same(&r.id, id)) {
            Some(i) => self.rows.swap(at, at + i),
            None => {
                let r = Reading { id: id.to_string(), hw: hw.into(), name: name(), kind, value, source };
                return self.rows.insert(at, r);
            }
        }
        let r = &mut self.rows[at];
        r.value = value;
        if !hw.is(&r.hw) {
            r.hw = hw.into();
        }
    }

    /// Drops the rows of what is gone and keeps the values of the others.
    fn end(&mut self, ts: u64) {
        self.rows.truncate(self.at);
        self.turn += 1;
        // The clock of Windows was set back.
        if self.times.back().is_some_and(|last| *last > ts) {
            self.times.clear();
            self.tracks.values_mut().for_each(|t| t.hist.clear());
        }
        keep(&mut self.times, ts, SENSOR_HISTORY);
        for r in &self.rows {
            let v = r.value.get();
            match self.tracks.get_mut(&r.id) {
                Some(t) => {
                    if let Some(v) = v {
                        t.min = t.min.min(v);
                        t.max = t.max.max(v);
                    }
                    let absent = self.turn - t.turn - 1;
                    for _ in 0..absent.min(SENSOR_HISTORY as u64) {
                        keep(&mut t.hist, f32::NAN, SENSOR_HISTORY);
                    }
                    keep(&mut t.hist, v.map_or(f32::NAN, |x| x as f32), SENSOR_HISTORY);
                    t.turn = self.turn;
                }
                None => {
                    if let Some(v) = v {
                        let hist = VecDeque::from([v as f32]);
                        self.tracks.insert(r.id.clone(), Track { min: v, max: v, hist, turn: self.turn });
                    }
                }
            }
        }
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

    pub fn history(&self, ids: &[String]) -> Trail {
        // From the newest to the oldest value, because the end is the same for all of them.
        let back = |id: &String| {
            let Some(t) = self.tracks.get(id) else { return vec![] };
            let absent = std::iter::repeat_n(None, (self.turn - t.turn) as usize);
            let known = t.hist.iter().rev().map(|v| v.is_finite().then_some(*v));
            let mut all: Vec<_> = absent.chain(known).take(self.times.len()).collect();
            while all.last() == Some(&None) {
                all.pop();
            }
            all
        };
        let mut values: Vec<_> = ids.iter().map(back).collect();
        let n = values.iter().map(Vec::len).max().unwrap_or(0);
        for v in &mut values {
            v.resize(n, None);
            v.reverse();
        }
        Trail { times: self.times.range(self.times.len() - n..).copied().collect(), values }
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
    pub blackbox: RwLock<BlackboxLive>,
    subscribers: RwLock<Vec<Subscriber>>,
    interval_ms: AtomicU64,
    /// How many tests are asking for readings at the fastest pace right now.
    fast: AtomicUsize,
    /// How many controls need one reading per second, even if the person chose a slow pace.
    steady: AtomicUsize,
    /// Someone needs a reading before its time.
    asked: Mutex<bool>,
    bell: Condvar,
    /// Readings that began and that ended, since the start.
    turns: (AtomicU64, AtomicU64),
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
            blackbox: RwLock::default(),
            subscribers: RwLock::default(),
            interval_ms: AtomicU64::new(cfg.interval_ms),
            fast: AtomicUsize::new(0),
            steady: AtomicUsize::new(0),
            asked: Mutex::default(),
            bell: Condvar::new(),
            turns: Default::default(),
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
        self.history_since(0)
    }

    /// A reading that begins after this call, for who has just closed a program or changed something that the last one
    /// doesn't know. It takes a fraction of a second.
    pub fn fresh(&self) -> Arc<Snapshot> {
        if self.running.load(Ordering::SeqCst) {
            let from = self.turns.0.load(Ordering::SeqCst);
            self.ring(true);
            let limit = Instant::now() + Duration::from_secs(4);
            while self.turns.1.load(Ordering::SeqCst) <= from && Instant::now() < limit {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        self.latest()
    }

    /// The points after a moment, from oldest to newest.
    pub fn history_since(&self, ts: u64) -> Vec<Point> {
        let h = self.history.lock();
        let new = h.iter().rev().take_while(|p| p.ts > ts).count();
        h.range(h.len() - new..).copied().collect()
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
        self.ring(false);
    }

    /// Wakes the thread, that decides again how long to wait.
    fn ring(&self, now: bool) {
        *self.asked.lock() |= now;
        self.bell.notify_one();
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

    pub fn start(self: &Arc<Self>, config: impl Fn() -> Arc<Config> + Send + 'static) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let hub = self.clone();
        std::thread::Builder::new()
            .name("telemetry".into())
            .spawn(move || {
                let mut s = Sampler::new();
                let mut due = Instant::now();
                while !hub.stop.load(Ordering::Relaxed) {
                    let turn = hub.turns.0.fetch_add(1, Ordering::SeqCst) + 1;
                    // A failure in one source can't silence all the others or blind the thermal cutoffs.
                    let done = catch_unwind(AssertUnwindSafe(|| {
                        let snap = Arc::new(s.tick(&hub, &config()));
                        *hub.latest.write() = snap.clone();
                        keep_point(&mut hub.history.lock(), Point::of(&snap));
                        for f in hub.subscribers.read().iter() {
                            f(&snap);
                        }
                    }));
                    if done.is_err() {
                        s = Sampler::new();
                    }
                    hub.turns.1.store(turn, Ordering::SeqCst);
                    due = hub.rest(due);
                }
            })
            .expect("telemetry thread");
    }

    /// Waits for the time of the next reading, which it returns. Meanwhile the pace may change, someone may need a reading
    /// right away and the app may close.
    fn rest(&self, last: Instant) -> Instant {
        // The PC slept or a source fell behind: goes back to the pace without firing a burst of readings.
        let soonest = Instant::now() + Duration::from_millis(100);
        let mut asked = self.asked.lock();
        loop {
            let pace = last + Duration::from_millis(self.interval());
            let next = if *asked { soonest } else { pace.max(soonest) };
            if Instant::now() >= next || self.stop.load(Ordering::Relaxed) {
                *asked = false;
                return next;
            }
            self.bell.wait_until(&mut asked, next);
        }
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.ring(true);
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
    net: Traffic,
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
            net: Traffic::default(),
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
            blackbox: hub.blackbox.read().clone(),
            ..Default::default()
        };
        merge_cpu(&mut s.cpu, &hub.sidecar.lock(), &hub.vendor.lock());
        {
            let mut g = hub.gpus.lock();
            g.wake_dgpu = cfg.wake_dgpu;
            s.gpus = g.sample();
            s.primary_gpu = GpuHub::primary(&s.gpus);
        }
        if let Some((d, u)) = self.net.read() {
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
        let bats = hub.batteries.read();
        s.power = estimate_power(&s, &bats, cfg);

        let (mut side, mut vendor, mut table) = (hub.sidecar.lock(), hub.vendor.lock(), hub.table.lock());
        table.start();
        native_rows(&mut table, &s, &self.cpu, &bats);
        side.poll(&mut table);
        vendor.poll(&mut table);
        table.end(s.ts);
        s
    }
}

/// Picks the best CPU temperature: sidecar (core) → manufacturer's firmware. Without either there is no reading: the ACPI
/// zones measure the motherboard, and trusting one would blind the thermal cutoffs.
fn merge_cpu(c: &mut CpuLive, side: &Sidecar, vendor: &Vendor) {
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

/// What the batteries are receiving, in watts.
pub fn charging_w(bats: &[Battery]) -> f64 {
    bats.iter().filter_map(|b| b.rate_w.get()).filter(|r| *r > 0.0).sum()
}

/// Power draw and cost. Only adds up what was measured; the rest of the PC goes in as the configurable base value.
pub fn estimate_power(s: &Snapshot, bats: &[Battery], cfg: &Config) -> Power {
    let discharge: f64 = bats.iter().filter_map(|b| b.rate_w.get()).filter(|r| *r < 0.0).map(|r| -r).sum();
    let on_battery = s.on_ac == Some(false) && discharge > 0.5;
    let mut p = Power::default();
    // What leaves the wall: now or, for the battery, when it's charged back.
    let wall = if on_battery {
        p.source = "battery";
        p.measured_w = SensorValue::of(discharge);
        cfg.at_wall(discharge)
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
            p.draw_w = p.measured_w.clone();
            p.cost_hour = p.measured_w.clone();
            p.cost_month = p.measured_w.clone();
            return p;
        }
        sum += charging_w(bats);
        p.measured_w = SensorValue::of(sum);
        cfg.at_wall(sum + cfg.base_watts())
    };
    p.draw_w = SensorValue::of(if on_battery { discharge } else { wall });
    let hour = cost_per_hour(wall, cfg.kwh_price);
    p.cost_hour = SensorValue::of(hour);
    p.cost_month = SensorValue::of(hour * cfg.hours_per_day * 30.0);
    p
}

pub fn cost_per_hour(watts: f64, kwh_price: f64) -> f64 {
    watts / 1000.0 * kwh_price
}

fn native_rows(t: &mut SensorTable, s: &Snapshot, cpu: &CpuSampler, bats: &[Battery]) {
    const W: &str = "Windows";
    let c = &s.cpu;
    let hw = &c.name;
    t.put(format_args!("cpu/temp"), hw, Kind::Temperature, c.temp.clone(), W, || Text::plain("CPU"));
    t.put(format_args!("cpu/load"), hw, Kind::Load, c.load.clone(), W, msg::sensor_load_total);
    t.put(format_args!("cpu/clock"), hw, Kind::Clock, c.clock_mhz.clone(), W, msg::sensor_clock_max);
    t.put(format_args!("cpu/clockavg"), hw, Kind::Clock, c.clock_avg_mhz.clone(), W, msg::sensor_clock_avg);
    t.put(format_args!("cpu/power"), hw, Kind::Power, c.power_w.clone(), W, msg::sensor_cpu_package);
    for (i, l) in c.cores.iter().enumerate() {
        let v = SensorValue::of(*l as f64);
        t.put(format_args!("cpu/load/{i}"), hw, Kind::Load, v, W, || msg::sensor_logical_core(i));
    }
    for (i, m) in c.core_clocks.iter().enumerate() {
        let v = SensorValue::of(*m as f64);
        t.put(format_args!("cpu/clock/{i}"), hw, Kind::Clock, v, W, || msg::sensor_logical_core(i));
    }
    for (n, w) in cpu.rails.iter() {
        t.put(format_args!("cpu/rail/{n}"), hw, Kind::Power, rail_power(n, w), W, || rail_name(n));
    }
    for (n, v) in cpu.thermal.iter() {
        let (n, v) = (n.trim_start_matches(r"\_TZ."), SensorValue::of(v));
        t.put(format_args!("acpi/{n}"), Key::sensor_acpi_zones, Kind::Temperature, v, "ACPI", || Text::plain(n));
    }
    for g in &s.gpus {
        g.rows(t);
    }
    let ram = Key::sensor_ram;
    t.put(format_args!("ram/used"), ram, Kind::Data, SensorValue::of(s.ram.used / GB), W, msg::sensor_in_use);
    t.put(format_args!("ram/load"), ram, Kind::Load, SensorValue::of(s.ram.load), W, msg::sensor_occupied);
    let mb = |x: &SensorValue| x.clone().map(|b| b / 1e6);
    let (network, drives) = (Key::sensor_network, Key::sensor_drives);
    t.put(format_args!("net/down"), network, Kind::Throughput, mb(&s.net.down), W, msg::sensor_receiving);
    t.put(format_args!("net/up"), network, Kind::Throughput, mb(&s.net.up), W, msg::sensor_sending);
    t.put(format_args!("disk/read"), drives, Kind::Throughput, mb(&s.disk.down), W, msg::sensor_reading);
    t.put(format_args!("disk/write"), drives, Kind::Throughput, mb(&s.disk.up), W, msg::sensor_writing);
    t.put(format_args!("disk/active"), drives, Kind::Load, s.disk_active.clone(), W, msg::sensor_active_time);
    for (i, b) in bats.iter().enumerate() {
        let (hw, rate, volt) = (&b.name, b.rate_w.clone(), b.voltage_v.clone());
        t.put(format_args!("bat/{i}/rate"), hw, Kind::Power, rate, W, msg::sensor_battery_rate);
        t.put(format_args!("bat/{i}/volt"), hw, Kind::Voltage, volt, W, msg::sensor_voltage);
    }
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
impl Hub {
    /// Takes at once all the room that the past will need, for the tests that measure what stays in memory.
    pub fn settle(&self) {
        self.history.lock().reserve_exact(HISTORY);
        let mut table = self.table.lock();
        table.times.reserve_exact(SENSOR_HISTORY);
        table.tracks.values_mut().for_each(|t| t.hist.reserve_exact(SENSOR_HISTORY));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::until;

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
        merge_cpu(&mut c, &side, &vendor);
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
        assert_eq!(p.draw_w, SensorValue::of(125.0));
        assert_eq!(p.cost_hour, SensorValue::of(0.125));
        assert_eq!(p.cost_month, SensorValue::of(37.5));
        assert!(p.missing.is_empty());
    }

    /// The meter of the battery said 20 W and the screen showed 25, "measured by the battery".
    #[test]
    fn on_battery_the_draw_is_what_the_battery_measures() {
        let cfg = Config { other_watts: Some(40.0), psu_efficiency: 80.0, kwh_price: 1.0, ..Default::default() };
        let battery = |rate| [Battery { rate_w: SensorValue::of(rate), ..Default::default() }];
        let out = Snapshot { on_ac: Some(false), ..snap(Some(12.0)) };
        let p = estimate_power(&out, &battery(-20.0), &cfg);
        assert_eq!((p.source, p.draw_w, p.measured_w), ("battery", SensorValue::of(20.0), SensorValue::of(20.0)));
        // Charging it back takes 25 W from the wall, and that's what the bill sees.
        assert_eq!(p.cost_hour, SensorValue::of(0.025));

        // Plugged in, what goes into the battery also leaves the wall.
        let plugged = Snapshot { on_ac: Some(true), ..snap(Some(30.0)) };
        let p = estimate_power(&plugged, &battery(50.0), &cfg);
        assert_eq!((p.source, p.measured_w, p.draw_w), ("components", SensorValue::of(80.0), SensorValue::of(150.0)));
        // A full battery receives nothing.
        assert_eq!(estimate_power(&plugged, &battery(0.0), &cfg).measured_w, SensorValue::of(30.0));
    }

    #[test]
    fn without_a_power_sensor_no_number_is_made_up() {
        let p = estimate_power(&snap(None), &[], &Config::default());
        assert!(!p.draw_w.is_available());
        assert!(!p.cost_hour.is_available());
        assert_eq!(p.missing, vec!["CPU"]);
    }

    fn row(t: &mut SensorTable, id: &str, v: SensorValue) {
        t.put(format_args!("{id}"), "h", Kind::Load, v, "t", || Text::plain("n"));
    }

    #[test]
    fn min_max_and_history() {
        let mut t = SensorTable::default();
        let mut second = |v: SensorValue| {
            t.start();
            row(&mut t, "a", v);
            t.end(1);
            t.list().remove(0)
        };
        assert_eq!(second(SensorValue::RequiresAdmin).min, None);
        for v in [5.0, 9.0, 1.0] {
            second(SensorValue::of(v));
        }
        let l = second(SensorValue::Unsupported);
        assert_eq!((l.min, l.max, l.reading.value), (Some(1.0), Some(9.0), SensorValue::Unsupported));
        assert_eq!(t.history(&["a".into()]).values, [[Some(5.0), Some(9.0), Some(1.0), None]]);
        t.reset();
        assert_eq!(t.list()[0].max, None);
        assert!(t.history(&["a".into()]).times.is_empty());
    }

    /// The pace changes, the PC sleeps, a sensor leaves and comes back: each value stays in the moment when it was read.
    #[test]
    fn each_value_of_the_history_keeps_its_time() {
        let mut t = SensorTable::default();
        for (ts, ids) in [(10, &["a"][..]), (11, &["a", "b"]), (16, &["b"]), (90, &["a", "b"]), (91, &["a"])] {
            t.start();
            for id in ids {
                row(&mut t, id, SensorValue::of(ts as f64));
            }
            t.end(ts);
        }
        let ids = ["a", "b", "gone"].map(String::from);
        let all = t.history(&ids);
        assert_eq!(all.times, [10, 11, 16, 90, 91]);
        assert_eq!(all.values[0], [Some(10.0), Some(11.0), None, Some(90.0), Some(91.0)]);
        assert_eq!(all.values[1], [None, Some(11.0), Some(16.0), Some(90.0), None]);
        assert_eq!(all.values[2], [None; 5]);
        // One that arrived later doesn't bring the time of when it wasn't there.
        assert_eq!(t.history(&ids[1..2]).times, [11, 16, 90, 91]);
        // Only so much is kept, and a long absence doesn't leave a hole bigger than that.
        for ts in 100..100 + SENSOR_HISTORY as u64 * 2 {
            t.start();
            row(&mut t, "b", SensorValue::of(1.0));
            t.end(ts);
        }
        t.start();
        row(&mut t, "a", SensorValue::of(2.0));
        t.end(9999);
        let a = t.history(&ids[..1]);
        assert_eq!((a.times, a.values), (vec![9999], vec![vec![Some(2.0)]]));
        assert_eq!(t.history(&ids[1..2]).times.len(), SENSOR_HISTORY);
    }

    #[test]
    fn a_clock_set_back_starts_the_charts_again() {
        let mut points = VecDeque::new();
        let mut t = SensorTable::default();
        for ts in [9000, 9001, 9002, 5, 6] {
            keep_point(&mut points, Point { ts, ..Default::default() });
            t.start();
            row(&mut t, "a", SensorValue::of(ts as f64));
            t.end(ts);
        }
        assert_eq!(points.iter().map(|p| p.ts).collect::<Vec<_>>(), [5, 6]);
        let a = t.history(&["a".into()]);
        assert_eq!((a.times, a.values), (vec![5, 6], vec![vec![Some(5.0), Some(6.0)]]));
        assert_eq!(t.list()[0].max, Some(9002.0), "the highest value has nothing to do with the clock");
    }

    /// The graphics card falls asleep, a USB sensor leaves, another arrives in the middle.
    #[test]
    fn the_past_takes_no_more_room_than_what_is_kept() {
        for most in [HISTORY, SENSOR_HISTORY] {
            let mut list = VecDeque::from([0f32]);
            for i in 1..2000 {
                keep(&mut list, i as f32, most);
                assert!(list.capacity() <= most, "{i}: {} of {most}", list.capacity());
            }
            assert_eq!((list.len(), list.front(), list.back()), (most, Some(&(2000.0 - most as f32)), Some(&1999.0)));
        }
    }

    #[test]
    fn rows_come_and_go() {
        let mut t = SensorTable::default();
        for ids in [&["a", "b", "c", "d"][..], &["a", "c", "d"], &["x", "a", "d", "c", "b"], &[], &["b", "a"]] {
            t.start();
            for (i, id) in ids.iter().enumerate() {
                row(&mut t, id, SensorValue::of(i as f64));
            }
            t.end(1);
            let l: Vec<_> = t.list().into_iter().map(|r| (r.reading.id, r.reading.value)).collect();
            let want: Vec<_> =
                ids.iter().enumerate().map(|(i, id)| (id.to_string(), SensorValue::of(i as f64))).collect();
            assert_eq!(l, want);
        }
    }

    /// "Battery 0" is another one after the first was taken out.
    #[test]
    fn a_row_follows_the_name_of_its_hardware() {
        let mut t = SensorTable::default();
        for hw in ["Main", "Dock"] {
            t.start();
            t.put(format_args!("bat/0/volt"), hw, Kind::Voltage, SensorValue::of(12.0), "t", || Text::plain("n"));
            t.end(1);
            assert_eq!(t.list()[0].reading.hw, hw);
        }
        t.start();
        let ours = Key::sensor_ram;
        t.put(format_args!("bat/0/volt"), ours, Kind::Voltage, SensorValue::of(12.0), "t", || Text::plain("n"));
        t.end(1);
        assert!(t.list()[0].reading.hw.is(ours));
    }

    /// It runs every second for as long as the PC is on: what doesn't change isn't written again.
    #[test]
    fn a_reading_takes_little_new_memory() {
        let cfg = Config::default();
        let hub = Hub::new(Arc::default(), &cfg, false);
        let mut s = Sampler::new();
        let mut last = u64::MAX;
        for _ in 0..4 {
            std::thread::sleep(Duration::from_millis(60));
            last = crate::core::heap::asked(|| drop(s.tick(&hub, &cfg))).0;
        }
        let rows = hub.table.lock().rows.len();
        assert!(rows > 10, "{rows} rows");
        assert!(last < 40, "{last} requests for {rows} rows");
    }

    #[test]
    fn a_reading_can_be_asked_for_before_its_time() {
        let hub = Arc::new(Hub::new(Arc::default(), &Config::default(), false));
        let stopped = Instant::now();
        assert_eq!(hub.fresh().ts, 0, "without the thread there is no reading to wait for");
        assert!(stopped.elapsed() < Duration::from_millis(500));
        hub.set_interval(10_000);
        hub.start(Arc::default);
        assert!(until(20, || hub.latest().ts > 0));
        let (first, asked) = (hub.latest().ts, Instant::now());
        assert!(hub.fresh().ts > first);
        assert!(asked.elapsed() < Duration::from_secs(5), "{:?}", asked.elapsed());
        // A test that needs readings right away doesn't wait for the end of the slow pace.
        let (last, asked) = (hub.latest().ts, Instant::now());
        let _fast = hub.fast();
        assert!(until(20, || hub.latest().ts > last));
        assert!(asked.elapsed() < Duration::from_secs(5), "{:?}", asked.elapsed());
        hub.shutdown();
    }

    #[test]
    #[ignore = "prints the numbers of this PC"]
    fn what_a_reading_costs() {
        use crate::core::heap::cost;
        let cfg = Config::default();
        let hub = Hub::new(Arc::default(), &cfg, false);
        let (mut s, mut cpu, mut gpus) = (Sampler::new(), CpuSampler::new(), GpuHub::new());
        cost("whole reading", || drop(s.tick(&hub, &cfg)));
        cost("processor", || drop(cpu.sample()));
        cost("graphics cards", || drop(gpus.sample()));
        cost("network", || _ = s.net.read());
        cost("batteries", || drop(battery::read_all()));
        cost("memory", || _ = ram());
        cost("power state", || _ = power::status());
        let snap = s.tick(&hub, &cfg);
        cost("answer to the interface", || drop(serde_json::to_string(&snap)));
        println!("answer to the interface: {} bytes of text", serde_json::to_string(&snap).unwrap().len());
        for path in [
            r"\Processor Information(*)\% Processor Performance",
            r"\Processor Information(_Total)\% Performance Limit",
            r"\Energy Meter(*)\Power",
            r"\Thermal Zone Information(*)\High Precision Temperature",
            r"\GPU Adapter Memory(*)\Dedicated Usage",
            r"\GPU Engine(*)\Utilization Percentage",
            r"\PhysicalDisk(_Total)\Disk Read Bytes/sec",
        ] {
            let mut q = Query::new().unwrap();
            let c = q.add(path);
            cost(path, || _ = q.collect());
            println!("  {} instances", q.array(c).len());
        }
    }
}
