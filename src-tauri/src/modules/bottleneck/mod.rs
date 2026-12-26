//! Bottleneck detector: what limits the FPS now and throughout a match.

mod verdict;

use crate::core::fmt::num;
use crate::core::frametimes::{smoothness, steady, Smoothness};
use crate::core::lease::Leased;
use crate::core::outcome::span;
use crate::core::paths::{read_json, write_json};
use crate::core::procs::ThreadSampler;
use crate::core::providers::gpu::GpuLive;
use crate::core::providers::Limit;
use crate::core::sys::display;
use crate::core::telemetry::{Fps, Snapshot};
use crate::core::win::{self, now_ms};
use crate::core::worker::{Status as JobStatus, Worker};
use crate::core::{fps, ApiError, Ctx, Res, SensorValue};
use crate::i18n::{msg, Key, Text};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use verdict::{explain, judge, tips, Reading, Verdict};

const FILE: &str = "bottleneck.json";
const KEEP: usize = 30;
/// Time for the person to open or go back to the game after clicking start.
const WAIT: Duration = Duration::from_secs(180);
/// Fewer readings than this don't support a conclusion.
const MIN_SAMPLES: usize = 10;

/// Remembers the last program used and its threads between one request and the next.
#[derive(Default)]
struct Watch {
    pid: Option<u32>,
    name: String,
    threads: ThreadSampler,
    thread: Option<f64>,
    at: Option<Instant>,
}

impl Watch {
    fn update(&mut self) {
        if self.at.is_some_and(|t| t.elapsed() < Duration::from_millis(700)) {
            return;
        }
        self.at = Some(Instant::now());
        if let Some(p) = fps::foreground() {
            if self.pid != Some(p) {
                self.name = fps::process_name(p).unwrap_or_default();
                self.pid = Some(p);
            }
        }
        self.thread = self.pid.and_then(|p| self.threads.sample(p));
        // The program closed: without a name, there is nothing to analyze.
        if self.pid.is_some_and(|p| fps::process_name(p).is_none_or(|n| n != self.name)) {
            *self = Self { at: self.at, ..Default::default() };
        }
    }
}

static NOW: Leased<Mutex<Watch>> = Leased::new(Duration::from_secs(6));
static JOB: LazyLock<Worker<Session>> = LazyLock::new(Worker::default);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Now {
    /// Program in the foreground, or the last one that was, while it stays open.
    process: Option<String>,
    fps: Option<Fps>,
    fps_error: Option<ApiError>,
    /// Card that the reading is about.
    gpu: Option<String>,
    /// Busiest thread of the program, in % of one core.
    thread: Option<f64>,
    monitor_hz: Option<u32>,
    verdict: Verdict,
    text: Text,
    tips: &'static [Key],
}

/// The card where the game is. On a laptop with two, it can be on either of them: the main one, unless the other works
/// clearly more.
fn busiest(s: &Snapshot) -> Option<&GpuLive> {
    const CLEARLY: f64 = 15.0;
    let load = |g: &GpuLive| g.load.get();
    let main = s.gpu();
    let floor = main.and_then(load).map_or(0.0, |l| l + CLEARLY);
    let other = s.gpus.iter().filter(|g| load(g).is_some_and(|l| l >= floor));
    other.max_by(|a, b| load(a).unwrap_or(0.0).total_cmp(&load(b).unwrap_or(0.0))).or(main)
}

fn reading(s: &Snapshot, thread: Option<f64>, fps: Option<f64>, steady: Option<bool>) -> Reading {
    let g = busiest(s);
    // Integrated graphics have no memory of their own that could overflow.
    let total = g.filter(|g| !g.integrated).and_then(|g| g.vram_total.get()).filter(|t| *t > 0.0);
    let part = |v: Option<&SensorValue>| Some(v?.get()? / total? * 100.0);
    Reading {
        cpu: s.cpu.load.get(),
        core: s.cpu.cores.get(s.cpu.top_core).map(|c| *c as f64),
        thread,
        gpu: g.and_then(|g| g.load.get()),
        vram: part(g.map(|g| &g.vram_used)),
        borrowed: part(g.map(|g| &g.vram_shared)),
        ram: (s.ram.total > 0.0).then_some(s.ram.load),
        fps,
        steady,
    }
}

fn monitor_hz() -> Option<u32> {
    display::monitors().iter().find(|m| m.primary).map(|m| m.top_hz()).filter(|h| *h > 1)
}

pub fn now(ctx: &Arc<Ctx>, _: ()) -> Res<Now> {
    let watch = NOW.get(|| Ok(Mutex::default()))?;
    let mut w = watch.lock();
    w.update();
    let meter = fps::watch(&ctx.hub);
    let fps = ctx.hub.fps.read().clone().filter(|f| w.pid.is_none_or(|p| p == f.pid));
    let second = meter.as_ref().ok().filter(|_| fps.is_some()).map(|m| m.since(win::qpc() - win::qpc_freq()).0);
    let latest = ctx.hub.latest();
    let r = reading(&latest, w.thread, fps.as_ref().map(|f| f.fps), second.and_then(|ms| steady(&ms)));
    let hz = monitor_hz();
    let verdict = judge(&r, hz);
    Ok(Now {
        process: w.pid.map(|_| w.name.clone()),
        fps,
        fps_error: meter.err(),
        gpu: busiest(&latest).map(|g| g.id.clone()),
        thread: w.thread,
        monitor_hz: hz,
        verdict,
        text: explain(verdict, &r, hz),
        tips: tips(verdict, r.fps.is_some()),
    })
}

#[derive(Deserialize)]
pub struct StartArgs {
    seconds: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    seconds: u32,
    /// "waiting" while the game isn't in the foreground; then "measuring".
    phase: &'static str,
    process: Option<String>,
    elapsed: f64,
    /// The session runs, but without FPS.
    fps_error: Option<ApiError>,
    /// Finished report, also saved in the history.
    done: Option<u64>,
    error: Option<Text>,
}

/// Average and peak of a measurement throughout the session.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Stat {
    avg: f64,
    max: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub id: u64,
    pub process: String,
    pub seconds: f64,
    /// Seconds of loading screens and menus, left out of everything below.
    #[serde(default)]
    pub skipped: f64,
    pub verdict: Verdict,
    /// The limit changed a lot during the match.
    pub mixed: bool,
    pub title: Text,
    pub text: Text,
    pub tips: Vec<Text>,
    /// % of the time in each situation.
    pub shares: Vec<(Verdict, f64)>,
    pub fps: Option<Smoothness>,
    pub cpu: Option<Stat>,
    pub core: Option<Stat>,
    pub thread: Option<Stat>,
    pub gpu: Option<Stat>,
    pub vram: Option<Stat>,
    pub ram: Option<Stat>,
    pub cpu_temp: Option<Stat>,
    pub gpu_temp: Option<Stat>,
}

struct Sample {
    r: Reading,
    /// Duration of the frames since the sample before it.
    ms: Vec<f32>,
    cpu_temp: Option<f64>,
    gpu_temp: Option<f64>,
    /// CPU and GPU lowering their clock because of temperature.
    hot: (bool, bool),
}

pub fn start(ctx: &Arc<Ctx>, a: StartArgs) -> Res<JobStatus<Session>> {
    if !(10..=1800).contains(&a.seconds) {
        return Err(ApiError::invalid(msg::bottleneck_bad_duration()));
    }
    let c = ctx.clone();
    JOB.start(
        "bottleneck",
        Session { seconds: a.seconds, phase: "waiting", ..Default::default() },
        move |w| match run(&c, w, a.seconds) {
            Ok(Some(r)) => {
                let id = r.id;
                match save(&c, |l| l.push(r)) {
                    Ok(()) => w.update(|s| s.done = Some(id)),
                    Err(e) => w.update(|s| s.error = Some(e.message)),
                }
            }
            Ok(None) => {}
            Err(e) => w.update(|s| s.error = Some(e.message)),
        },
    )?;
    status(ctx, ())
}

pub fn status(_: &Arc<Ctx>, _: ()) -> Res<JobStatus<Session>> {
    Ok(JOB.status())
}

pub fn stop(ctx: &Arc<Ctx>, _: ()) -> Res<JobStatus<Session>> {
    JOB.stop();
    status(ctx, ())
}

pub fn shutdown() {
    JOB.stop();
}

/// `None` = interrupted before there was enough data.
fn run(ctx: &Arc<Ctx>, w: &'static Worker<Session>, seconds: u32) -> Res<Option<Report>> {
    let _fast = ctx.hub.fast();
    let error = fps::watch(&ctx.hub).err();
    let measured = error.is_none();
    w.update(|s| s.fps_error = error);

    // Waits for a program in the foreground. With the FPS meter, requires that it's drawing.
    let t = Instant::now();
    let (pid, name) = loop {
        if measured {
            let _ = fps::watch(&ctx.hub);
        }
        if let Some(p) = fps::foreground() {
            let drawing = !measured || ctx.hub.fps.read().as_ref().is_some_and(|f| f.pid == p && f.fps > 5.0);
            if let (true, Some(n)) = (drawing, fps::process_name(p)) {
                break (p, n);
            }
        }
        if t.elapsed() > WAIT {
            return Err(ApiError::new(msg::bottleneck_no_game()));
        }
        if !w.sleep(Duration::from_millis(300)) {
            return Ok(None);
        }
    };
    w.update(|s| {
        s.phase = "measuring";
        s.process = Some(name.clone());
    });

    let mut threads = ThreadSampler::default();
    let mut samples: Vec<Sample> = vec![];
    let mut from = win::qpc();
    let t = Instant::now();
    let mut stopped = false;
    while t.elapsed() < Duration::from_secs(seconds as u64) {
        if !w.sleep(Duration::from_millis(500)) {
            stopped = true;
            break;
        }
        if fps::process_name(pid).as_deref() != Some(&name) {
            break; // The game closed.
        }
        let mut ms = vec![];
        if measured {
            if let Ok(m) = fps::watch(&ctx.hub) {
                let (new, last) = m.since(from);
                if ctx.hub.fps.read().as_ref().is_some_and(|f| f.pid == pid) {
                    ms = new;
                }
                from = last;
            }
        }
        let thread = threads.sample(pid);
        // Away from the game (Alt+Tab), the readings say nothing about it.
        if fps::foreground() == Some(pid) {
            let s = ctx.hub.latest();
            let f = ctx.hub.fps.read().as_ref().filter(|f| f.pid == pid).map(|f| f.fps);
            samples.push(Sample {
                r: reading(&s, thread, f, steady(&ms)),
                ms,
                cpu_temp: s.cpu.temp.get(),
                gpu_temp: busiest(&s).and_then(|g| g.temp.get()),
                hot: (
                    s.cpu.limits.contains(&Limit::Thermal),
                    busiest(&s).is_some_and(|g| g.limits.contains(&Limit::Thermal)),
                ),
            });
        }
        w.update(|s| s.elapsed = t.elapsed().as_secs_f64());
    }
    if samples.len() < MIN_SAMPLES {
        return if stopped { Ok(None) } else { Err(ApiError::new(msg::bottleneck_too_short())) };
    }
    Ok(Some(report(&name, t.elapsed().as_secs_f64(), &samples, monitor_hz())))
}

fn stat(v: impl Iterator<Item = Option<f64>>) -> Option<Stat> {
    let v: Vec<f64> = v.flatten().collect();
    (!v.is_empty())
        .then(|| Stat { avg: v.iter().sum::<f64>() / v.len() as f64, max: v.iter().fold(f64::MIN, |a, b| a.max(*b)) })
}

/// The moments of the match. Loading screens and menus say nothing about the game, and they stand out from the rest of
/// the session: the card rests, or the frames come out much faster, or almost stop.
fn playing(samples: &[Sample], hz: Option<u32>) -> Vec<&Sample> {
    let drawing: Vec<&Sample> = samples.iter().filter(|s| judge(&s.r, hz) != Verdict::Loading).collect();
    let middle = |of: fn(&Reading) -> Option<f64>| {
        let mut v: Vec<f64> = drawing.iter().filter_map(|s| of(&s.r)).collect();
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied()
    };
    let (gpu, fps) = (middle(|r| r.gpu), middle(|r| r.fps));
    let below = |v: Option<f64>, m: Option<f64>, part: f64| v.zip(m).is_some_and(|(v, m)| v < m * part);
    let menu = |r: &Reading| {
        below(r.gpu, gpu, 0.35) || below(r.fps, fps, 0.25) || r.fps.zip(fps).is_some_and(|(f, m)| f > m * 2.5)
    };
    drawing.iter().filter(|s| !menu(&s.r)).copied().collect()
}

fn report(process: &str, seconds: f64, samples: &[Sample], hz: Option<u32>) -> Report {
    let whole = samples.len() as f64;
    let game = playing(samples, hz);
    // With almost nothing left, the session was about the loading or the menu itself.
    let samples = if game.len() < MIN_SAMPLES { samples.iter().collect() } else { game };
    let n = samples.len() as f64;
    let skipped = seconds * (1.0 - n / whole);
    let ms: Vec<f32> = samples.iter().flat_map(|s| s.ms.iter().copied()).collect();
    let verdicts: Vec<Verdict> = samples.iter().map(|s| judge(&s.r, hz)).collect();
    let mut shares: Vec<(Verdict, f64)> = Verdict::ALL
        .into_iter()
        .map(|v| (v, verdicts.iter().filter(|x| **x == v).count() as f64 / n * 100.0))
        .filter(|(_, p)| *p > 0.0)
        .collect();
    shares.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (verdict, share) = shares[0];
    let mixed = share < 60.0;
    let of = |f: fn(&Sample) -> Option<f64>| stat(samples.iter().map(|s| f(s)));
    let fps = smoothness(&ms);
    let avg = Reading {
        cpu: of(|s| s.r.cpu).map(|s| s.avg),
        core: of(|s| s.r.core).map(|s| s.avg),
        thread: of(|s| s.r.thread).map(|s| s.avg),
        gpu: of(|s| s.r.gpu).map(|s| s.avg),
        vram: of(|s| s.r.vram).map(|s| s.avg),
        borrowed: of(|s| s.r.borrowed).map(|s| s.avg),
        ram: of(|s| s.r.ram).map(|s| s.avg),
        fps: fps.map(|f| f.avg),
        steady: steady(&ms),
    };
    let title = match (mixed, verdict) {
        (true, _) => Key::bottleneck_mixed,
        (_, Verdict::Cpu) => Key::bottleneck_cpu,
        (_, Verdict::Gpu) => Key::bottleneck_gpu,
        (_, Verdict::Vram) => Key::bottleneck_vram,
        (_, Verdict::None) => Key::bottleneck_none,
        (_, Verdict::Loading) => Key::bottleneck_loading,
        (_, Verdict::Unknown) => Key::bottleneck_unknown,
    };
    let mut text = explain(verdict, &avg, hz);
    if mixed {
        text = msg::bottleneck_often(name_of(verdict), num(share, 0), text);
    } else if verdict != Verdict::Unknown {
        text = msg::bottleneck_share(name_of(verdict), num(share, 0), span(seconds - skipped), text);
    }
    let mut list: Vec<Text> = vec![];
    let hot = |f: fn(&Sample) -> bool| samples.iter().filter(|s| f(s)).count() as f64 / n * 100.0;
    let (cpu_hot, gpu_hot) = (hot(|s| s.hot.0), hot(|s| s.hot.1));
    if cpu_hot >= 5.0 {
        list.push(msg::bottleneck_cpu_hot(num(cpu_hot, 0)));
    }
    if gpu_hot >= 5.0 {
        list.push(msg::bottleneck_gpu_hot(num(gpu_hot, 0)));
    }
    if avg.ram.is_some_and(|r| r >= verdict::RAM_HIGH) {
        list.push(msg::bottleneck_ram());
    }
    list.extend(tips(verdict, avg.fps.is_some()).iter().map(|t| Text::from(*t)));
    Report {
        id: now_ms(),
        process: process.into(),
        seconds,
        skipped,
        verdict,
        mixed,
        title: title.into(),
        text,
        tips: list,
        shares,
        fps,
        cpu: of(|s| s.r.cpu),
        core: of(|s| s.r.core),
        thread: of(|s| s.r.thread),
        gpu: of(|s| s.r.gpu),
        vram: of(|s| s.r.vram),
        ram: of(|s| s.r.ram),
        cpu_temp: of(|s| s.cpu_temp),
        gpu_temp: of(|s| s.gpu_temp),
    }
}

fn name_of(v: Verdict) -> Key {
    match v {
        Verdict::Cpu => Key::bottleneck_at_cpu,
        Verdict::Gpu => Key::bottleneck_at_gpu,
        Verdict::Vram => Key::bottleneck_at_vram,
        Verdict::None => Key::bottleneck_at_none,
        Verdict::Loading => Key::bottleneck_at_loading,
        Verdict::Unknown => Key::bottleneck_unknown,
    }
}

fn save(ctx: &Ctx, f: impl FnOnce(&mut Vec<Report>)) -> Res<()> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _g = LOCK.lock();
    let path = ctx.paths.file(FILE);
    let mut l: Vec<Report> = read_json(&path).unwrap_or_default();
    f(&mut l);
    let extra = l.len().saturating_sub(KEEP);
    l.drain(..extra);
    write_json(&path, &l).map_err(|e| ApiError::from(e).context(Key::bottleneck_not_saved))
}

pub fn history(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Report>> {
    let mut l: Vec<Report> = read_json(&ctx.paths.file(FILE)).unwrap_or_default();
    l.reverse();
    Ok(l)
}

#[derive(Deserialize)]
pub struct IdArgs {
    id: u64,
}

pub fn delete(ctx: &Arc<Ctx>, a: IdArgs) -> Res<Vec<Report>> {
    save(ctx, |l| l.retain(|r| r.id != a.id))?;
    history(ctx, ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};

    /// Half a second of a match at 90 FPS.
    fn sample(gpu: f64, thread: f64) -> Sample {
        Sample {
            r: Reading {
                cpu: Some(40.0),
                core: Some(70.0),
                thread: Some(thread),
                gpu: Some(gpu),
                vram: Some(50.0),
                ram: Some(95.0),
                fps: Some(90.0),
                ..Default::default()
            },
            ms: vec![11.1; 45],
            cpu_temp: Some(80.0),
            gpu_temp: None,
            hot: (true, false),
        }
    }

    #[test]
    fn sums_up_the_match() {
        let s: Vec<Sample> = (0..100).map(|i| if i < 80 { sample(98.0, 50.0) } else { sample(60.0, 97.0) }).collect();
        let r = report("game.exe", 60.0, &s, Some(165));
        assert_eq!((r.verdict, r.mixed, r.skipped), (Verdict::Gpu, false, 0.0));
        assert_eq!(r.shares, [(Verdict::Gpu, 80.0), (Verdict::Cpu, 20.0)]);
        assert!(r.text.has("GPU at its limit during 80% of 1 min. The graphics card"), "{}", r.text);
        assert!(r.tips[0].has("temperature 100%") && r.tips[1].has("RAM"));
        assert!((r.fps.unwrap().avg - 90.09).abs() < 0.1);
        assert_eq!(r.gpu, Some(Stat { avg: 90.4, max: 98.0 }));
        assert_eq!(r.gpu_temp, None);
    }

    /// 20 s of loading, 10 s in a menu at 600 FPS and 30 s of match.
    #[test]
    fn loading_screens_and_menus_stay_out_of_the_count() {
        let mut s: Vec<Sample> = vec![];
        for _ in 0..40 {
            let mut l = sample(20.0, 99.0);
            (l.r.cpu, l.r.fps, l.ms) = (Some(70.0), Some(60.0), vec![16.6; 30]);
            s.push(l);
        }
        for _ in 0..20 {
            let mut m = sample(99.0, 60.0);
            (m.r.fps, m.ms) = (Some(600.0), vec![1.67; 300]);
            s.push(m);
        }
        s.extend((0..60).map(|_| sample(70.0, 97.0)));
        let r = report("game.exe", 60.0, &s, Some(165));
        assert_eq!(r.shares, [(Verdict::Cpu, 100.0)], "only the match");
        assert_eq!(r.skipped, 30.0);
        assert!(r.text.has("during 100% of 30 s"), "{}", r.text);
        // The numbers are also the ones of the match.
        assert!((r.fps.unwrap().avg - 90.09).abs() < 0.1, "{:?}", r.fps);
        assert_eq!(r.gpu, Some(Stat { avg: 70.0, max: 70.0 }));
    }

    #[test]
    fn a_session_with_only_loading_says_so() {
        let s: Vec<Sample> = (0..30).map(|_| sample(3.0, 99.0)).collect();
        let r = report("game.exe", 15.0, &s, None);
        assert_eq!((r.verdict, r.skipped), (Verdict::Loading, 0.0));
        assert!(r.title.is(Key::bottleneck_loading) && r.tips.iter().all(|t| !t.has("V-Sync")));
    }

    #[test]
    fn a_changing_limit_is_described_as_such() {
        let s: Vec<Sample> = (0..100)
            .map(|i| if i % 2 == 0 { sample(98.0, 50.0) } else { sample(60.0, 97.0) })
            .map(|s| Sample { ms: vec![], ..s })
            .collect();
        let r = report("game.exe", 60.0, &s, None);
        assert!(r.mixed && r.text.has("50% of the time") && r.fps.is_none());
    }

    #[test]
    fn the_game_can_be_on_either_card_of_a_laptop() {
        let gpu = |integrated, load: Option<f64>| {
            let mut g = GpuLive::for_test();
            g.integrated = integrated;
            g.load = SensorValue::from_opt(load, SensorValue::unavailable(msg::gpu_asleep()));
            g
        };
        let on = |integrated: Option<f64>, dedicated: Option<f64>| {
            let s = Snapshot {
                gpus: vec![gpu(true, integrated), gpu(false, dedicated)],
                primary_gpu: 1,
                ..Default::default()
            };
            busiest(&s).unwrap().integrated
        };
        assert!(!on(Some(12.0), Some(97.0)), "the integrated one only shows the picture");
        assert!(on(Some(96.0), Some(0.0)));
        assert!(on(Some(60.0), None), "the dedicated one is asleep");
        assert!(!on(Some(9.0), Some(2.0)), "at rest, the main one, without jumping from one to the other");
    }

    #[test]
    fn the_history_keeps_the_latest() {
        let ctx = Ctx::new(Paths::at(temp_dir("bottleneck")));
        for i in 0..KEEP + 3 {
            let mut r = report("game.exe", 30.0, &[sample(98.0, 1.0)], None);
            r.id = i as u64;
            save(&ctx, |l| l.push(r)).unwrap();
        }
        let l = history(&ctx, ()).unwrap();
        assert_eq!((l.len(), l[0].id), (KEEP, KEEP as u64 + 2));
        assert_eq!(delete(&ctx, IdArgs { id: l[0].id }).unwrap().len(), KEEP - 1);
    }
}
