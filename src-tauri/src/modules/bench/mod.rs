//! Six benchmarks with a local history. One runs at a time, in a thread of its own, and the screen only asks for the
//! progress.

mod ai;
mod disk;
mod history;
mod loading;
mod memory;
mod physics;
mod pool;
mod render;
mod vram;

use crate::app;
use crate::core::frametimes::smoothness;
use crate::core::heavy::Heavy;
use crate::core::sys::storage;
use crate::core::worker::{Status, Worker};
use crate::core::{cpuinfo, frames, load, win, ApiError, Ctx, Res};
use crate::i18n::{msg, Key, Text};
pub use history::{Bench, Entry, Metric};
use memory::Op;
use parking_lot::Mutex;
use pool::Pool;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

const MB: u64 = 1 << 20;
/// How the video memory was measured, at the start of the key of the result: reading it, or copying within it. The two
/// numbers are very different, so one is never compared with the other.
pub const AI_READ: &str = "ai.read";
pub const AI_COPY: &str = "ai";

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Multi,
    Single,
    Both,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Quality {
    Low,
    Medium,
    High,
    Ultra,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "id", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Job {
    Render { mode: Mode, seconds: u32 },
    Scene { width: u32, height: u32, quality: Quality, seconds: u32 },
    Physics { grains: u32 },
    Memory { drive: String },
    Disk { drive: String, size_mb: u32 },
    Ai,
}

impl Job {
    pub fn bench(&self) -> Bench {
        match self {
            Job::Render { .. } => Bench::Render,
            Job::Scene { .. } => Bench::Scene,
            Job::Physics { .. } => Bench::Physics,
            Job::Memory { .. } => Bench::Memory,
            Job::Disk { .. } => Bench::Disk,
            Job::Ai => Bench::Ai,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    id: Option<Bench>,
    /// Current step, as text.
    pub phase: Text,
    /// From 0 to 1.
    pub progress: f64,
    live: Vec<Metric>,
    curve: Vec<(f64, f64)>,
    /// Changes when there is a new image to fetch.
    frame: u32,
    pub result: Option<Entry>,
    /// Stopped by the person: nothing was saved.
    stopped: bool,
    pub error: Option<Text>,
}

static W: LazyLock<Worker<State>> = LazyLock::new(Default::default);

pub fn start(ctx: &Arc<Ctx>, job: Job) -> Res<()> {
    let heavy = Heavy::begin(Text::plain("benchmark"))?;
    frames::clear();
    let first = State { id: Some(job.bench()), phase: msg::bench_preparing(), ..Default::default() };
    let c = ctx.clone();
    W.start("benchmark", first, move |w| {
        let _heavy = heavy;
        let r = run(Stage(w), &c, &job);
        let r = r.and_then(|e| {
            if let Some(e) = &e {
                history::append(&c, e.clone())?;
            }
            Ok(e)
        });
        w.update(|s| match r {
            Ok(Some(e)) => (s.result, s.progress) = (Some(e), 1.0),
            Ok(None) => s.stopped = true,
            Err(e) => s.error = Some(e.message),
        });
    })
}

pub fn status(_: &Arc<Ctx>, _: ()) -> Res<Status<State>> {
    Ok(W.status())
}

pub fn stop(_: &Arc<Ctx>, _: ()) -> Res<()> {
    W.stop();
    Ok(())
}

pub fn shutdown() {
    W.stop_and_wait(Duration::from_secs(8));
    frames::clear();
}

pub fn results(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Entry>> {
    Ok(history::read(ctx))
}

#[derive(Deserialize)]
pub struct DeleteArgs {
    ts: u64,
}

pub fn delete_result(ctx: &Arc<Ctx>, a: DeleteArgs) -> Res<()> {
    history::remove(ctx, a.ts)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    letter: String,
    label: String,
    model: Option<String>,
    media: Option<String>,
    free: u64,
    system: bool,
}

/// What the benchmark options need to know about the PC.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    drives: Vec<Drive>,
    threads: usize,
    /// GPU used in the AI test.
    gpu: Option<String>,
}

pub fn setup(ctx: &Arc<Ctx>, _: ()) -> Res<Setup> {
    let disks = storage::physical_disks();
    let drives = storage::volumes()
        .into_iter()
        .filter(|v| matches!(v.kind, "fixed" | "removable") && v.total > 0)
        .map(|v| {
            let d = v.disk.and_then(|n| disks.iter().find(|d| d.index == n));
            Drive {
                model: d.map(|d| d.model.clone()),
                media: d.map(|d| d.media.to_string()),
                letter: v.letter,
                label: v.label,
                free: v.free,
                system: v.system,
            }
        })
        .collect();
    let gpu = dedicated(ctx).map(|a| a.name);
    Ok(Setup { drives, threads: win::processors().len(), gpu })
}

/// Dedicated card with the most memory.
fn dedicated(ctx: &Ctx) -> Option<crate::core::providers::gpu::Adapter> {
    let g = ctx.hub.gpus.lock();
    g.adapters.iter().filter(|a| !a.integrated).max_by_key(|a| a.dedicated_bytes).cloned()
}

/// Access to the progress while it runs.
#[derive(Clone, Copy)]
struct Stage(&'static Worker<State>);

impl Stage {
    fn phase(&self, text: impl Into<Text>) {
        self.0.update(|s| s.phase = text.into());
    }
    /// Updates the progress. Returns `false` if the person asked to stop.
    fn progress(&self, p: f64) -> bool {
        self.0.update(|s| s.progress = p.clamp(0.0, 1.0));
        !self.0.cancelled()
    }
    fn live(&self, m: Vec<Metric>) {
        self.0.update(|s| s.live = m);
    }
    fn image(&self, size: (usize, usize), rgba: Vec<u8>) {
        frames::publish(size.0 as u32, size.1 as u32, rgba);
        self.0.update(|s| s.frame += 1);
    }
    fn cancelled(&self) -> bool {
        self.0.cancelled()
    }
}

/// Result of a test before it gets a date and the identification of the PC.
#[derive(Default)]
struct Outcome {
    config: Text,
    key: String,
    score: Option<f64>,
    metrics: Vec<Metric>,
    gpu: Option<String>,
    curve: Vec<(f64, f64)>,
    models: Vec<ai::Row>,
}

fn run(s: Stage, ctx: &Arc<Ctx>, job: &Job) -> Res<Option<Entry>> {
    let out = match job {
        Job::Render { mode, seconds } => run_render(s, *mode, (*seconds).clamp(5, 1800)),
        Job::Physics { grains } => run_physics(s, *grains),
        Job::Memory { drive } => run_memory(s, drive)?,
        Job::Disk { drive, size_mb } => run_disk(s, drive, *size_mb)?,
        Job::Ai => run_ai(s, ctx)?,
        Job::Scene { width, height, quality, seconds } => {
            run_scene(s, ctx, (*width, *height), *quality, (*seconds).clamp(10, 120))?
        }
    };
    // Three decimal places are enough for any measurement and are read back from the file without a difference.
    let short = |v: f64| (v * 1000.0).round() / 1000.0;
    Ok(out.map(|o| Entry {
        ts: win::now_ms(),
        id: job.bench(),
        config: o.config,
        key: o.key,
        score: o.score.map(f64::round),
        metrics: o.metrics.into_iter().map(|m| Metric { value: short(m.value), ..m }).collect(),
        cpu: cpuinfo::read().name,
        gpu: o.gpu,
        curve: o.curve.into_iter().map(|p| (p.0, short(p.1))).collect(),
        models: o.models,
    }))
}

fn time_label(s: u32) -> String {
    crate::core::outcome::span(s as f64)
}

// ---------------------------------------------------------------- CPU render

struct Cell {
    sum: Vec<[f32; 3]>,
    samples: u32,
}

fn run_render(s: Stage, mode: Mode, seconds: u32) -> Option<Outcome> {
    s.phase(Key::bench_building);
    let scene = render::Scene::default();
    let both = mode == Mode::Both;
    let (mut multi, mut single) = (None, None);
    if mode != Mode::Single {
        s.phase(Key::bench_all_cores);
        let part = if both { (0.0, 0.5) } else { (0.0, 1.0) };
        multi = Some(render_for(s, &scene, &Pool::new(usize::MAX), seconds, part, None)?);
    }
    if mode != Mode::Multi {
        s.phase(Key::bench_one_core);
        let part = if both { (0.5, 0.5) } else { (0.0, 1.0) };
        let (g, b) = cpuinfo::best_cpu();
        load::pin(g, b);
        single = Some(render_for(s, &scene, &Pool::new(1), seconds, part, multi)?);
    }
    let mut metrics = render_metrics(multi, single);
    if let (Some(m), Some(x)) = (multi, single) {
        metrics.push(Metric::new("ratio", Key::bench_ratio, m / x, "×"));
    }
    let (name, key) = match mode {
        Mode::Multi => (Key::bench_all_cores, "multi"),
        Mode::Single => (Key::bench_one_core, "single"),
        Mode::Both => (Key::bench_both, "both"),
    };
    Some(Outcome {
        config: msg::bench_with_time(name, time_label(seconds)),
        key: format!("render|{key}|{seconds}"),
        score: multi.or(single),
        metrics,
        ..Default::default()
    })
}

fn render_metrics(multi: Option<f64>, single: Option<f64>) -> Vec<Metric> {
    let mut v = vec![];
    if let Some(m) = multi {
        v.push(Metric::new("multi", Key::bench_multi, m, "pts"));
    }
    if let Some(m) = single {
        v.push(Metric::new("single", Key::bench_single, m, "pts"));
    }
    v
}

/// Renders for a fixed time. Returns the score: hundreds of rays per microsecond.
fn render_for(
    s: Stage,
    scene: &render::Scene,
    pool: &Pool,
    seconds: u32,
    (from, part): (f64, f64),
    multi: Option<f64>,
) -> Option<f64> {
    let blank = || Mutex::new(Cell { sum: vec![[0.0; 3]; render::TILE * render::TILE], samples: 0 });
    let tiles: Vec<Mutex<Cell>> = (0..render::TILES).map(|_| blank()).collect();
    let order = render::order();
    let (next, rays, done) = (AtomicUsize::new(0), AtomicU64::new(0), AtomicBool::new(false));
    let mut image = vec![0u8; render::WIDTH * render::HEIGHT * 4];
    let limit = seconds as f64;
    let start = Instant::now();
    let score = |t: f64| rays.load(Relaxed) as f64 / t / 1e6 * 100.0;
    let show = |image: &mut Vec<u8>| {
        for (i, t) in tiles.iter().enumerate() {
            // A block in use keeps the previous image: the screen never delays the test.
            if let Some(c) = t.try_lock() {
                render::paint(i, &c.sum, c.samples, image);
            }
        }
        s.image((render::WIDTH, render::HEIGHT), image.clone());
    };
    std::thread::scope(|sc| {
        sc.spawn(|| {
            while !done.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(330));
                let t = start.elapsed().as_secs_f64();
                show(&mut image);
                s.progress(from + part * (t / limit).min(1.0));
                let now = score(t);
                s.live(if multi.is_some() || pool.len() == 1 {
                    render_metrics(multi, Some(now))
                } else {
                    render_metrics(Some(now), None)
                });
            }
        });
        pool.run(&|_| {
            while !s.cancelled() && start.elapsed().as_secs_f64() < limit {
                let k = next.fetch_add(1, Relaxed);
                let i = order[k % render::TILES];
                let mut c = tiles[i].lock();
                let c = &mut *c;
                rays.fetch_add(scene.tile(i, c.samples, &mut c.sum), Relaxed);
                c.samples += 1;
            }
        });
        done.store(true, Relaxed);
    });
    let score = score(start.elapsed().as_secs_f64());
    show(&mut image);
    (!s.cancelled()).then_some(score)
}

// ---------------------------------------------------------------- CPU physics

fn run_physics(s: Stage, grains: u32) -> Option<Outcome> {
    let (n, steps) = match grains {
        0..=300_000 => (250_000, 1000),
        300_001..=700_000 => (500_000, 700),
        _ => (1_000_000, 500),
    };
    let pool = Pool::new(usize::MAX);
    let mut world = physics::World::new(n);
    s.phase(Key::bench_simulating);
    let metrics = |i: u32, spent: Duration| {
        let t = spent.as_secs_f64().max(1e-9);
        vec![
            Metric::new("score", Key::fact_score, n as f64 * i as f64 / t / 1e6 * 100.0, "pts"),
            Metric::new("steps", Key::bench_steps, i as f64 / t, "/s"),
        ]
    };
    let (mut spent, mut shown) = (Duration::ZERO, Instant::now());
    for i in 1..=steps {
        let t = Instant::now();
        world.step(&pool);
        spent += t.elapsed();
        // Drawing doesn't count in the time of the test.
        if shown.elapsed() > Duration::from_millis(160) || i == steps {
            s.image(physics::VIEW, world.view(&pool));
            s.live(metrics(i, spent));
            if !s.progress(i as f64 / steps as f64) {
                return None;
            }
            shown = Instant::now();
        }
    }
    let mut metrics = metrics(steps, spent);
    metrics.push(Metric::lower("time", Key::bench_time, spent.as_secs_f64(), "s"));
    let label = if n == 1_000_000 { msg::bench_million() } else { msg::bench_grains(n / 1000) };
    Some(Outcome {
        config: label,
        key: format!("physics|{n}"),
        score: Some(metrics[0].value),
        metrics,
        ..Default::default()
    })
}

// ---------------------------------------------------------------- Memory and loading

fn run_memory(s: Stage, drive: &str) -> Res<Option<Outcome>> {
    let (group, bit) = cpuinfo::best_cpu();
    let [l1, l2, l3] = cpuinfo::caches_of(group, bit);
    let l3_all = cpuinfo::topology().l3.max(l3);
    // Four times the L3, so that the reads really come from RAM, without going past a third of the free memory.
    let (_, free) = win::memory();
    let mut max = 256 * MB;
    while max < 4 * l3_all && max < 1024 * MB {
        max *= 2;
    }
    while max > free / 3 && max > 64 * MB {
        max /= 2;
    }
    s.phase(Key::bench_latency);
    load::pin(group, bit);
    let mut curve: Vec<(f64, f64)> = vec![];
    memory::latency(max as usize, |size, ns, p| {
        curve.push((size as f64 / 1024.0, ns));
        s.0.update(|x| x.curve = curve.clone());
        s.progress(p * 0.3)
    });
    if s.cancelled() {
        return Ok(None);
    }
    let level = |cap: u64, above: u64| {
        let ok = |p: &&(f64, f64)| p.0 * 1024.0 <= cap as f64 / 2.0 && p.0 * 1024.0 >= above as f64;
        curve.iter().rfind(ok).map(|p| p.1)
    };
    let mut metrics = vec![];
    for (id, label, ns) in [
        ("l1", Key::bench_l1, level(l1, 0)),
        ("l2", Key::bench_l2, level(l2, 2 * l1)),
        ("l3", Key::bench_l3, level(l3, 2 * l2)),
        ("ram", Key::bench_ram_label, curve.last().map(|p| p.1)),
    ] {
        metrics.extend(ns.map(|ns| Metric::lower(id, label, ns, "ns")));
    }
    let pool = Pool::new(usize::MAX);
    for (i, (id, label, op)) in [
        ("read", Key::bench_read, Op::Read),
        ("write", Key::bench_write, Op::Write),
        ("copy", Key::bench_copy, Op::Copy),
    ]
    .into_iter()
    .enumerate()
    {
        s.phase(msg::bench_ram_speed(label));
        s.live(metrics.clone());
        if !s.progress(0.3 + 0.1 * i as f64 / 3.0) {
            return Ok(None);
        }
        metrics.push(Metric::new(id, label, memory::bandwidth(&pool, max as usize, op, &|| s.cancelled()), "GB/s"));
    }
    s.live(metrics.clone());
    let r = loading::run(&pool, drive, &|| s.cancelled(), &mut |phase, p| {
        s.phase(phase);
        s.progress(0.4 + 0.6 * p)
    })?;
    let Some(r) = r else { return Ok(None) };
    metrics.extend([
        Metric::lower("load", Key::bench_load, r.pack_s + r.files_s, "s"),
        Metric::new("pack", Key::bench_read, r.packed as f64 / r.pack_s / 1e9, "GB/s"),
        Metric::new("unpack", Key::bench_unpack, r.unpack_gbps, "GB/s"),
        Metric::new("files", Key::bench_files, loading::FILES as f64 / r.files_s, "/s"),
    ]);
    let model = drive_model(drive);
    Ok(Some(Outcome {
        config: msg::bench_loading(drive_label(drive, model.as_deref())),
        key: format!("memory|{}", model.as_deref().unwrap_or(drive)),
        metrics,
        curve,
        ..Default::default()
    }))
}

fn drive_model(letter: &str) -> Option<String> {
    let v = storage::volumes().into_iter().find(|v| v.letter.eq_ignore_ascii_case(letter))?;
    storage::physical_disks().into_iter().find(|d| Some(d.index) == v.disk).map(|d| d.model)
}

fn drive_label(letter: &str, model: Option<&str>) -> String {
    match model {
        Some(m) => format!("{letter} ({m})"),
        None => letter.to_string(),
    }
}

// ---------------------------------------------------------------- Drive

fn run_disk(s: Stage, drive: &str, size_mb: u32) -> Res<Option<Outcome>> {
    const PREPARE: f64 = 0.15;
    let size = size_mb.clamp(256, 4096) as u64 * MB;
    let dir = disk::Scratch::new(drive, size)?;
    s.phase(Key::bench_creating);
    let Some(target) = disk::Target::create(&dir.path("disk.bin"), size, &mut |p| s.progress(p * PREPARE))? else {
        return Ok(None);
    };
    let mut metrics: Vec<Metric> = vec![];
    for (i, t) in disk::TESTS.iter().enumerate() {
        s.phase(t.label);
        let r = target.run(t, disk::budget(t, size), Duration::from_secs(5), &mut |mbps, p| {
            let mut m = metrics.clone();
            m.push(Metric::new(t.id, t.label, mbps, "MB/s"));
            s.live(m);
            s.progress(PREPARE + (1.0 - PREPARE) * (i as f64 + p) / disk::TESTS.len() as f64)
        })?;
        if s.cancelled() {
            return Ok(None);
        }
        metrics.push(Metric::new(t.id, t.label, r.mbps, "MB/s"));
        if t.random && t.queue == 1 {
            let (avg, p99) = (format!("{}.avg", t.id), format!("{}.p99", t.id));
            metrics.push(Metric::lower(&avg, Key::bench_avg, r.avg_us, "µs"));
            metrics.push(Metric::lower(&p99, Key::bench_p99, r.p99_us, "µs"));
        }
    }
    let model = drive_model(drive);
    let label = if size_mb >= 1024 { format!("{} GB", size_mb / 1024) } else { format!("{size_mb} MB") };
    Ok(Some(Outcome {
        config: Text::plain(format!("{} · {label}", drive_label(drive, model.as_deref()))),
        key: format!("disk|{}|{size_mb}", model.as_deref().unwrap_or(drive)),
        metrics,
        ..Default::default()
    }))
}

// ---------------------------------------------------------------- Local AI

fn run_ai(s: Stage, ctx: &Arc<Ctx>) -> Res<Option<Outcome>> {
    s.phase(Key::bench_ram);
    let (installed, free) = win::memory();
    let total = (free / 4).clamp(64 * MB, 512 * MB);
    let ram = memory::bandwidth(&Pool::new(usize::MAX), total as usize, Op::Read, &|| s.cancelled());
    let mut metrics = vec![Metric::new("ram", Key::bench_ram_read, ram, "GB/s")];
    s.live(metrics.clone());
    if !s.progress(0.2) {
        return Ok(None);
    }
    let gpu = dedicated(ctx);
    let (mut room, mut method) = (None, AI_COPY);
    if let Some(a) = &gpu {
        s.phase(Key::bench_vram_speed);
        let mut now: Vec<Metric> = metrics.clone();
        let r = ai::card(a, &mut |path, v, p| {
            let m = match path {
                ai::Path::Vram => Metric::new("vram", Key::bench_vram, v, "GB/s"),
                ai::Path::Up => Metric::new("up", Key::bench_bus_up, v, "GB/s"),
                ai::Path::Down => Metric::new("down", Key::bench_bus_down, v, "GB/s"),
            };
            if path != ai::Path::Vram {
                s.phase(Key::bench_bus_speed);
            }
            now.retain(|x| x.id != m.id);
            now.push(m);
            s.live(now.clone());
            s.progress(0.2 + 0.8 * p)
        })?;
        let Some(v) = r else { return Ok(None) };
        metrics.push(Metric::new("vram", Key::bench_vram, v.vram, "GB/s"));
        for (id, label, value) in [("up", Key::bench_bus_up, v.up), ("down", Key::bench_bus_down, v.down)] {
            if value > 0.0 {
                metrics.push(Metric::new(id, label, value, "GB/s"));
            }
        }
        metrics.push(Metric::new("budget", Key::bench_budget, v.budget as f64 / 1e9, "GB"));
        room = Some(ai::Room { bytes: v.budget as f64, gbps: v.vram });
        method = if v.read { AI_READ } else { AI_COPY };
    }
    let name = gpu.map(|g| g.name);
    Ok(Some(Outcome {
        config: name.clone().map_or_else(msg::bench_ram_only, Text::plain),
        key: format!("{method}|{}", name.as_deref().unwrap_or("ram")),
        models: ai::estimate(room, installed as f64, ram),
        metrics,
        gpu: name,
        ..Default::default()
    }))
}

// ---------------------------------------------------------------- 3D scene

const SCENE_OPEN: Duration = Duration::from_secs(20);
const SCENE_COMPILE: Duration = Duration::from_secs(90);
const SCENE_LOST: Duration = Duration::from_secs(8);

struct Beat {
    at: Instant,
    args: BeatArgs,
}
static BEAT: Mutex<Option<Beat>> = Mutex::new(None);

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BeatArgs {
    #[serde(default)]
    renderer: String,
    /// Zero while the scene is being prepared.
    #[serde(default)]
    fps: f64,
    #[serde(default)]
    progress: f64,
    /// Duration of each frame, in ms, sent at the end.
    #[serde(default)]
    frames: Vec<f32>,
    #[serde(default)]
    error: Option<String>,
}

/// Sign of life from the 3D window. Returns `false` when it should stop.
pub fn beat(_: &Arc<Ctx>, args: BeatArgs) -> Res<bool> {
    *BEAT.lock() = Some(Beat { at: Instant::now(), args });
    Ok(W.is_running() && !W.cancelled())
}

pub fn scene_closed() {
    if let Some(b) = BEAT.lock().as_mut().filter(|b| b.args.error.is_none() && b.args.frames.is_empty()) {
        b.args.error = Some("closed".into());
    }
}

fn run_scene(s: Stage, ctx: &Arc<Ctx>, size: (u32, u32), quality: Quality, seconds: u32) -> Res<Option<Outcome>> {
    let size = (size.0.clamp(640, 7680), size.1.clamp(360, 4320));
    *BEAT.lock() = None;
    s.phase(Key::bench_opening);
    let options = serde_json::json!({ "width": size.0, "height": size.1, "quality": quality, "seconds": seconds });
    let _scene = app::Scene::open(ctx, "bench", options)?;
    let opened = Instant::now();
    let (renderer, times) = loop {
        if !s.0.sleep(Duration::from_millis(100)) {
            return Ok(None);
        }
        let Some((age, b)) = BEAT.lock().as_ref().map(|b| (b.at.elapsed(), b.args.clone())) else {
            if opened.elapsed() > SCENE_OPEN {
                return Err(ApiError::new(msg::scene_silent()));
            }
            continue;
        };
        match b.error.as_deref() {
            Some("closed") => return Ok(None),
            Some("lost") => return Err(ApiError::new(msg::scene_restarted())),
            Some(_) => return Err(ApiError::new(msg::scene_cant_draw())),
            None => {}
        }
        if !b.frames.is_empty() {
            break (b.renderer, b.frames);
        }
        if b.fps > 0.0 {
            if age > SCENE_LOST {
                return Err(ApiError::new(msg::scene_window_frozen()));
            }
            s.phase(Key::bench_drawing);
            s.live(vec![Metric::new("fps", Key::bench_fps_now, b.fps, "FPS")]);
            s.progress(b.progress);
        } else if opened.elapsed() > SCENE_COMPILE {
            return Err(ApiError::new(msg::scene_not_ready()));
        } else {
            s.phase(Key::bench_shaders);
        }
    };
    let f = smoothness(&times).ok_or_else(|| ApiError::new(msg::scene_few_frames()))?;
    let mpx = size.0 as f64 * size.1 as f64 / 1e6;
    let (name, id) = match quality {
        Quality::Low => (Key::quality_low, "low"),
        Quality::Medium => (Key::quality_medium, "medium"),
        Quality::High => (Key::quality_high, "high"),
        Quality::Ultra => (Key::quality_ultra, "ultra"),
    };
    let gpu = app::clean_renderer(&renderer);
    Ok(Some(Outcome {
        config: msg::bench_scene_config(size.0, size.1, name, time_label(seconds)),
        key: format!("scene|{}x{}|{id}", size.0, size.1),
        score: Some(f.avg * mpx),
        metrics: vec![
            Metric::new("score", Key::fact_score, f.avg * mpx, "pts"),
            Metric::new("fps", Key::bench_fps, f.avg, "FPS"),
            Metric::new("low1", Key::bench_low1, f.low1, "FPS"),
        ],
        gpu: Some(gpu),
        ..Default::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};

    fn wait() -> State {
        let t = Instant::now();
        while W.is_running() && t.elapsed() < Duration::from_secs(120) {
            std::thread::sleep(Duration::from_millis(20));
        }
        W.get()
    }

    #[test]
    fn options_from_the_interface() {
        let j = |v: &str| serde_json::from_str::<Job>(v).unwrap();
        assert!(matches!(j(r#"{"id":"render","mode":"both","seconds":15}"#), Job::Render { mode: Mode::Both, .. }));
        assert!(matches!(j(r#"{"id":"disk","drive":"C:","sizeMb":1024}"#), Job::Disk { size_mb: 1024, .. }));
        assert!(matches!(j(r#"{"id":"ai"}"#), Job::Ai));
        let s = r#"{"id":"scene","width":1920,"height":1080,"quality":"ultra","seconds":30}"#;
        assert!(matches!(j(s), Job::Scene { quality: Quality::Ultra, .. }));
    }

    #[test]
    fn render_publishes_an_image_and_saves_the_result() {
        let _g = crate::core::heavy::TEST.lock();
        let ctx = Ctx::new(Paths::at(temp_dir("bench")));
        start(&ctx, Job::Render { mode: Mode::Both, seconds: 5 }).unwrap();
        assert!(start(&ctx, Job::Ai).is_err());
        let s = wait();
        let e = s.result.unwrap_or_else(|| panic!("{:?}", s.error));
        assert_eq!(e.metrics.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["multi", "single", "ratio"]);
        assert!(e.metrics.iter().all(|m| m.value > 0.0));
        assert!(s.frame > 0 && frames::bytes().len() == 8 + render::WIDTH * render::HEIGHT * 4);
        assert_eq!(results(&ctx, ()).unwrap(), std::slice::from_ref(&e));
        delete_result(&ctx, DeleteArgs { ts: e.ts }).unwrap();
        assert!(results(&ctx, ()).unwrap().is_empty());
    }
}
