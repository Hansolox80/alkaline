//! Continuous ping to several targets. It only exists while the screen is open.

use super::Stats;
use crate::core::config::PingTarget;
use crate::core::ip::{self, Echo, Pinger};
use crate::core::lease::Leased;
use crate::core::win::now_ms;
use crate::core::{Ctx, Res};
use crate::i18n::Text;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_millis(1000);
const KEEP: usize = 300;

#[derive(Default)]
struct Track {
    ip: Option<String>,
    /// Some servers ignore ping; in that case the time to open a TCP connection counts.
    tcp: bool,
    error: Option<Text>,
    v: VecDeque<(u64, Option<f64>)>,
}

struct Live {
    targets: Vec<PingTarget>,
    tracks: Vec<Arc<Mutex<Track>>>,
    stop: Arc<AtomicBool>,
}

static LIVE: Leased<Live> = Leased::new(Duration::from_secs(5));

impl Live {
    fn start(targets: Vec<PingTarget>) -> Res<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let mut tracks = vec![];
        for t in &targets {
            let tr = Arc::new(Mutex::new(Track::default()));
            let (a, s, host) = (tr.clone(), stop.clone(), t.host.clone());
            std::thread::Builder::new().name("ping".into()).spawn(move || run(&host, &a, &s))?;
            tracks.push(tr);
        }
        Ok(Self { targets, tracks, stop })
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn run(host: &str, track: &Mutex<Track>, stop: &AtomicBool) {
    let pause = |d: Duration| {
        let end = Instant::now() + d;
        while Instant::now() < end && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(50).min(end.saturating_duration_since(Instant::now())));
        }
        !stop.load(Ordering::Relaxed)
    };
    let to = loop {
        match ip::resolve(host) {
            Ok(ip) => {
                let mut t = track.lock();
                t.error = None;
                t.ip = Some(ip.to_string());
                break ip;
            }
            Err(e) => track.lock().error = Some(e.message),
        }
        if !pause(Duration::from_secs(5)) {
            return;
        }
    };
    let Ok(p) = Pinger::new() else { return };
    let (mut tcp, mut misses, mut answered) = (false, 0, false);
    let mut next = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        let r = if tcp { ip::tcp_ping(to, 443, Duration::from_secs(1)) } else { p.ping(to, 64, 1000) };
        let ms = match r {
            Echo::Reply(ms) => Some(ms),
            _ => None,
        };
        answered |= ms.is_some();
        misses = if ms.is_some() { 0 } else { misses + 1 };
        if !tcp && !answered && misses >= 3 && ip::tcp_ping(to, 443, Duration::from_secs(1)) != Echo::Lost {
            tcp = true;
            let mut t = track.lock();
            t.tcp = true;
            // The refused ping attempts aren't packet loss.
            t.v.clear();
        } else {
            let mut t = track.lock();
            if t.v.len() == KEEP {
                t.v.pop_front();
            }
            t.v.push_back((now_ms(), ms));
        }
        next = (next + EVERY).max(Instant::now());
        if !pause(next.saturating_duration_since(Instant::now())) {
            return;
        }
    }
}

#[derive(Serialize)]
pub struct Line {
    name: String,
    host: String,
    ip: Option<String>,
    tcp: bool,
    error: Option<Text>,
    now: Option<f64>,
    stats: Stats,
    ts: Vec<u64>,
    ms: Vec<Option<f64>>,
}

pub fn ping_status(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Line>> {
    let c = ctx.config();
    if LIVE.peek().is_some_and(|l| l.targets != c.ping_targets) {
        LIVE.release();
    }
    let l = LIVE.get(|| Live::start(c.ping_targets.clone()))?;
    Ok(l.targets
        .iter()
        .zip(&l.tracks)
        .map(|(t, tr)| {
            let tr = tr.lock();
            let ms: Vec<Option<f64>> = tr.v.iter().map(|x| x.1).collect();
            Line {
                name: t.name.clone(),
                host: t.host.clone(),
                ip: tr.ip.clone(),
                tcp: tr.tcp,
                error: tr.error.clone(),
                now: ms.last().copied().flatten(),
                stats: Stats::of(&ms),
                ts: tr.v.iter().map(|x| x.0).collect(),
                ms,
            }
        })
        .collect())
}

pub fn stop() {
    LIVE.release();
}
