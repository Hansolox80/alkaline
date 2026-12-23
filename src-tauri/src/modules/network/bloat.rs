//! Bufferbloat: how much the latency goes up when the connection is under heavy use.
//!
//! It downloads and uploads random data on Cloudflare's public speed test service while measuring the ping.

use super::Stats;
use crate::core::http::Client;
use crate::core::ip::{self, Pinger};
use crate::core::worker::{Status, Worker};
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Key, Text};
use serde::Serialize;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

const SERVER: &str = "https://speed.cloudflare.com";
const TARGET: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);
const IDLE: Duration = Duration::from_secs(5);
const LOAD: Duration = Duration::from_secs(10);
/// The first seconds of load are TCP acceleration and stay out of the speed.
const RAMP: Duration = Duration::from_secs(2);
/// The pings leave at this pace without waiting for the previous answer: one at a time, the measurements would get
/// sparse exactly when the connection gets worse.
const PING_EVERY: Duration = Duration::from_millis(100);
/// After this the packet counts as lost.
const PING_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Idle,
    Download,
    Upload,
    Done,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Sample {
    /// ms since the start of the test.
    t: u64,
    ms: Option<f64>,
    phase: Phase,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Grade {
    grade: &'static str,
    /// Increase in latency in ms: downloading and uploading. `None` = most packets were lost.
    down: Option<f64>,
    up: Option<f64>,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    phase: Phase,
    progress: f64,
    samples: Vec<Sample>,
    idle: Stats,
    down: Stats,
    up: Stats,
    /// Bits per second.
    down_bps: Option<f64>,
    up_bps: Option<f64>,
    data_used: u64,
    grade: Option<Grade>,
    wifi: bool,
    error: Option<Text>,
}

static W: LazyLock<Worker<State>> = LazyLock::new(Default::default);

pub fn bloat_start(_: &Arc<Ctx>, _: ()) -> Res<()> {
    W.start("bufferbloat", State::default(), |w| {
        if let Err(e) = run(w) {
            w.update(|s| s.error = Some(e.message));
        }
    })
}

pub fn bloat_status(_: &Arc<Ctx>, _: ()) -> Res<Status<State>> {
    Ok(W.status())
}

pub fn bloat_stop(_: &Arc<Ctx>, _: ()) -> Res<()> {
    W.stop();
    Ok(())
}

fn run(w: &'static Worker<State>) -> Res<()> {
    let a = ip::default_adapter().ok_or_else(|| ApiError::new(msg::net_offline()))?;
    w.update(|s| s.wifi = a.kind == "wifi");
    // Fails early if there is no internet, before opening the load connections.
    let r = Client::new(SERVER, 8000)?.request("GET", "/__down?bytes=1000", "", &[])?;
    if r.status >= 400 {
        return Err(ApiError::new(msg::bloat_refused()));
    }
    with_pings(w, ping, || phases(w))?;
    w.update(|s| {
        // Again, now with the answers that arrived after the end of each phase.
        [s.idle, s.down, s.up] = [Phase::Idle, Phase::Download, Phase::Upload].map(|p| phase_stats(&s.samples, p));
        s.phase = Phase::Done;
        s.progress = 1.0;
        s.grade = grade(&s.idle, &s.down, &s.up);
        if s.grade.is_none() {
            s.error = Some(if s.idle.lost == s.idle.sent { Key::bloat_ping_blocked } else { Key::bloat_lossy }.into());
        }
    });
    Ok(())
}

fn ping() -> Option<f64> {
    Pinger::new().ok()?.ping(TARGET, 64, PING_TIMEOUT.as_millis() as u32).ms()
}

/// Runs `work` with a ping every `PING_EVERY` alongside it. There are several queues, each with one ping per
/// `PING_TIMEOUT`: together they keep the pace even if no answer comes.
fn with_pings<R>(w: &Worker<State>, ping: fn() -> Option<f64>, work: impl FnOnce() -> R) -> R {
    /// Ends the queues even if `work` panics.
    struct Finish<'a>(&'a AtomicBool);
    impl Drop for Finish<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let start = Instant::now();
    let end = AtomicBool::new(false);
    let lane = |i: u32| {
        let mut next = start + PING_EVERY * i;
        while !end.load(Ordering::Relaxed) {
            let wait = next.saturating_duration_since(Instant::now());
            if !wait.is_zero() {
                std::thread::park_timeout(wait);
                continue;
            }
            let (t, phase) = (start.elapsed().as_millis() as u64, w.update(|s| s.phase));
            let ms = ping();
            // The answers arrive out of order; the list stays in the order they were sent.
            w.update(|s| s.samples.insert(s.samples.partition_point(|x| x.t <= t), Sample { t, ms, phase }));
            next = (next + PING_TIMEOUT).max(Instant::now());
        }
    };
    std::thread::scope(|sc| {
        let finish = Finish(&end);
        let lane = &lane;
        let lanes: Vec<_> = (0..(PING_TIMEOUT.as_millis() / PING_EVERY.as_millis()) as u32)
            .map(|i| sc.spawn(move || lane(i)))
            .collect();
        let r = work();
        drop(finish);
        lanes.iter().for_each(|l| l.thread().unpark());
        r
    })
}

fn phase_stats(samples: &[Sample], p: Phase) -> Stats {
    let mut v = samples.iter().filter(|x| x.phase == p).peekable();
    // Discards the acceleration at the start of each load phase.
    let ramp = if p == Phase::Idle { 0 } else { RAMP.as_millis() as u64 };
    let from = v.peek().map_or(0, |x| x.t + ramp);
    Stats::of(&v.filter(|x| x.t >= from).map(|x| x.ms).collect::<Vec<_>>())
}

fn phases(w: &'static Worker<State>) -> Res<()> {
    let cancelled = || ApiError::new(msg::bloat_canceled());
    let total = (IDLE + LOAD * 2).as_secs_f64();
    let begin = Instant::now();
    let tick = || w.update(|s| s.progress = (begin.elapsed().as_secs_f64() / total).min(0.99));
    let until = Instant::now() + IDLE;
    while Instant::now() < until {
        if !w.sleep(Duration::from_millis(100)) {
            return Err(cancelled());
        }
        tick();
    }
    w.update(|s| s.idle = phase_stats(&s.samples, Phase::Idle));
    for (phase, streams) in [(Phase::Download, 6), (Phase::Upload, 4)] {
        w.update(|s| s.phase = phase);
        let bps = load(w, phase, streams, &tick)?;
        w.update(|s| {
            let st = phase_stats(&s.samples, phase);
            if phase == Phase::Download {
                s.down = st;
                s.down_bps = bps;
            } else {
                s.up = st;
                s.up_bps = bps;
            }
        });
        if w.cancelled() {
            return Err(cancelled());
        }
    }
    Ok(())
}

/// Keeps the connection busy with several transfers in parallel and returns the sustained speed.
fn load(w: &'static Worker<State>, phase: Phase, streams: usize, tick: &dyn Fn()) -> Res<Option<f64>> {
    let bytes = AtomicU64::new(0);
    let t0 = Instant::now();
    let live = || t0.elapsed() < LOAD && !w.cancelled();
    let (mut at_ramp, mut measured) = (0, None);
    std::thread::scope(|sc| {
        for _ in 0..streams {
            sc.spawn(|| {
                let Ok(c) = Client::new(SERVER, 5000) else { return };
                let mut buf = vec![0u8; 64 << 10];
                // Pseudorandom content: repeated data would be compressed along the way.
                let mut x = 0x9E37_79B9u32;
                buf.iter_mut().for_each(|b| {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    *b = x as u8;
                });
                while live() {
                    let count = |n: usize| {
                        bytes.fetch_add(n as u64, Ordering::Relaxed);
                        live()
                    };
                    let ok = if phase == Phase::Download {
                        download(&c, &mut buf, count)
                    } else {
                        c.upload("/__up", 10_000_000, &buf, count).is_ok()
                    };
                    if !ok && live() {
                        std::thread::sleep(Duration::from_millis(300));
                    }
                }
            });
        }
        while live() {
            std::thread::sleep(Duration::from_millis(100));
            let n = bytes.load(Ordering::Relaxed);
            if t0.elapsed() < RAMP {
                at_ramp = n;
            } else {
                measured = Some((n - at_ramp) as f64 * 8.0 / (t0.elapsed() - RAMP).as_secs_f64().max(0.1));
            }
            tick();
        }
    });
    let n = bytes.load(Ordering::Relaxed);
    w.update(|s| s.data_used += n);
    if n == 0 && !w.cancelled() {
        return Err(ApiError::new(msg::bloat_no_answer()));
    }
    Ok(measured.filter(|v| *v > 0.0))
}

fn download(c: &Client, buf: &mut [u8], mut count: impl FnMut(usize) -> bool) -> bool {
    let Ok(mut r) = c.request("GET", "/__down?bytes=25000000", "", &[]) else { return false };
    if r.status >= 400 {
        return false;
    }
    loop {
        match r.read(buf) {
            Ok(0) => return true,
            Ok(n) if count(n) => {}
            Ok(_) => return true,
            Err(_) => return false,
        }
    }
}

/// Same scale as the public bufferbloat tests: increase of the median latency under load.
fn grade(idle: &Stats, down: &Stats, up: &Stats) -> Option<Grade> {
    let base = idle.median?;
    let [down, up] = [down, up].map(|s| s.median.map(|m| (m - base).max(0.0)));
    let g = match down.unwrap_or(f64::MAX).max(up.unwrap_or(f64::MAX)) {
        v if v < 5.0 => "A+",
        v if v < 30.0 => "A",
        v if v < 60.0 => "B",
        v if v < 200.0 => "C",
        v if v < 400.0 => "D",
        _ => "F",
    };
    Some(Grade { grade: g, down, up })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graded_by_the_worst_direction() {
        let s = |m| Stats { median: Some(m), ..Default::default() };
        let g = |d, u| grade(&s(10.0), &s(d), &s(u)).unwrap().grade;
        assert_eq!(g(12.0, 13.0), "A+");
        assert_eq!(g(12.0, 45.0), "B");
        assert_eq!(g(300.0, 10.0), "D");
        assert_eq!(g(500.0, 10.0), "F");
        assert_eq!(g(5.0, 8.0), "A+");
        assert!(grade(&Stats::default(), &s(1.0), &s(1.0)).is_none());
        // Losing most of the packets while uploading is the worst result, not a test without a grade.
        let g = grade(&s(10.0), &s(12.0), &Stats::default()).unwrap();
        assert_eq!((g.grade, g.down, g.up), ("F", Some(2.0), None));
    }

    #[test]
    fn each_phase_without_the_acceleration() {
        let of = |phase, t, ms| Sample { t, ms, phase };
        let v = [
            of(Phase::Idle, 0, Some(10.0)),
            of(Phase::Idle, 100, None),
            of(Phase::Download, 5000, Some(900.0)),
            of(Phase::Download, 6999, Some(900.0)),
            of(Phase::Download, 7000, Some(50.0)),
        ];
        let idle = phase_stats(&v, Phase::Idle);
        assert_eq!((idle.sent, idle.lost), (2, 1));
        assert_eq!(phase_stats(&v, Phase::Download).median, Some(50.0));
        assert_eq!(phase_stats(&v, Phase::Upload).sent, 0);
    }

    #[test]
    fn the_pace_does_not_depend_on_the_answers() {
        static W: LazyLock<Worker<State>> = LazyLock::new(Default::default);
        let slow = || {
            std::thread::sleep(Duration::from_millis(700));
            Some(700.0)
        };
        with_pings(&W, slow, || std::thread::sleep(Duration::from_millis(1500)));
        let s = W.get().samples;
        // One at a time, there would be three.
        assert!(s.len() >= 8, "{}", s.len());
        assert!(s.is_sorted_by_key(|x| x.t));
    }
}
