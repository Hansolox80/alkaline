//! DPC latency detector: measures how long the drivers hold the CPU.
//!
//! With Admin, the kernel events give the exact duration of each DPC and interrupt, by driver. Without Admin, a thread
//! with maximum priority measures the real delay in waking up, which is the effect noticed in audio and games.

mod hints;

use crate::core::etw::{Event, Session};
use crate::core::kmods::Modules;
use crate::core::lease::Leased;
use crate::core::win::{file_info, now_ms, qpc, qpc_freq, Handle};
use crate::core::{Ctx, Res};
use crate::i18n::{msg, Key};
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use windows::core::GUID;
use windows::Win32::System::Diagnostics::Etw::{EVENT_TRACE_FLAG, EVENT_TRACE_FLAG_DPC, EVENT_TRACE_FLAG_INTERRUPT};
use windows::Win32::System::Threading::*;

const PERF_INFO: GUID = GUID::from_u128(0xce1dbfb4_137e_4da6_87b0_3f59aa102cbc);
/// Each point of the chart, and how many are kept.
const SLOT_MS: i64 = 500;
const KEEP: usize = 240;
/// Windows delivers the events in batches, about once per second. A point only shows up after receiving its own.
const BATCH_MS: i64 = 2000;

#[derive(Clone, Copy, Default)]
struct Stat {
    count: u64,
    total_us: f64,
    max_us: f64,
}

impl Stat {
    fn add(&mut self, us: f64) {
        self.count += 1;
        self.total_us += us;
        self.max_us = self.max_us.max(us);
    }
}

#[derive(Clone, Copy, Default)]
struct Peak {
    dpc: f64,
    isr: f64,
    wake: f64,
}

struct Acc {
    started_ms: u64,
    /// Windows counter at the start, in ms. What happened before the reset doesn't count, even if it's delivered later.
    since: i64,
    /// By address of the routine; the name of the driver is only resolved in the query.
    dpc: HashMap<u64, Stat>,
    isr: HashMap<u64, Stat>,
    max: Peak,
    over_1ms: u64,
    /// Number of the first interval of `series`; the others are consecutive.
    first: i64,
    series: VecDeque<Peak>,
}

/// Reading of the Windows counter in milliseconds.
fn ms(at: i64) -> i64 {
    (at as i128 * 1000 / qpc_freq() as i128) as i64
}

/// Number of the chart interval that contains a moment, in ms of the counter.
fn slot(ms: i64) -> i64 {
    ms / SLOT_MS
}

impl Acc {
    fn new() -> Self {
        let since = ms(qpc());
        Self {
            started_ms: now_ms(),
            since,
            dpc: HashMap::new(),
            isr: HashMap::new(),
            max: Peak::default(),
            over_1ms: 0,
            first: slot(since),
            series: VecDeque::new(),
        }
    }

    fn peak(&mut self, slot: i64) -> Option<&mut Peak> {
        // After a long sleep, everything there was has already left the chart.
        if slot - self.first > 2 * KEEP as i64 {
            self.series.clear();
            self.first = slot;
        }
        while self.first + (self.series.len() as i64) <= slot {
            self.series.push_back(Peak::default());
            if self.series.len() > KEEP {
                self.series.pop_front();
                self.first += 1;
            }
        }
        self.series.get_mut(usize::try_from(slot - self.first).ok()?)
    }

    fn event(&mut self, at: i64, isr: bool, routine: u64, us: f64) {
        if at < self.since {
            return;
        }
        if let Some(p) = self.peak(slot(at)) {
            let v = if isr { &mut p.isr } else { &mut p.dpc };
            *v = v.max(us);
        }
        let (map, max) = if isr { (&mut self.isr, &mut self.max.isr) } else { (&mut self.dpc, &mut self.max.dpc) };
        map.entry(routine).or_default().add(us);
        *max = max.max(us);
        self.over_1ms += (us >= 1000.0) as u64;
    }

    fn wake(&mut self, slot: i64, us: f64) {
        if let Some(p) = self.peak(slot) {
            p.wake = p.wake.max(us);
            self.max.wake = self.max.wake.max(us);
        }
    }

    /// Intervals already complete at the moment `now`, with the end of each one in Unix ms.
    fn done(&self, now: i64) -> Vec<(u64, Peak)> {
        let ready = usize::try_from(slot(now) - self.first).unwrap_or(0);
        let end = |i: usize| (self.first + i as i64 + 1) * SLOT_MS - self.since;
        self.series.iter().take(ready).enumerate().map(|(i, p)| (self.started_ms + end(i) as u64, *p)).collect()
    }
}

struct Live {
    acc: Arc<Mutex<Acc>>,
    stop: Arc<AtomicBool>,
    etw: Option<Session>,
    modules: Modules,
}

impl Live {
    fn start() -> Res<Self> {
        let acc = Arc::new(Mutex::new(Acc::new()));
        let sink = acc.clone();
        let us = 1e6 / qpc_freq() as f64;
        let flags = EVENT_TRACE_FLAG(EVENT_TRACE_FLAG_DPC.0 | EVENT_TRACE_FLAG_INTERRUPT.0);
        let etw = Session::kernel("dpc", flags, move |e| {
            if let Some((isr, routine, t)) = decode(e, us) {
                sink.lock().event(ms(e.qpc), isr, routine, t);
            }
        });
        // Without the Windows events there is still our own measurement; the screen explains what is missing.
        let etw = etw.ok();
        let modules = if etw.is_some() { Modules::load() } else { Modules::from_list(vec![]) };
        let stop = Arc::new(AtomicBool::new(false));
        let (a, s) = (acc.clone(), stop.clone());
        std::thread::Builder::new().name("latency".into()).spawn(move || probe(&a, &s))?;
        Ok(Self { acc, stop, etw, modules })
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// `(is an interrupt, address of the routine, duration in µs)`
fn decode(e: &Event, us_per_tick: f64) -> Option<(bool, u64, f64)> {
    if e.provider != PERF_INFO {
        return None;
    }
    let isr = match e.opcode {
        66 | 68 | 69 => false,
        67 => true,
        _ => return None,
    };
    let ticks = e.qpc.checked_sub(e.read::<i64>(0)?)?;
    // Discards an inconsistent clock instead of showing a false spike.
    if !(0..=10_000_000).contains(&ticks) {
        return None;
    }
    Some((isr, e.read::<u64>(8)?, ticks as f64 * us_per_tick))
}

/// How late the thread woke up, from what a wait of 1 ms took. Past a second it wasn't a driver: the PC was asleep.
fn delay(waited_us: f64) -> Option<f64> {
    (waited_us < 1e6).then(|| (waited_us - 1000.0).max(0.0))
}

/// Asks to wake up every 1 ms and measures the delay. It also closes the intervals of the chart.
fn probe(acc: &Mutex<Acc>, stop: &AtomicBool) {
    let us = 1e6 / qpc_freq() as f64;
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let timer = CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)
            .or_else(|_| CreateWaitableTimerExW(None, None, 0, TIMER_ALL_ACCESS.0));
        let Ok(timer) = timer.map(Handle) else { return };
        let (mut open, mut peak) = (slot(ms(qpc())), 0f64);
        while !stop.load(Ordering::Relaxed) {
            let due = -10_000i64;
            let t0 = qpc();
            if SetWaitableTimer(timer.raw(), &due, 0, None, None, false).is_err() {
                return;
            }
            WaitForSingleObject(timer.raw(), 100);
            let now = qpc();
            peak = delay((now - t0) as f64 * us).map_or(peak, |late| peak.max(late));
            if slot(ms(now)) != open {
                acc.lock().wake(open, peak);
                (open, peak) = (slot(ms(now)), 0.0);
            }
        }
    }
}

static LIVE: Leased<Live> = Leased::new(Duration::from_secs(5));

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Driver {
    name: String,
    description: Option<String>,
    company: Option<String>,
    count: u64,
    max_us: f64,
    avg_us: f64,
    total_ms: f64,
    /// What to do when this driver is the culprit.
    hint: Option<Key>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Series {
    ts: Vec<u64>,
    /// Empty without Admin.
    dpc: Vec<f64>,
    isr: Vec<f64>,
    wake: Vec<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// There are kernel events (Full Mode) or only the delay measurement.
    detailed: bool,
    elapsed_ms: u64,
    max_dpc_us: Option<f64>,
    max_isr_us: Option<f64>,
    max_wake_us: f64,
    over1ms: Option<u64>,
    dpc_pct: f64,
    isr_pct: f64,
    level: Level,
    series: Series,
    drivers: Vec<Driver>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Measuring,
    Great,
    Good,
    Warn,
    Bad,
}

const SETTLE_MS: u64 = 20_000;

/// Usual limits for real-time audio: buffers of 2 to 5 ms tolerate routines of up to about 1 ms.
fn classify(elapsed_ms: u64, dpc: Option<f64>, wake: f64) -> Level {
    let (v, [great, good, warn]) = match dpc {
        Some(d) => (d, [500.0, 1000.0, 2000.0]),
        None => (wake, [1000.0, 2000.0, 4000.0]),
    };
    match v {
        // A problem shows up right away; to say that everything is fine, it has to be watched for a while.
        v if v < good && elapsed_ms < SETTLE_MS => Level::Measuring,
        v if v < great => Level::Great,
        v if v < good => Level::Good,
        v if v < warn => Level::Warn,
        _ => Level::Bad,
    }
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let live = LIVE.get(Live::start)?;
    let s = ctx.hub.latest();
    let detailed = live.etw.is_some();
    let (elapsed_ms, max, over, series, stats) = {
        let a = live.acc.lock();
        let late = if detailed { BATCH_MS } else { 0 };
        let stats: Vec<(u64, Stat)> = a.dpc.iter().chain(&a.isr).map(|(k, v)| (*k, *v)).collect();
        let now = ms(qpc());
        ((now - a.since) as u64, a.max, a.over_1ms, a.done(now - late), stats)
    };
    let col = |f: fn(&Peak) -> f64| series.iter().map(|(_, p)| f(p)).collect::<Vec<_>>();
    let worst = max.dpc.max(max.isr);
    Ok(Status {
        detailed,
        elapsed_ms,
        max_dpc_us: detailed.then_some(max.dpc),
        max_isr_us: detailed.then_some(max.isr),
        max_wake_us: max.wake,
        over1ms: detailed.then_some(over),
        dpc_pct: s.cpu.dpc as f64,
        isr_pct: s.cpu.isr as f64,
        level: classify(elapsed_ms, detailed.then_some(worst), max.wake),
        series: Series {
            ts: series.iter().map(|(t, _)| *t).collect(),
            dpc: if detailed { col(|p| p.dpc) } else { vec![] },
            isr: if detailed { col(|p| p.isr) } else { vec![] },
            wake: col(|p| p.wake),
        },
        drivers: by_driver(&live.modules, stats),
    })
}

fn by_driver(mods: &Modules, stats: Vec<(u64, Stat)>) -> Vec<Driver> {
    let mut by: HashMap<(String, String), Stat> = HashMap::new();
    for (addr, s) in stats {
        let key = mods
            .find(addr)
            .map(|m| (m.name.clone(), m.path.clone()))
            .unwrap_or_else(|| (msg::name_unknown().to_string(), String::new()));
        let e = by.entry(key).or_default();
        e.count += s.count;
        e.total_us += s.total_us;
        e.max_us = e.max_us.max(s.max_us);
    }
    let mut v: Vec<Driver> = by
        .into_iter()
        .map(|((name, path), s)| {
            let info = if path.is_empty() { Default::default() } else { describe(&path) };
            Driver {
                hint: hints::hint(&name),
                description: info.description,
                company: info.company,
                count: s.count,
                max_us: s.max_us,
                avg_us: s.total_us / s.count.max(1) as f64,
                total_ms: s.total_us / 1000.0,
                name,
            }
        })
        .collect();
    v.sort_by(|a, b| b.max_us.total_cmp(&a.max_us));
    v.truncate(30);
    v
}

/// Reading the file version is slow and it doesn't change while running.
fn describe(path: &str) -> crate::core::win::FileInfo {
    static CACHE: Mutex<Option<HashMap<String, crate::core::win::FileInfo>>> = Mutex::new(None);
    let mut c = CACHE.lock();
    c.get_or_insert_with(HashMap::new).entry(path.to_string()).or_insert_with(|| file_info(path)).clone()
}

/// Resets the totals without interrupting the session.
pub fn reset(_: &Arc<Ctx>, _: ()) -> Res<()> {
    if let Some(l) = LIVE.peek() {
        *l.acc.lock() = Acc::new();
    }
    Ok(())
}

pub fn stop() {
    LIVE.release();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::kmods::Module;
    use crate::core::shake;

    fn ev(opcode: u8, qpc: i64, data: &[u8]) -> Event<'_> {
        Event { provider: PERF_INFO, id: 0, opcode, pid: 0, qpc, cpu: 0, is_32bit: false, data }
    }

    #[test]
    fn decodes_dpc_and_isr() {
        let mut d = 1000i64.to_le_bytes().to_vec();
        d.extend(0xFFFF_F800_1234_0000u64.to_le_bytes());
        // 10 MHz: 5000 cycles = 500 µs
        assert_eq!(decode(&ev(68, 6000, &d), 0.1), Some((false, 0xFFFF_F800_1234_0000, 500.0)));
        assert!(decode(&ev(67, 6000, &d), 0.1).unwrap().0);
        assert_eq!(decode(&ev(50, 6000, &d), 0.1), None);
        assert_eq!(decode(&ev(68, 10, &d), 0.1), None);
        assert_eq!(decode(&ev(68, 6000, &d[..10]), 0.1), None);
    }

    #[test]
    fn groups_by_driver_and_sorts_by_the_worst() {
        let m = |base, name: &str| Module { base, name: name.into(), path: String::new() };
        let mods = Modules::from_list(vec![m(0x1000, "ndis.sys"), m(0x9000, "nvlddmkm.sys")]);
        let s = |count, total_us, max_us| Stat { count, total_us, max_us };
        let d = by_driver(
            &mods,
            vec![(0x1010, s(10, 100.0, 30.0)), (0x1020, s(10, 300.0, 80.0)), (0x9001, s(1, 900.0, 900.0))],
        );
        assert_eq!((d[0].name.as_str(), d[0].max_us), ("nvlddmkm.sys", 900.0));
        assert_eq!((d[1].count, d[1].max_us, d[1].avg_us), (20, 80.0, 20.0));
        assert!(d[0].hint.is_some());
    }

    #[test]
    fn classifies() {
        assert_eq!(classify(1000, Some(9.0), 0.0), Level::Measuring);
        assert_eq!(classify(6000, Some(120.0), 0.0), Level::Measuring);
        assert_eq!(classify(26_000, Some(120.0), 9e9), Level::Great);
        assert_eq!(classify(6000, Some(1500.0), 0.0), Level::Warn);
        assert_eq!(classify(26_000, None, 900.0), Level::Great);
        assert_eq!(classify(6000, None, 9000.0), Level::Bad);
    }

    #[test]
    fn each_event_goes_into_the_interval_when_it_happened() {
        let mut a = Acc::new();
        let start = (slot(a.since) + 1) * SLOT_MS;
        // A batch with two seconds of events, delivered at once, after our own measurement.
        a.wake(slot(start + 3 * SLOT_MS), 50.0);
        for (i, us) in [10.0, 20.0, 1500.0, 40.0].into_iter().enumerate() {
            a.event(start + i as i64 * SLOT_MS, false, 7, us);
        }
        a.event(start, true, 9, 5.0);
        // It happened before the reset and arrived later.
        a.event(a.since - 1, false, 7, 9000.0);
        let done = a.done(start + 4 * SLOT_MS);
        let n = done.len();
        assert_eq!(done[n - 4..].iter().map(|x| x.1.dpc).collect::<Vec<_>>(), [10.0, 20.0, 1500.0, 40.0]);
        assert_eq!((done[n - 4].1.isr, done[n - 1].1.wake), (5.0, 50.0));
        assert!(done.windows(2).all(|w| w[1].0 - w[0].0 == 500), "{:?}", done.iter().map(|d| d.0).collect::<Vec<_>>());
        assert_eq!((a.max.dpc, a.over_1ms, a.dpc[&7].count), (1500.0, 1, 4));
        // The open interval doesn't show up yet.
        assert_eq!(a.done(start + 3 * SLOT_MS).len(), n - 1);
        // A night asleep: starts over, without creating an interval for every half second.
        a.wake(slot(start) + 100_000, 1.0);
        assert_eq!(a.series.len(), 1);
        for i in 0..KEEP as i64 + 50 {
            a.wake(slot(start) + 100_000 + i, 1.0);
        }
        assert_eq!(a.series.len(), KEEP);
    }

    #[test]
    fn a_night_asleep_is_not_a_delay() {
        assert_eq!(delay(1500.0), Some(500.0));
        // The timer of Windows sometimes ends a little early.
        assert_eq!(delay(900.0), Some(0.0));
        assert_eq!(delay(400_000.0), Some(399_000.0));
        assert_eq!(delay(8.0 * 3600.0 * 1e6), None);
    }

    #[test]
    fn measures_without_admin_and_stops_when_released() {
        let l = Live::start().unwrap();
        assert!(crate::core::until(20, || !l.acc.lock().done(ms(qpc())).is_empty()));
        let stop = l.stop.clone();
        drop(l);
        assert!(stop.load(Ordering::Relaxed));
    }

    #[test]
    fn a_damaged_event_stops_nothing() {
        let good = [1000i64.to_le_bytes(), 0xFFFF_F800_1234_0000u64.to_le_bytes()].concat();
        let sane = |b: &[u8], qpc| decode(&ev(68, qpc, b), 0.1).is_none_or(|(_, _, us)| (0.0..=1e6).contains(&us));
        shake::bytes(&good, |b| assert!([i64::MIN, 0, 2000, i64::MAX].into_iter().all(|qpc| sane(b, qpc))));
    }
}
