//! Seis benchmarks com histórico local. Um roda por vez, em uma thread própria, e a tela só consulta o andamento.

mod ai;
mod disk;
mod history;
mod loading;
mod memory;
mod physics;
mod pool;
mod render;

use crate::app;
use crate::core::frametimes::smoothness;
use crate::core::heavy::Heavy;
use crate::core::sys::storage;
use crate::core::worker::{Status, Worker};
use crate::core::{cpuinfo, frames, load, win, ApiError, Ctx, Res};
pub use history::{Bench, Entry, Metric};
use memory::Op;
use parking_lot::Mutex;
use pool::Pool;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

const MB: u64 = 1 << 20;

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
    /// Etapa atual, em texto.
    pub phase: String,
    /// De 0 a 1.
    pub progress: f64,
    live: Vec<Metric>,
    curve: Vec<(f64, f64)>,
    /// Muda quando há uma imagem nova para buscar.
    frame: u32,
    pub result: Option<Entry>,
    /// Interrompido pela pessoa: nada foi salvo.
    stopped: bool,
    pub error: Option<String>,
}

static W: LazyLock<Worker<State>> = LazyLock::new(Default::default);

pub fn start(ctx: &Arc<Ctx>, job: Job) -> Res<()> {
    let heavy = Heavy::begin("benchmark")?;
    frames::clear();
    let first = State { id: Some(job.bench()), phase: "Preparando".into(), ..Default::default() };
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

/// O que as opções dos benchmarks precisam saber sobre o PC.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    drives: Vec<Drive>,
    threads: usize,
    /// GPU usada no teste de IA.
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

/// Placa dedicada com mais memória.
fn dedicated(ctx: &Ctx) -> Option<crate::core::providers::gpu::Adapter> {
    let g = ctx.hub.gpus.lock();
    g.adapters.iter().filter(|a| !a.integrated).max_by_key(|a| a.dedicated_bytes).cloned()
}

/// Acesso ao andamento durante a execução.
#[derive(Clone, Copy)]
struct Stage(&'static Worker<State>);

impl Stage {
    fn phase(&self, text: &str) {
        self.0.update(|s| {
            if s.phase != text {
                s.phase = text.into();
            }
        });
    }
    /// Atualiza o andamento. Devolve `false` se a pessoa pediu para parar.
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

/// Resultado de um teste antes de receber data e identificação do PC.
#[derive(Default)]
struct Outcome {
    config: String,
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
    // Três casas bastam para qualquer medida e são lidas de volta do arquivo sem diferença.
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

// ---------------------------------------------------------------- Render CPU

struct Cell {
    sum: Vec<[f32; 3]>,
    samples: u32,
}

fn run_render(s: Stage, mode: Mode, seconds: u32) -> Option<Outcome> {
    s.phase("Montando a cena");
    let scene = render::Scene::default();
    let both = mode == Mode::Both;
    let (mut multi, mut single) = (None, None);
    if mode != Mode::Single {
        s.phase("Todos os núcleos");
        let part = if both { (0.0, 0.5) } else { (0.0, 1.0) };
        multi = Some(render_for(s, &scene, &Pool::new(usize::MAX), seconds, part, None)?);
    }
    if mode != Mode::Multi {
        s.phase("Um núcleo");
        let part = if both { (0.5, 0.5) } else { (0.0, 1.0) };
        let (g, b) = cpuinfo::best_cpu();
        load::pin(g, b);
        single = Some(render_for(s, &scene, &Pool::new(1), seconds, part, multi)?);
    }
    let mut metrics = render_metrics(multi, single);
    if let (Some(m), Some(x)) = (multi, single) {
        metrics.push(Metric::new("ratio", "Ganho com todos os núcleos", m / x, "×"));
    }
    let (name, key) = match mode {
        Mode::Multi => ("Todos os núcleos", "multi"),
        Mode::Single => ("Um núcleo", "single"),
        Mode::Both => ("Todos e um núcleo", "both"),
    };
    Some(Outcome {
        config: format!("{name} · {}", time_label(seconds)),
        key: format!("render|{key}|{seconds}"),
        score: multi.or(single),
        metrics,
        ..Default::default()
    })
}

fn render_metrics(multi: Option<f64>, single: Option<f64>) -> Vec<Metric> {
    let mut v = vec![];
    if let Some(m) = multi {
        v.push(Metric::new("multi", "Multi-core", m, "pts"));
    }
    if let Some(m) = single {
        v.push(Metric::new("single", "Single-core", m, "pts"));
    }
    v
}

/// Renderiza por um tempo fixo. Devolve a pontuação: centenas de raios por microssegundo.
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
            // Um bloco em uso mantém a imagem anterior: a tela nunca atrasa o teste.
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

// ---------------------------------------------------------------- Física CPU

fn run_physics(s: Stage, grains: u32) -> Option<Outcome> {
    let (n, steps) = match grains {
        0..=300_000 => (250_000, 1400),
        300_001..=700_000 => (500_000, 1200),
        _ => (1_000_000, 1000),
    };
    let pool = Pool::new(usize::MAX);
    let mut world = physics::World::new(n);
    s.phase("Simulando");
    let metrics = |i: u32, spent: Duration| {
        let t = spent.as_secs_f64().max(1e-9);
        vec![
            Metric::new("score", "Pontuação", n as f64 * i as f64 / t / 1e6 * 100.0, "pts"),
            Metric::new("steps", "Passos por segundo", i as f64 / t, "/s"),
        ]
    };
    let (mut spent, mut shown) = (Duration::ZERO, Instant::now());
    for i in 1..=steps {
        let t = Instant::now();
        world.step(&pool);
        spent += t.elapsed();
        // Desenhar não conta no tempo do teste.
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
    metrics.push(Metric::lower("time", "Tempo de cálculo", spent.as_secs_f64(), "s"));
    let label =
        if n == 1_000_000 { "1 milhão de partículas".into() } else { format!("{} mil partículas", n / 1000) };
    Some(Outcome {
        config: label,
        key: format!("physics|{n}"),
        score: Some(metrics[0].value),
        metrics,
        ..Default::default()
    })
}

// ---------------------------------------------------------------- Memória e carregamento

fn run_memory(s: Stage, drive: &str) -> Res<Option<Outcome>> {
    let (group, bit) = cpuinfo::best_cpu();
    let [l1, l2, l3] = cpuinfo::caches_of(group, bit);
    let l3_all = cpuinfo::topology().l3.max(l3);
    // Quatro vezes o L3, para a leitura vir mesmo da RAM, sem passar de um terço da memória livre.
    let (_, free) = win::memory();
    let mut max = 256 * MB;
    while max < 4 * l3_all && max < 1024 * MB {
        max *= 2;
    }
    while max > free / 3 && max > 64 * MB {
        max /= 2;
    }
    s.phase("Latência dos caches e da RAM");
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
        ("l1", "Cache L1", level(l1, 0)),
        ("l2", "Cache L2", level(l2, 2 * l1)),
        ("l3", "Cache L3", level(l3, 2 * l2)),
        ("ram", "RAM", curve.last().map(|p| p.1)),
    ] {
        metrics.extend(ns.map(|ns| Metric::lower(id, label, ns, "ns")));
    }
    let pool = Pool::new(usize::MAX);
    for (i, (id, label, op)) in
        [("read", "Leitura", Op::Read), ("write", "Gravação", Op::Write), ("copy", "Cópia", Op::Copy)]
            .into_iter()
            .enumerate()
    {
        s.phase(&format!("Velocidade da RAM: {}", label.to_lowercase()));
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
        Metric::lower("load", "Tempo total", r.pack_s + r.files_s, "s"),
        Metric::new("pack", "Leitura", r.packed as f64 / r.pack_s / 1e9, "GB/s"),
        Metric::new("unpack", "Descompactação", r.unpack_gbps, "GB/s"),
        Metric::new("files", "Arquivos pequenos", loading::FILES as f64 / r.files_s, "/s"),
    ]);
    let model = drive_model(drive);
    Ok(Some(Outcome {
        config: format!("Carregamento em {}", drive_label(drive, model.as_deref())),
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

// ---------------------------------------------------------------- Disco

fn run_disk(s: Stage, drive: &str, size_mb: u32) -> Res<Option<Outcome>> {
    const PREPARE: f64 = 0.15;
    let size = size_mb.clamp(256, 4096) as u64 * MB;
    let dir = disk::Scratch::new(drive, size)?;
    s.phase("Criando o arquivo de teste");
    let Some(target) = disk::Target::create(&dir.path("disco.bin"), size, &mut |p| s.progress(p * PREPARE))? else {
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
            metrics.push(Metric::lower(&avg, "Tempo médio de resposta", r.avg_us, "µs"));
            metrics.push(Metric::lower(&p99, "99% das respostas até", r.p99_us, "µs"));
        }
    }
    let model = drive_model(drive);
    let label = if size_mb >= 1024 { format!("{} GB", size_mb / 1024) } else { format!("{size_mb} MB") };
    Ok(Some(Outcome {
        config: format!("{} · {label}", drive_label(drive, model.as_deref())),
        key: format!("disk|{}|{size_mb}", model.as_deref().unwrap_or(drive)),
        metrics,
        ..Default::default()
    }))
}

// ---------------------------------------------------------------- IA Local

fn run_ai(s: Stage, ctx: &Arc<Ctx>) -> Res<Option<Outcome>> {
    s.phase("Velocidade da RAM");
    let (installed, free) = win::memory();
    let total = (free / 4).clamp(64 * MB, 512 * MB);
    let ram = memory::bandwidth(&Pool::new(usize::MAX), total as usize, Op::Read, &|| s.cancelled());
    let mut metrics = vec![Metric::new("ram", "Leitura da RAM", ram, "GB/s")];
    s.live(metrics.clone());
    if !s.progress(0.2) {
        return Ok(None);
    }
    let gpu = dedicated(ctx);
    let mut room = None;
    if let Some(a) = &gpu {
        s.phase("Velocidade da memória de vídeo");
        let r = ai::vram(a, &mut |now, p| {
            s.live(vec![metrics[0].clone(), Metric::new("vram", "Memória de vídeo", now, "GB/s")]);
            s.progress(0.2 + 0.8 * p)
        })?;
        let Some(v) = r else { return Ok(None) };
        metrics.push(Metric::new("vram", "Memória de vídeo", v.gbps, "GB/s"));
        metrics.push(Metric::new("budget", "Memória de vídeo livre para uso", v.budget as f64 / 1e9, "GB"));
        room = Some(ai::Room { bytes: v.budget as f64, gbps: v.gbps });
    }
    let name = gpu.map(|g| g.name);
    Ok(Some(Outcome {
        config: name.clone().unwrap_or_else(|| "Só RAM".into()),
        key: format!("ai|{}", name.as_deref().unwrap_or("ram")),
        models: ai::estimate(room, installed as f64, ram),
        metrics,
        gpu: name,
        ..Default::default()
    }))
}

// ---------------------------------------------------------------- Cena 3D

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
    /// Zero enquanto a cena é preparada.
    #[serde(default)]
    fps: f64,
    #[serde(default)]
    progress: f64,
    /// Duração de cada quadro, em ms, enviada no fim.
    #[serde(default)]
    frames: Vec<f32>,
    #[serde(default)]
    error: Option<String>,
}

/// Sinal de vida da janela 3D. Devolve `false` quando ela deve parar.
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
    s.phase("Abrindo a cena 3D");
    let options = serde_json::json!({ "width": size.0, "height": size.1, "quality": quality, "seconds": seconds });
    let _scene = app::Scene::open(ctx, "bench", options)?;
    let opened = Instant::now();
    let (renderer, times) = loop {
        if !s.0.sleep(Duration::from_millis(100)) {
            return Ok(None);
        }
        let Some((age, b)) = BEAT.lock().as_ref().map(|b| (b.at.elapsed(), b.args.clone())) else {
            if opened.elapsed() > SCENE_OPEN {
                return Err(ApiError::new("A janela 3D não respondeu. Atualize o driver de vídeo e tente de novo."));
            }
            continue;
        };
        match b.error.as_deref() {
            Some("closed") => return Ok(None),
            Some("lost") => return Err(ApiError::new("O driver de vídeo reiniciou durante o teste.")),
            Some(_) => return Err(ApiError::new("Esta placa de vídeo ou o driver não conseguiu desenhar a cena.")),
            None => {}
        }
        if !b.frames.is_empty() {
            break (b.renderer, b.frames);
        }
        if b.fps > 0.0 {
            if age > SCENE_LOST {
                return Err(ApiError::new("A janela 3D parou de responder."));
            }
            s.phase("Desenhando");
            s.live(vec![Metric::new("fps", "FPS agora", b.fps, "FPS")]);
            s.progress(b.progress);
        } else if opened.elapsed() > SCENE_COMPILE {
            return Err(ApiError::new("O driver de vídeo não conseguiu preparar a cena 3D."));
        } else {
            s.phase("Preparando os shaders");
        }
    };
    let f = smoothness(&times).ok_or_else(|| ApiError::new("A cena terminou com poucos quadros para medir."))?;
    let mpx = size.0 as f64 * size.1 as f64 / 1e6;
    let name = match quality {
        Quality::Low => "Baixo",
        Quality::Medium => "Médio",
        Quality::High => "Alto",
        Quality::Ultra => "Ultra",
    };
    let gpu = app::clean_renderer(&renderer);
    Ok(Some(Outcome {
        config: format!("{}×{} · {name} · {}", size.0, size.1, time_label(seconds)),
        key: format!("scene|{}x{}|{name}", size.0, size.1),
        score: Some(f.avg * mpx),
        metrics: vec![
            Metric::new("score", "Pontuação", f.avg * mpx, "pts"),
            Metric::new("fps", "FPS médio", f.avg, "FPS"),
            Metric::new("low1", "1% low", f.low1, "FPS"),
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
    fn opcoes_vindas_da_interface() {
        let j = |v: &str| serde_json::from_str::<Job>(v).unwrap();
        assert!(matches!(j(r#"{"id":"render","mode":"both","seconds":15}"#), Job::Render { mode: Mode::Both, .. }));
        assert!(matches!(j(r#"{"id":"disk","drive":"C:","sizeMb":1024}"#), Job::Disk { size_mb: 1024, .. }));
        assert!(matches!(j(r#"{"id":"ai"}"#), Job::Ai));
        let s = r#"{"id":"scene","width":1920,"height":1080,"quality":"ultra","seconds":30}"#;
        assert!(matches!(j(s), Job::Scene { quality: Quality::Ultra, .. }));
    }

    #[test]
    fn render_publica_imagem_e_salva_o_resultado() {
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
