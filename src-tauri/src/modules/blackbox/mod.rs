//! Black Box: keeps the last 15 minutes of telemetry on disk and explains what was going on before an unexpected
//! restart.

mod ring;

use crate::core::eventlog;
use crate::core::fmt::{num, temp};
use crate::core::reg::{self, Hive};
use crate::core::telemetry::{BlackboxLive, Snapshot};
use crate::core::win::{boot_time_ms, now_ms};
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use parking_lot::Mutex;
use ring::{Field, Record, Ring, FIELDS};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const FILE: &str = "blackbox.bin";
const WINDOW_MS: u64 = 15 * 60_000;
const FLUSH_MS: u64 = 5000;
const KEEP_INCIDENTS: usize = 10;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AnomalyKind {
    CpuHot,
    GpuHot,
    HotspotHot,
    RamFull,
    VramFull,
}

impl AnomalyKind {
    const ALL: [Self; 5] = [Self::CpuHot, Self::GpuHot, Self::HotspotHot, Self::RamFull, Self::VramFull];

    /// (field, limit to enter, limit to leave). The gap keeps oscillation from counting as a new event.
    fn rule(self) -> (Field, f32, f32) {
        match self {
            Self::CpuHot => (Field::CpuTemp, 97.0, 92.0),
            Self::GpuHot => (Field::GpuTemp, 87.0, 83.0),
            Self::HotspotHot => (Field::GpuHotspot, 105.0, 100.0),
            Self::RamFull => (Field::RamLoad, 97.0, 93.0),
            Self::VramFull => (Field::VramLoad, 99.0, 95.0),
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Anomaly {
    pub ts: u64,
    pub kind: AnomalyKind,
    /// Highest value reached during the event.
    pub peak: f32,
    /// The last time that it was still going on.
    #[serde(skip)]
    last: u64,
    #[serde(skip)]
    over: bool,
}

#[derive(Default)]
struct Recorder {
    ring: Option<Ring>,
    recent: VecDeque<Record>,
    pending: Vec<Record>,
    flushed_ms: u64,
    anomalies: Vec<Anomaly>,
    error: Option<Text>,
    /// The newest incident on the drive.
    incident: Option<u64>,
}

static REC: Mutex<Option<Recorder>> = Mutex::new(None);

fn to_record(s: &Snapshot) -> Record {
    let mut v = [f32::NAN; FIELDS];
    let mut put = |f: Field, x: Option<f64>| {
        if let Some(x) = x {
            v[f as usize] = x as f32;
        }
    };
    put(Field::CpuTemp, s.cpu.temp.get());
    put(Field::CpuClock, s.cpu.clock_mhz.get());
    put(Field::CpuLoad, s.cpu.load.get());
    put(Field::CpuPower, s.cpu.power_w.get());
    put(Field::RamLoad, (s.ram.total > 0.0).then_some(s.ram.load));
    put(Field::WallPower, s.power.draw_w.get());
    put(Field::Fps, s.fps.as_ref().map(|f| f.fps));
    if let Some(g) = s.gpu() {
        put(Field::GpuTemp, g.temp.get());
        put(Field::GpuHotspot, g.hotspot.get());
        put(Field::GpuClock, g.core_mhz.get());
        put(Field::GpuLoad, g.load.get());
        put(Field::GpuPower, g.power_w.get());
        if let (Some(u), Some(t)) = (g.vram_used.get(), g.vram_total.get()) {
            put(Field::VramLoad, (t > 0.0).then_some(u / t * 100.0));
        }
    }
    Record { ts: s.ts, v }
}

impl Recorder {
    fn push(&mut self, r: Record) {
        // The clock of Windows was set back. For hours, what is here would still be in the future, on the drive too, and
        // nothing else would be written.
        if self.recent.back().is_some_and(|last| last.ts > r.ts) {
            self.recent.clear();
            self.pending.clear();
            self.anomalies.clear();
            self.flushed_ms = 0;
            self.write(Ring::restart);
        }
        while self.recent.front().is_some_and(|f| f.ts + WINDOW_MS < r.ts) {
            self.recent.pop_front();
        }
        self.recent.push_back(r);
        self.anomalies.retain(|a| a.last + WINDOW_MS >= r.ts);
        self.detect(&r);
        if self.ring.is_some() {
            self.pending.push(r);
            if r.ts.saturating_sub(self.flushed_ms) >= FLUSH_MS {
                self.flush();
                self.flushed_ms = r.ts;
            }
        }
    }

    fn brief(&self, now: u64) -> BlackboxLive {
        BlackboxLive {
            recording: self.ring.is_some(),
            error: self.error.clone(),
            anomalies: self.anomalies.len(),
            recent_incident: self.incident.filter(|t| now.saturating_sub(*t) < 86_400_000),
        }
    }

    fn detect(&mut self, r: &Record) {
        for k in AnomalyKind::ALL {
            let (f, enter, leave) = k.rule();
            let Some(x) = r.get(f) else { continue };
            match self.anomalies.iter_mut().find(|a| a.kind == k && !a.over) {
                Some(a) if x < leave => a.over = true,
                Some(a) => (a.peak, a.last) = (a.peak.max(x), r.ts),
                None if x >= enter => {
                    self.anomalies.push(Anomaly { ts: r.ts, kind: k, peak: x, last: r.ts, over: false });
                }
                None => {}
            }
        }
    }

    fn flush(&mut self) {
        let new = std::mem::take(&mut self.pending);
        self.write(|ring| ring.append(&new));
    }

    fn write(&mut self, f: impl FnOnce(&mut Ring) -> std::io::Result<()>) {
        if let Some(Err(e)) = self.ring.as_mut().map(f) {
            self.error = Some(msg::blackbox_stopped(e.to_string()));
            self.ring = None;
        }
    }
}

fn boot_id() -> u32 {
    let k = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management\PrefetchParameters";
    reg::read_u32(Hive::Hklm, k, "BootId").unwrap_or(0)
}

/// Did Windows restart between the two sessions?
fn rebooted(h: &ring::Header, id: u32, boot_ms: u64) -> bool {
    if h.boot_id != 0 && id != 0 {
        h.boot_id != id
    } else {
        // Without BootId, compares the startup time with some slack for clock adjustments.
        h.boot_ms.abs_diff(boot_ms) > 60_000
    }
}

pub fn start(ctx: &Arc<Ctx>) {
    preserve_crash(ctx);
    *REC.lock() = Some(Recorder { incident: last_incident(ctx), ..Default::default() });
    set_recording(ctx, ctx.config().blackbox_enabled);
    let hub = Arc::downgrade(&ctx.hub);
    ctx.hub.subscribe(move |s| {
        if let Some(r) = REC.lock().as_mut() {
            r.push(to_record(s));
            if let Some(hub) = hub.upgrade() {
                *hub.blackbox.write() = r.brief(s.ts);
            }
        }
    });
}

/// Before overwriting the file, keeps a copy if the previous session ended in a Windows crash.
fn preserve_crash(ctx: &Ctx) {
    let path = ctx.paths.file(FILE);
    let Some((h, recs)) = ring::load(&path) else {
        return;
    };
    if h.clean == 0 && !recs.is_empty() && rebooted(&h, boot_id(), boot_time_ms()) {
        let dir = ctx.paths.dir("blackbox");
        let _ = std::fs::copy(&path, dir.join(format!("{}.bin", h.updated_ms)));
        let mut old = incident_files(&dir);
        while old.len() > KEEP_INCIDENTS {
            let _ = std::fs::remove_file(old.remove(0).1);
        }
    }
}

/// Incident files, from oldest to newest.
fn incident_files(dir: &Path) -> Vec<(u64, PathBuf)> {
    let mut v: Vec<(u64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let id = p.file_stem()?.to_str()?.parse().ok()?;
            (p.extension()? == "bin").then_some((id, p))
        })
        .collect();
    v.sort();
    v
}

fn last_incident(ctx: &Ctx) -> Option<u64> {
    incident_files(&ctx.paths.dir("blackbox")).last().map(|f| f.0)
}

fn set_recording(ctx: &Ctx, on: bool) {
    let mut g = REC.lock();
    let Some(r) = g.as_mut() else { return };
    if on && r.ring.is_none() {
        match Ring::create(&ctx.paths.file(FILE), now_ms(), boot_time_ms(), boot_id()) {
            Ok(x) => {
                r.ring = Some(x);
                r.error = None;
                // Uses what is already in memory.
                r.pending = r.recent.iter().copied().collect();
            }
            Err(e) => r.error = Some(msg::blackbox_not_created(e.to_string())),
        }
    } else if !on {
        if let Some(mut x) = r.ring.take() {
            let _ = x.mark_clean();
        }
        r.pending.clear();
    }
}

/// Marks an orderly end. Called on exit and when Windows shuts down.
pub fn stop() {
    if let Some(r) = REC.lock().as_mut() {
        r.flush();
        if let Some(mut x) = r.ring.take() {
            let _ = x.mark_clean();
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    recording: bool,
    error: Option<Text>,
    /// How much time is already covered, up to 15 min.
    covered_ms: u64,
    anomalies: Vec<Anomaly>,
    incidents: usize,
    /// Most recent incident, if it happened in the last 24 h.
    recent_incident: Option<u64>,
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let incidents = incident_files(&ctx.paths.dir("blackbox")).len();
    let g = REC.lock();
    let r = g.as_ref().ok_or_else(|| ApiError::new(msg::blackbox_not_started()))?;
    Ok(Status {
        recording: r.ring.is_some(),
        error: r.error.clone(),
        covered_ms: match (r.recent.front(), r.recent.back()) {
            (Some(a), Some(b)) => b.ts - a.ts,
            _ => 0,
        },
        anomalies: r.anomalies.clone(),
        incidents,
        recent_incident: r.brief(now_ms()).recent_incident,
    })
}

/// Series by field, aligned to `ts`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Series {
    ts: Vec<u64>,
    cpu_temp: Vec<Option<f32>>,
    gpu_temp: Vec<Option<f32>>,
    gpu_hotspot: Vec<Option<f32>>,
    cpu_clock: Vec<Option<f32>>,
    gpu_clock: Vec<Option<f32>>,
    cpu_load: Vec<Option<f32>>,
    gpu_load: Vec<Option<f32>>,
    ram_load: Vec<Option<f32>>,
    vram_load: Vec<Option<f32>>,
    cpu_power: Vec<Option<f32>>,
    gpu_power: Vec<Option<f32>>,
    wall_power: Vec<Option<f32>>,
    fps: Vec<Option<f32>>,
}

impl Series {
    fn of(r: &[Record]) -> Self {
        let c = |f: Field| r.iter().map(|x| x.get(f)).collect();
        Self {
            ts: r.iter().map(|x| x.ts).collect(),
            cpu_temp: c(Field::CpuTemp),
            gpu_temp: c(Field::GpuTemp),
            gpu_hotspot: c(Field::GpuHotspot),
            cpu_clock: c(Field::CpuClock),
            gpu_clock: c(Field::GpuClock),
            cpu_load: c(Field::CpuLoad),
            gpu_load: c(Field::GpuLoad),
            ram_load: c(Field::RamLoad),
            vram_load: c(Field::VramLoad),
            cpu_power: c(Field::CpuPower),
            gpu_power: c(Field::GpuPower),
            wall_power: c(Field::WallPower),
            fps: c(Field::Fps),
        }
    }
}

pub fn history(_: &Arc<Ctx>, _: ()) -> Res<Series> {
    let g = REC.lock();
    let r: Vec<Record> = g.as_ref().map(|r| r.recent.iter().copied().collect()).unwrap_or_default();
    Ok(Series::of(&r))
}

#[derive(Deserialize)]
pub struct EnableArgs {
    on: bool,
}

pub fn enable(ctx: &Arc<Ctx>, a: EnableArgs) -> Res<()> {
    ctx.update_config(|c| c.blackbox_enabled = a.on)?;
    set_recording(ctx, a.on);
    Ok(())
}

#[derive(Serialize)]
pub struct IncidentBrief {
    id: u64,
    /// Moment of the last record before the crash.
    ts: u64,
}

pub fn incidents(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<IncidentBrief>> {
    let mut v: Vec<_> =
        incident_files(&ctx.paths.dir("blackbox")).into_iter().map(|(id, _)| IncidentBrief { id, ts: id }).collect();
    v.reverse();
    Ok(v)
}

#[derive(Deserialize)]
pub struct IncidentArgs {
    id: u64,
}

#[derive(Serialize, PartialEq, Debug)]
pub struct Clue {
    /// `crit`, `warn` or `info`
    level: &'static str,
    text: Text,
}

#[derive(Serialize)]
pub struct Incident {
    id: u64,
    ts: u64,
    /// Windows also logged the unexpected shutdown.
    confirmed: bool,
    /// Code of the blue screen, when there was one.
    bugcheck: Option<String>,
    clues: Vec<Clue>,
    series: Series,
}

pub fn incident(ctx: &Arc<Ctx>, a: IncidentArgs) -> Res<Incident> {
    let p = ctx.paths.dir("blackbox").join(format!("{}.bin", a.id));
    let (h, mut recs) = ring::load(&p).ok_or_else(|| ApiError::invalid(msg::blackbox_not_found()))?;
    let end = recs.last().map(|r| r.ts).unwrap_or(h.updated_ms);
    recs.retain(|r| r.ts + WINDOW_MS >= end);
    let (confirmed, bugcheck) = windows_view(end);
    Ok(Incident {
        id: a.id,
        ts: end,
        confirmed,
        clues: clues(&recs, bugcheck.is_some()),
        bugcheck,
        series: Series::of(&recs),
    })
}

pub fn delete_incident(ctx: &Arc<Ctx>, a: IncidentArgs) -> Res<()> {
    std::fs::remove_file(ctx.paths.dir("blackbox").join(format!("{}.bin", a.id)))?;
    if let Some(r) = REC.lock().as_mut() {
        r.incident = last_incident(ctx);
    }
    Ok(())
}

/// Looks for event 41, logged on the startup right after the crash.
fn windows_view(end: u64) -> (bool, Option<String>) {
    let x = eventlog::xpath(&[("Microsoft-Windows-Kernel-Power", &[41])], 90);
    let ev = eventlog::query("System", &x, 100).unwrap_or_default();
    let hit = ev.iter().filter(|e| e.ts >= end && e.ts - end < 86_400_000).min_by_key(|e| e.ts);
    let code = hit.and_then(|e| e.data.get("BugcheckCode")?.parse::<u32>().ok()).filter(|c| *c != 0);
    (hit.is_some(), code.map(|c| format!("0x{c:08X}")))
}

/// Notes about the final 2 minutes. They describe what was measured, without claiming the cause.
fn clues(recs: &[Record], bsod: bool) -> Vec<Clue> {
    let Some(end) = recs.last().map(|r| r.ts) else {
        return vec![];
    };
    let tail: Vec<&Record> = recs.iter().filter(|r| r.ts + 120_000 >= end).collect();
    let max = |f| tail.iter().filter_map(|r| r.get(f)).fold(None, |m: Option<f32>, x| Some(m.map_or(x, |m| m.max(x))));
    let last = |f| tail.iter().rev().find_map(|r| r.get(f));
    let mut c = vec![];
    let mut add = |level, text: Text| c.push(Clue { level, text });
    for (f, name, warn, crit) in [
        (Field::CpuTemp, Text::plain("CPU"), 90.0, 97.0),
        (Field::GpuTemp, Text::plain("GPU"), 83.0, 88.0),
        (Field::GpuHotspot, msg::blackbox_hotspot(), 100.0, 107.0),
    ] {
        if let Some(t) = max(f).filter(|t| *t >= warn) {
            let level = if t >= crit { "crit" } else { "warn" };
            add(level, msg::blackbox_hot(name, temp(f64::from(t))));
        }
    }
    if let Some(r) = max(Field::RamLoad).filter(|r| *r >= 95.0) {
        add("warn", msg::blackbox_ram(num(f64::from(r), 0)));
    }
    if let Some(v) = max(Field::VramLoad).filter(|v| *v >= 98.0) {
        add("warn", msg::blackbox_vram(num(f64::from(v), 0)));
    }
    let heavy = last(Field::GpuLoad).is_some_and(|l| l > 80.0) || last(Field::CpuLoad).is_some_and(|l| l > 80.0);
    let hot = c.iter().any(|x| x.level == "crit");
    if heavy && !hot && !bsod {
        c.push(Clue { level: "warn", text: msg::blackbox_heavy() });
    }
    if !heavy && c.is_empty() {
        c.push(Clue { level: "info", text: msg::blackbox_quiet() });
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(ts: u64, f: &[(Field, f32)]) -> Record {
        let mut v = [f32::NAN; FIELDS];
        for (k, x) in f {
            v[*k as usize] = *x;
        }
        Record { ts, v }
    }

    #[test]
    fn an_anomaly_stays_while_it_lasts() {
        const MINUTE: u64 = 60_000;
        let mut r = Recorder::default();
        let mut at = |minute: u64, t: f32| {
            let f: &[(Field, f32)] = if t.is_nan() { &[] } else { &[(Field::GpuTemp, t)] };
            r.push(rec(minute * MINUTE, f));
            r.anomalies.iter().map(|a| (a.ts / MINUTE, a.peak)).collect::<Vec<_>>()
        };
        // Half an hour in the heat: it's still the same event, and it's still there.
        for m in 1..=30 {
            assert_eq!(at(m, 90.0), [(1, 90.0)]);
        }
        // It ended, and leaves the list with the last minutes in which it happened.
        at(31, 60.0);
        assert_eq!(at(45, 60.0), [(1, 90.0)]);
        assert_eq!(at(46, 60.0), []);
        // The card slept in the middle of an event: without a reading, nobody knows if it goes on.
        at(47, 91.0);
        at(48, f32::NAN);
        assert_eq!(at(63, f32::NAN), []);
        assert_eq!(at(64, 92.0), [(64, 92.0)]);
    }

    #[test]
    fn an_anomaly_counts_once_per_event() {
        let mut r = Recorder::default();
        for (i, t) in [80.0, 98.0, 99.5, 96.0, 97.5, 90.0, 98.0].into_iter().enumerate() {
            r.push(rec(1000 + i as u64 * 1000, &[(Field::CpuTemp, t)]));
        }
        assert_eq!(r.anomalies.len(), 2);
        let a = &r.anomalies[0];
        assert_eq!((a.ts, a.kind, a.peak), (2000, AnomalyKind::CpuHot, 99.5));
    }

    #[test]
    fn each_reading_carries_the_state_of_the_recorder() {
        let mut r = Recorder { incident: Some(5000), ..Default::default() };
        r.push(rec(1000, &[(Field::CpuTemp, 98.0)]));
        let now = r.brief(6000);
        assert_eq!((now.recording, now.anomalies, now.recent_incident), (false, 1, Some(5000)));
        assert_eq!(r.brief(5000 + 86_400_000).recent_incident, None, "a crash of the day before is no news");
    }

    /// Windows corrects the clock some time after signing in, for example when the PC also has Linux.
    #[test]
    fn a_clock_set_back_does_not_stop_the_recording() {
        let path = crate::core::paths::temp_dir("bbox-clock").join(FILE);
        let mut r = Recorder { ring: Some(Ring::create(&path, 1, 1, 0).unwrap()), ..Default::default() };
        for i in 0..10 {
            r.push(rec(10_800_000 + i * 1000, &[(Field::CpuTemp, 99.0)]));
        }
        for i in 1..=10 {
            r.push(rec(i * 1000, &[(Field::CpuTemp, 60.0)]));
        }
        assert_eq!((r.recent.len(), r.anomalies.len()), (10, 0), "one chart can't hold two clocks");
        let saved: Vec<u64> = ring::load(&path).unwrap().1.iter().map(|r| r.ts).collect();
        assert_eq!(saved.first(), Some(&1000), "what came before would look like the end of the session");
        assert!(saved.last().is_some_and(|ts| *ts >= 10_000 - FLUSH_MS), "{saved:?}");
    }

    #[test]
    fn keeps_only_fifteen_minutes() {
        let mut r = Recorder::default();
        for i in 0..2000u64 {
            r.push(rec(1 + i * 1000, &[(Field::RamLoad, 50.0)]));
        }
        assert_eq!(r.recent.len(), 901);
    }

    #[test]
    fn restart_by_id_and_by_time() {
        let h = |id, boot_ms| ring::Header { boot_id: id, boot_ms, ..Default::default() };
        assert!(rebooted(&h(5, 1000), 6, 1000));
        assert!(!rebooted(&h(5, 0), 5, 9_000_000));
        assert!(rebooted(&h(0, 0), 5, 9_000_000));
        assert!(!rebooted(&h(0, 1000), 0, 20_000));
    }

    #[test]
    fn clues_describe_what_was_measured() {
        let hot: Vec<_> =
            (0..60).map(|i| rec(1000 * i + 1, &[(Field::CpuTemp, 99.0), (Field::CpuLoad, 100.0)])).collect();
        let c = clues(&hot, false);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].level, "crit");
        let load: Vec<_> =
            (0..60).map(|i| rec(1000 * i + 1, &[(Field::CpuTemp, 70.0), (Field::GpuLoad, 99.0)])).collect();
        assert!(clues(&load, false)[0].text.has("power supply"));
        assert!(clues(&load, true).is_empty());
        let idle = [rec(1, &[(Field::CpuLoad, 3.0)])];
        assert_eq!(clues(&idle, false)[0].level, "info");
        assert!(clues(&[], false).is_empty());
    }

    #[test]
    fn a_crash_keeps_the_record_and_a_clean_exit_does_not() {
        use crate::core::paths::{temp_dir, Paths};
        let ctx = Ctx::new(Paths::at(temp_dir("bbox")));
        let write = |clean: bool, id: u32| {
            let mut r = Ring::create(&ctx.paths.file(FILE), 1, 1, id).unwrap();
            r.append(&[rec(5000, &[(Field::CpuTemp, 60.0)])]).unwrap();
            if clean {
                r.mark_clean().unwrap();
            }
        };
        // Without BootId in the registry (Wine), the comparison falls back to the startup time.
        write(true, 0);
        preserve_crash(&ctx);
        assert_eq!(incidents(&ctx, ()).unwrap().len(), 0);
        write(false, 0);
        preserve_crash(&ctx);
        let l = incidents(&ctx, ()).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(last_incident(&ctx), Some(l[0].id));
        let i = incident(&ctx, IncidentArgs { id: l[0].id }).unwrap();
        assert_eq!(i.ts, 5000);
        assert_eq!(i.series.cpu_temp, vec![Some(60.0)]);
        delete_incident(&ctx, IncidentArgs { id: l[0].id }).unwrap();
        assert_eq!(incidents(&ctx, ()).unwrap().len(), 0);
        assert_eq!(last_incident(&ctx), None);
    }
}
