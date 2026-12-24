//! CPU and GPU stress test with a mandatory thermal cutoff and a stability check.
//!
//! The backend is in charge of everything: the 3D window only draws and reports that it's alive. If it freezes, the
//! test ends.

mod log;

use crate::app::{clean_renderer, Scene};
use crate::core::fmt::temp;
use crate::core::heavy::Heavy;
use crate::core::hwwatch::{HwEvent, HwWatch};
use crate::core::load::{Kind, Load};
use crate::core::outcome::{span, End, Outcome};
use crate::core::providers::Limit;
use crate::core::telemetry::Snapshot;
use crate::core::win::now_ms;
use crate::core::worker::{Status, Worker};
use crate::core::{ApiError, Ctx, Res, SensorValue};
use crate::i18n::{msg, Arg, Text};
pub use log::Entry;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(200);
/// Without a temperature reading there is no automatic cutoff: the test is kept short.
const BLIND_SECONDS: u32 = 120;
const SENSOR_LOST: Duration = Duration::from_secs(6);
/// The hottest point of the chip works above the average: 15 to 20 °C is normal on current GPUs.
const HOTSPOT_MARGIN: f64 = 17.0;
/// Time for the 3D window to open and, later, for the driver to compile the shaders.
const GPU_OPEN: Duration = Duration::from_secs(20);
const GPU_COMPILE: Duration = Duration::from_secs(90);
const GPU_LOST: Duration = Duration::from_secs(6);
/// Idle GPUs only show the temperature a few seconds after waking up.
const GPU_WAKE: Duration = Duration::from_secs(12);
/// The clock takes a few seconds to settle under load, and the power of a load that has just ended takes about 5 s to
/// leave the readings of the graphics card.
const SETTLE: Duration = Duration::from_secs(6);
const MAX_POINTS: usize = 600;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartArgs {
    pub cpu: bool,
    pub gpu: bool,
    #[serde(default)]
    pub kind: Kind,
    /// `0` = every logical processor.
    #[serde(default)]
    pub threads: usize,
    /// `0` = until the person stops it.
    #[serde(default)]
    pub seconds: u32,
    pub cpu_limit: f64,
    pub gpu_limit: f64,
    /// The person accepted a short test without a temperature reading.
    #[serde(default)]
    pub allow_blind: bool,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Peak {
    pub cpu_temp: Option<f64>,
    pub gpu_temp: Option<f64>,
    pub gpu_hotspot: Option<f64>,
    pub cpu_w: Option<f64>,
    pub gpu_w: Option<f64>,
    /// Lowest clock under load, after the initial settling.
    pub cpu_mhz_min: Option<f64>,
    pub gpu_mhz_min: Option<f64>,
}

/// Curves of the whole test. When full, half of the points leave and the step doubles.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Series {
    ts: Vec<u64>,
    pub cpu_temp: Vec<Option<f32>>,
    pub gpu_temp: Vec<Option<f32>>,
    pub cpu_mhz: Vec<Option<f32>>,
    pub gpu_mhz: Vec<Option<f32>>,
    pub cpu_w: Vec<Option<f32>>,
    pub gpu_w: Vec<Option<f32>>,
    #[serde(skip)]
    step: u32,
    #[serde(skip)]
    skipped: u32,
}

impl Series {
    fn push(&mut self, s: &Snapshot) {
        self.skipped += 1;
        if self.skipped < self.step.max(1) {
            return;
        }
        self.skipped = 0;
        let f = |v: &SensorValue| v.get().map(|x| x as f32);
        let g = s.gpu();
        self.ts.push(s.ts);
        self.cpu_temp.push(f(&s.cpu.temp));
        self.gpu_temp.push(g.and_then(|g| f(&g.temp)));
        self.cpu_mhz.push(f(&s.cpu.clock_avg_mhz));
        self.gpu_mhz.push(g.and_then(|g| f(&g.core_mhz)));
        self.cpu_w.push(f(&s.cpu.power_w));
        self.gpu_w.push(g.and_then(|g| f(&g.power_w)));
        if self.ts.len() >= MAX_POINTS {
            fn halve<T>(v: &mut Vec<T>) {
                let mut i = 0;
                v.retain(|_| {
                    i += 1;
                    i % 2 == 1
                });
            }
            halve(&mut self.ts);
            for v in [
                &mut self.cpu_temp,
                &mut self.gpu_temp,
                &mut self.cpu_mhz,
                &mut self.gpu_mhz,
                &mut self.cpu_w,
                &mut self.gpu_w,
            ] {
                halve(v);
            }
            self.step = self.step.max(1) * 2;
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuPart {
    kind: Kind,
    threads: usize,
    /// Calculation blocks checked.
    checks: u64,
    errors: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuPart {
    /// GPU that is drawing, according to the driver. `null` until the 3D window answers.
    renderer: Option<String>,
    fps: f64,
    frame_ms: f64,
    /// Calculation checks completed.
    checks: u32,
    /// Checks in which the GPU was wrong.
    artifacts: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// The 3D window is still opening.
    pub starting: bool,
    pub elapsed: f64,
    pub seconds: u32,
    cpu_limit: f64,
    gpu_limit: f64,
    blind: bool,
    cpu: Option<CpuPart>,
    gpu: Option<GpuPart>,
    pub peak: Peak,
    /// Reasons for clock reduction seen during the test.
    cpu_limits: Vec<Limit>,
    gpu_limits: Vec<Limit>,
    events: Vec<HwEvent>,
    pub series: Series,
    pub end: Option<End>,
}

static W: LazyLock<Worker<State>> = LazyLock::new(Default::default);

struct Beat {
    at: Instant,
    part: GpuPart,
    error: Option<String>,
}
static BEAT: Mutex<Option<Beat>> = Mutex::new(None);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BeatArgs {
    renderer: String,
    fps: f64,
    frame_ms: f64,
    checks: u32,
    artifacts: u32,
    #[serde(default)]
    error: Option<String>,
}

/// Readings shown in the bar of the 3D window.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hud {
    elapsed: f64,
    seconds: u32,
    cpu_temp: SensorValue,
    gpu_temp: SensorValue,
    gpu_w: SensorValue,
}

/// Sign of life from the 3D window. Returns `None` when it should stop drawing.
pub fn beat(ctx: &Arc<Ctx>, a: BeatArgs) -> Res<Option<Hud>> {
    *BEAT.lock() = Some(Beat {
        at: Instant::now(),
        part: GpuPart {
            renderer: Some(clean_renderer(&a.renderer)),
            fps: a.fps,
            frame_ms: a.frame_ms,
            checks: a.checks,
            artifacts: a.artifacts,
        },
        error: a.error,
    });
    if !W.is_running() {
        return Ok(None);
    }
    let (elapsed, seconds) = W.update(|s| (s.elapsed, s.seconds));
    let s = ctx.hub.latest();
    let none = || SensorValue::unavailable(msg::stress_no_gpu());
    let g = s.gpu();
    Ok(Some(Hud {
        elapsed,
        seconds,
        cpu_temp: s.cpu.temp.clone(),
        gpu_temp: g.map_or_else(none, |g| g.temp.clone()),
        gpu_w: g.map_or_else(none, |g| g.power_w.clone()),
    }))
}

fn hottest_gpu(s: &Snapshot) -> Option<f64> {
    s.gpus.iter().filter_map(|g| g.temp.get()).reduce(f64::max)
}

/// GPU reading that went past the cutoff: its name, the value and the limit.
fn gpu_over(s: &Snapshot, limit: f64) -> Option<(Text, f64, f64)> {
    let hot = s.gpus.iter().filter_map(|g| g.hotspot.get()).reduce(f64::max);
    [(Text::plain("GPU"), hottest_gpu(s), limit), (msg::stress_hotspot(), hot, limit + HOTSPOT_MARGIN)]
        .into_iter()
        .find_map(|(name, v, limit)| Some((name, v.filter(|v| *v >= limit)?, limit)))
}

/// Says whether the test would run without a temperature reading. Without the person's agreement, that is an error.
pub fn check_sensors(ctx: &Ctx, cpu: bool, gpu: bool, allow_blind: bool) -> Res<bool> {
    let s = ctx.hub.latest();
    let no_cpu = cpu && s.cpu.temp.get().is_none();
    let no_gpu = gpu && hottest_gpu(&s).is_none() && !s.gpus.iter().any(|g| g.asleep);
    let blind = no_cpu || no_gpu;
    if blind && !allow_blind {
        let what = if no_cpu { "CPU" } else { "GPU" };
        return Err(ApiError { code: "no_sensor", message: msg::stress_blind(what) });
    }
    Ok(blind)
}

pub fn start(ctx: &Arc<Ctx>, a: StartArgs) -> Res<()> {
    if !a.cpu && !a.gpu {
        return Err(ApiError::invalid(msg::stress_choose()));
    }
    let blind = check_sensors(ctx, a.cpu, a.gpu, a.allow_blind)?;
    let mut a = a;
    a.cpu_limit = a.cpu_limit.clamp(60.0, 105.0);
    a.gpu_limit = a.gpu_limit.clamp(60.0, 95.0);
    if blind {
        a.seconds = if a.seconds == 0 { BLIND_SECONDS } else { a.seconds.min(BLIND_SECONDS) };
    }
    let first = State {
        starting: a.gpu,
        seconds: a.seconds,
        cpu_limit: a.cpu_limit,
        gpu_limit: a.gpu_limit,
        blind,
        gpu: a.gpu.then(GpuPart::default),
        ..Default::default()
    };
    let heavy = Heavy::begin(msg::heavy_stress())?;
    let c = ctx.clone();
    W.start("stress", first, move |w| {
        let _heavy = heavy;
        let started = now_ms();
        let end = run(w, &c, &a).unwrap_or_else(|e| End::new(Outcome::Failed, msg::ramtest_not_started(), e.message));
        let s = w.update(|s| {
            s.starting = false;
            s.end = Some(end);
            s.clone()
        });
        log::append(&c, Entry::of(started, &a, &s));
    })
}

pub fn status(_: &Arc<Ctx>, _: ()) -> Res<Status<State>> {
    Ok(W.status())
}

pub fn stop(_: &Arc<Ctx>, _: ()) -> Res<()> {
    W.stop();
    Ok(())
}

/// Stops and waits for the threads to end. Used when closing the window or exiting the app.
pub fn shutdown() {
    W.stop_and_wait(Duration::from_secs(5));
}

pub fn history(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Entry>> {
    Ok(log::read(ctx))
}

pub fn clear_history(ctx: &Arc<Ctx>, _: ()) -> Res<()> {
    log::clear(ctx)
}

/// The 3D window was closed by the person (Alt+F4 or taskbar).
pub fn scene_closed() {
    if let Some(b) = BEAT.lock().as_mut().filter(|b| b.error.is_none()) {
        b.error = Some("closed".into());
    }
}

/// Opens the scene and waits for the first frame. `Err(Some(end))` ends the test without it being an error of the app.
fn open_scene(w: &'static Worker<State>, ctx: &Arc<Ctx>) -> Res<Result<Scene, End>> {
    *BEAT.lock() = None;
    let scene = Scene::open(ctx, "stress", serde_json::Value::Null)?;
    let t = Instant::now();
    loop {
        if !w.sleep(TICK) {
            return Ok(Err(stopped(0.0)));
        }
        let b = BEAT.lock().as_ref().map(|b| (b.part.clone(), b.error.clone()));
        match b {
            Some((_, Some(e))) => {
                return Ok(Err(
                    gpu_problem(Some((Duration::ZERO, GpuPart::default(), Some(e)))).unwrap_or_else(|| stopped(0.0))
                ))
            }
            Some((p, None)) if p.fps > 0.0 => return Ok(Ok(scene)),
            None if t.elapsed() > GPU_OPEN => return Err(ApiError::new(msg::scene_silent())),
            _ if t.elapsed() > GPU_COMPILE => return Err(ApiError::new(msg::scene_not_ready())),
            _ => {}
        }
    }
}

fn stopped(t: f64) -> End {
    End::new(Outcome::Stopped, msg::test_stopped(), msg::stress_stopped(span(t)))
}

fn run(w: &'static Worker<State>, ctx: &Arc<Ctx>, a: &StartArgs) -> Res<End> {
    let _fast = ctx.hub.fast();
    let _scene = if a.gpu {
        match open_scene(w, ctx)? {
            Ok(s) => Some(s),
            Err(end) => return Ok(end),
        }
    } else {
        None
    };
    w.update(|s| s.starting = false);
    let load = if a.cpu { Some(Load::start(a.kind, a.threads)?) } else { None };
    let mut watch = HwWatch::default();
    let start = Instant::now();
    let mut seen = Seen::new(&ctx.hub.latest(), start);
    let end = loop {
        if !w.sleep(TICK) {
            break stopped(start.elapsed().as_secs_f64());
        }
        let t = start.elapsed();
        let s = ctx.hub.latest();
        let events = watch.poll().to_vec();
        let beat = BEAT.lock().as_ref().map(|b| (b.at.elapsed(), b.part.clone(), b.error.clone()));
        let fresh = seen.note(&s, Instant::now());
        w.update(|x| {
            x.elapsed = t.as_secs_f64();
            x.events = events.clone();
            x.cpu = load.as_ref().map(|l| CpuPart {
                kind: a.kind,
                threads: l.threads(),
                checks: l.blocks(),
                errors: l.errors(),
            });
            if let (Some(g), Some((_, part, _))) = (x.gpu.as_mut(), &beat) {
                *g = part.clone();
            }
            if fresh {
                x.series.push(&s);
                note(x, &s, t, a);
            }
        });

        // Temperature first: it's the check that protects the hardware.
        if let Some(v) = s.cpu.temp.get().filter(|v| a.cpu && *v >= a.cpu_limit) {
            break too_hot("CPU", v, a.cpu_limit, t);
        }
        if let Some((what, v, limit)) = gpu_over(&s, a.gpu_limit).filter(|_| a.gpu) {
            break too_hot(what, v, limit, t);
        }
        if let Some(part) = seen.lost(a.cpu, a.gpu, Instant::now()) {
            break End::new(Outcome::Stopped, msg::stress_safety(), msg::stress_sensor_lost(part));
        }
        if let Some(l) = load.as_ref().filter(|l| l.errors() > 0) {
            break End::new(
                Outcome::Failed,
                msg::stress_cpu_error(),
                msg::stress_cpu_error_text(l.bad_cpus().iter().map(u32::to_string).collect::<Vec<_>>().join(", ")),
            );
        }
        if a.gpu {
            if let Some(e) = gpu_problem(beat) {
                break e;
            }
        }
        if let Some(e) = events.first() {
            break End::new(Outcome::Failed, msg::ramtest_whea(), msg::stress_whea(e.text));
        }
        if a.seconds > 0 && t.as_secs() >= a.seconds as u64 {
            let time = span(a.seconds as f64);
            let text = match seen.blind(a.cpu, a.gpu) {
                Some(part) => msg::stress_passed_blind(time, part),
                None => msg::stress_passed_text(time),
            };
            break End::new(Outcome::Passed, msg::stress_passed(), text);
        }
    };
    drop(load);
    let late = watch.refresh().to_vec();
    if end.outcome == Outcome::Passed && !late.is_empty() {
        let text = msg::stress_whea(late[0].text);
        w.update(|s| s.events = late);
        return Ok(End::new(Outcome::Failed, msg::ramtest_whea(), text));
    }
    Ok(end)
}

/// When each temperature last arrived in a new reading. If the telemetry freezes, the last reading repeats forever:
/// without looking at its instant, the thermal cutoff would go blind without noticing.
struct Seen {
    ts: u64,
    /// `None` = there was already no reading at the start, and the person accepted the short test without it.
    cpu: Option<Instant>,
    gpu: Option<Instant>,
    /// Laptop GPU waking up: the first reading takes longer.
    waking: bool,
}

impl Seen {
    fn new(s: &Snapshot, at: Instant) -> Self {
        let gpu = hottest_gpu(s).is_some();
        Self {
            ts: s.ts,
            cpu: s.cpu.temp.get().map(|_| at),
            gpu: (gpu || s.gpus.iter().any(|g| g.asleep)).then_some(at),
            waking: !gpu,
        }
    }

    /// Returns whether the reading is new.
    fn note(&mut self, s: &Snapshot, at: Instant) -> bool {
        if s.ts == self.ts {
            return false;
        }
        self.ts = s.ts;
        if s.cpu.temp.is_available() {
            self.cpu = Some(at);
        }
        if hottest_gpu(s).is_some() {
            (self.gpu, self.waking) = (Some(at), false);
        }
        true
    }

    /// Part under test whose temperature never arrived.
    fn blind(&self, cpu: bool, gpu: bool) -> Option<&'static str> {
        if cpu && self.cpu.is_none() {
            Some("CPU")
        } else if gpu && self.gpu.is_none() {
            Some("GPU")
        } else {
            None
        }
    }

    fn lost(&self, cpu: bool, gpu: bool, now: Instant) -> Option<&'static str> {
        let late = |t: Option<Instant>, max| t.is_some_and(|t| now.duration_since(t) > max);
        if cpu && late(self.cpu, SENSOR_LOST) {
            Some("CPU")
        } else if gpu && late(self.gpu, if self.waking { GPU_WAKE } else { SENSOR_LOST }) {
            Some("GPU")
        } else {
            None
        }
    }
}

fn too_hot(what: impl Into<Arg>, v: f64, limit: f64, t: Duration) -> End {
    End::new(
        Outcome::Failed,
        msg::stress_too_hot(what, temp(v)),
        msg::stress_too_hot_text(temp(limit), span(t.as_secs_f64())),
    )
}

fn gpu_problem(beat: Option<(Duration, GpuPart, Option<String>)>) -> Option<End> {
    let (age, part, error) = beat?;
    if let Some(e) = error {
        return Some(match e.as_str() {
            "closed" => End::new(Outcome::Stopped, msg::test_stopped(), msg::scene_closed()),
            "lost" => End::new(Outcome::Failed, msg::stress_gpu_lost(), msg::stress_gpu_lost_text()),
            _ => End::new(Outcome::Failed, msg::scene_failed(), e),
        });
    }
    if part.artifacts > 0 {
        return Some(End::new(Outcome::Failed, msg::stress_gpu_error(), msg::stress_gpu_error_text()));
    }
    (age > GPU_LOST).then(|| End::new(Outcome::Failed, msg::scene_frozen(), msg::scene_frozen_text()))
}

/// Peaks, lowest clocks and limit reasons seen so far.
fn note(x: &mut State, s: &Snapshot, t: Duration, a: &StartArgs) {
    let max = |cur: &mut Option<f64>, v: Option<f64>| {
        if let Some(v) = v {
            *cur = Some(cur.map_or(v, |c| c.max(v)));
        }
    };
    let min = |cur: &mut Option<f64>, v: Option<f64>| {
        if let Some(v) = v {
            *cur = Some(cur.map_or(v, |c| c.min(v)));
        }
    };
    let g = s.gpu();
    let p = &mut x.peak;
    // Only the part under test has a peak: on the other one it would be what the PC was doing before, such as the heat of
    // a 3D benchmark that has just finished.
    if a.cpu {
        max(&mut p.cpu_temp, s.cpu.temp.get());
    }
    if a.gpu {
        max(&mut p.gpu_temp, g.and_then(|g| g.temp.get()));
        max(&mut p.gpu_hotspot, g.and_then(|g| g.hotspot.get()));
    }
    if t < SETTLE {
        return;
    }
    if a.cpu {
        max(&mut p.cpu_w, s.cpu.power_w.get());
        min(&mut p.cpu_mhz_min, s.cpu.clock_avg_mhz.get());
        for l in &s.cpu.limits {
            if !x.cpu_limits.contains(l) {
                x.cpu_limits.push(*l);
            }
        }
    }
    if a.gpu {
        max(&mut p.gpu_w, g.and_then(|g| g.power_w.get()));
        min(&mut p.gpu_mhz_min, g.and_then(|g| g.core_mhz.get()));
        // Voltage at the limit is the normal state of a GPU at full load.
        for l in g.iter().flat_map(|g| &g.limits).filter(|l| **l != Limit::Reliability) {
            if !x.gpu_limits.contains(l) {
                x.gpu_limits.push(*l);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};
    use crate::i18n::Key;

    #[test]
    fn name_of_the_gpu() {
        assert_eq!(
            clean_renderer(
                "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Laptop GPU (0x00002520) Direct3D11 vs_5_0 ps_5_0, D3D11)"
            ),
            "NVIDIA GeForce RTX 3060 Laptop GPU"
        );
        assert_eq!(clean_renderer("Adreno 740"), "Adreno 740");
    }

    #[test]
    fn the_gpu_cutoff_also_watches_the_hot_spot() {
        let at = |temp: f64, hotspot: Option<f64>| {
            let mut g = crate::core::providers::gpu::GpuLive::for_test();
            g.temp = SensorValue::of(temp);
            g.hotspot = SensorValue::from_opt(hotspot, SensorValue::Unsupported);
            gpu_over(&Snapshot { gpus: vec![g], ..Default::default() }, 88.0)
        };
        assert_eq!(at(86.0, Some(94.8)), None);
        assert_eq!(at(88.0, None), Some(("GPU".into(), 88.0, 88.0)));
        assert_eq!(at(80.0, Some(106.0)), Some((msg::stress_hotspot(), 106.0, 105.0)));
    }

    #[test]
    fn stalled_telemetry_counts_as_a_lost_sensor() {
        use crate::core::providers::gpu::GpuLive;
        let s = |ts, cpu: Option<f64>, gpu: Option<f64>, asleep| {
            let v = |x| SensorValue::from_opt(x, SensorValue::Unsupported);
            let mut s = Snapshot { ts, ..Default::default() };
            s.cpu.temp = v(cpu);
            s.gpus = vec![GpuLive { temp: v(gpu), asleep, ..GpuLive::for_test() }];
            s
        };
        let t0 = Instant::now();
        let at = |n| t0 + Duration::from_secs(n);
        let hot = s(1, Some(80.0), Some(70.0), false);
        let mut seen = Seen::new(&hot, t0);
        // The same reading repeated doesn't count as a sign of life.
        assert!(!seen.note(&hot, at(5)));
        assert_eq!(seen.lost(true, false, at(5)), None);
        assert_eq!(seen.lost(true, true, at(7)), Some("CPU"));
        assert_eq!(seen.lost(false, true, at(7)), Some("GPU"));
        // New readings, but without the GPU.
        assert!(seen.note(&s(2, Some(81.0), None, false), at(7)));
        assert_eq!((seen.lost(true, false, at(8)), seen.lost(true, true, at(8))), (None, Some("GPU")));
        // A GPU that was idle at the start gets more time.
        let seen = Seen::new(&s(1, Some(50.0), None, true), t0);
        assert_eq!((seen.lost(false, true, at(10)), seen.lost(false, true, at(13))), (None, Some("GPU")));
        // Test accepted without the CPU sensor: only the GPU is still watched.
        let seen = Seen::new(&s(1, None, Some(60.0), false), t0);
        assert_eq!(seen.lost(true, false, at(60)), None);
        assert_eq!(seen.lost(true, true, at(60)), Some("GPU"));
        assert_eq!((seen.blind(true, true), seen.blind(false, true)), (Some("CPU"), None));
    }

    #[test]
    fn peaks_leave_out_what_ran_before_the_test() {
        use crate::core::providers::gpu::GpuLive;
        // Seconds, watts and °C of a laptop GPU after a 3D scene ends, as measured on an RTX 3060.
        let after_3d = [(0.4, 102.1, 79.0), (1.4, 48.4, 70.0), (3.4, 25.9, 65.0), (5.4, 12.6, 62.0), (8.0, 12.0, 60.0)];
        let run = |cpu: bool, gpu: bool| {
            let args = serde_json::json!({ "cpu": cpu, "gpu": gpu, "cpuLimit": 95, "gpuLimit": 88 });
            let (a, mut x) = (serde_json::from_value(args).unwrap(), State::default());
            for (t, watts, temp) in after_3d {
                let mut s = Snapshot::default();
                (s.cpu.temp, s.cpu.power_w) = (SensorValue::of(90.0), SensorValue::of(45.0));
                let live =
                    GpuLive { temp: SensorValue::of(temp), power_w: SensorValue::of(watts), ..GpuLive::for_test() };
                s.gpus = vec![live];
                note(&mut x, &s, Duration::from_secs_f64(t), &a);
            }
            x.peak
        };
        let cpu = run(true, false);
        assert_eq!((cpu.cpu_temp, cpu.cpu_w), (Some(90.0), Some(45.0)));
        assert_eq!((cpu.gpu_temp, cpu.gpu_w), (None, None));
        let gpu = run(false, true);
        assert_eq!((gpu.cpu_temp, gpu.gpu_temp, gpu.gpu_w), (None, Some(79.0), Some(12.0)));
    }

    #[test]
    fn a_long_series_does_not_grow_without_limit() {
        let mut s = Series::default();
        for i in 0..20_000u64 {
            s.push(&Snapshot { ts: i, ..Default::default() });
        }
        assert!(s.ts.len() < MAX_POINTS && s.ts.len() >= MAX_POINTS / 2 - 1, "{}", s.ts.len());
        assert_eq!(s.ts.len(), s.gpu_w.len());
        assert!(s.ts.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(s.ts[0], 0);
    }

    #[test]
    fn gpu_problems() {
        let ok = GpuPart { fps: 60.0, ..Default::default() };
        let s = Duration::from_secs;
        assert!(gpu_problem(Some((s(1), ok.clone(), None))).is_none());
        assert_eq!(gpu_problem(Some((s(30), ok.clone(), None))).unwrap().outcome, Outcome::Failed);
        assert_eq!(gpu_problem(Some((s(0), ok.clone(), Some("closed".into())))).unwrap().outcome, Outcome::Stopped);
        assert_eq!(gpu_problem(Some((s(0), ok.clone(), Some("lost".into())))).unwrap().outcome, Outcome::Failed);
        assert_eq!(gpu_problem(Some((s(0), GpuPart { artifacts: 1, ..ok }, None))).unwrap().outcome, Outcome::Failed);
    }

    /// Without sensors (Wine), the test asks for confirmation, runs for a short time and is recorded.
    #[test]
    fn complete_cpu_test() {
        let _g = crate::core::heavy::TEST.lock();
        let ctx = Ctx::new(Paths::at(temp_dir("stress")));
        let a = |blind| StartArgs {
            cpu: true,
            gpu: false,
            kind: Kind::Mixed,
            threads: 2,
            seconds: 1,
            cpu_limit: 95.0,
            gpu_limit: 88.0,
            allow_blind: blind,
        };
        assert_eq!(start(&ctx, a(false)).unwrap_err().code, "no_sensor");
        start(&ctx, a(true)).unwrap();
        let t = Instant::now();
        while W.is_running() && t.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let s = W.get();
        let end = s.end.unwrap();
        assert_eq!(end.outcome, Outcome::Passed, "{end:?}");
        assert!(end.text.is(Key::stress_passed_blind), "{end:?}");
        assert!(s.cpu.unwrap().checks > 0);
        let h = log::read(&ctx);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].end.outcome, Outcome::Passed);
        log::clear(&ctx).unwrap();
        assert!(log::read(&ctx).is_empty());
    }
}
