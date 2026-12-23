//! Detector de Gargalo: o que limita o FPS agora e ao longo de uma partida.

mod verdict;

use crate::core::fmt::num;
use crate::core::frametimes::{smoothness, Smoothness};
use crate::core::lease::Leased;
use crate::core::outcome::span;
use crate::core::paths::{read_json, write_json};
use crate::core::procs::ThreadSampler;
use crate::core::providers::Limit;
use crate::core::sys::display;
use crate::core::telemetry::{Fps, Snapshot};
use crate::core::win::{self, now_ms};
use crate::core::worker::{Status as JobStatus, Worker};
use crate::core::{fps, ApiError, Ctx, Res, SensorValue};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use verdict::{explain, judge, tips, Reading, Verdict};

const FILE: &str = "bottleneck.json";
const KEEP: usize = 30;
/// Tempo para a pessoa abrir ou voltar ao jogo depois de clicar em iniciar.
const WAIT: Duration = Duration::from_secs(180);
/// Menos leituras que isto não sustentam uma conclusão.
const MIN_SAMPLES: usize = 10;

/// Guarda o último programa usado e as threads dele entre uma consulta e outra.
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
        // O programa fechou: sem nome, não há o que analisar.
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
    /// Programa em primeiro plano, ou o último que esteve, enquanto continuar aberto.
    process: Option<String>,
    fps: Option<Fps>,
    fps_error: Option<ApiError>,
    /// Thread mais ocupada do programa, em % de um núcleo.
    thread: Option<f64>,
    monitor_hz: Option<u32>,
    verdict: Verdict,
    text: String,
    tips: &'static [&'static str],
}

fn load(v: &SensorValue) -> Option<f64> {
    v.get()
}

fn reading(s: &Snapshot, thread: Option<f64>, fps: Option<f64>) -> Reading {
    let g = s.gpu();
    Reading {
        cpu: load(&s.cpu.load),
        core: s.cpu.cores.get(s.cpu.top_core).map(|c| *c as f64),
        thread,
        gpu: g.and_then(|g| load(&g.load)),
        vram: g.and_then(|g| Some(load(&g.vram_used)? / load(&g.vram_total).filter(|t| *t > 0.0)? * 100.0)),
        ram: (s.ram.total > 0.0).then_some(s.ram.load),
        fps,
    }
}

fn monitor_hz() -> Option<u32> {
    display::monitors().iter().find(|m| m.primary).map(|m| m.current.hz).filter(|h| *h > 1)
}

pub fn now(ctx: &Arc<Ctx>, _: ()) -> Res<Now> {
    let watch = NOW.get(|| Ok(Mutex::default()))?;
    let mut w = watch.lock();
    w.update();
    let fps_error = fps::watch(&ctx.hub).err();
    let fps = ctx.hub.fps.read().clone().filter(|f| w.pid.is_none_or(|p| p == f.pid));
    let r = reading(&ctx.hub.latest(), w.thread, fps.as_ref().map(|f| f.fps));
    let hz = monitor_hz();
    let verdict = judge(&r);
    Ok(Now {
        process: w.pid.map(|_| w.name.clone()),
        fps,
        fps_error,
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
    /// "waiting" enquanto o jogo não está em primeiro plano; depois "measuring".
    phase: &'static str,
    process: Option<String>,
    elapsed: f64,
    /// A sessão roda, mas sem FPS.
    fps_error: Option<ApiError>,
    /// Relatório pronto, também salvo no histórico.
    done: Option<u64>,
    error: Option<String>,
}

/// Média e pico de uma medida ao longo da sessão.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Stat {
    avg: f64,
    max: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    id: u64,
    process: String,
    seconds: f64,
    verdict: Verdict,
    /// O limite mudou bastante ao longo da partida.
    mixed: bool,
    title: String,
    text: String,
    tips: Vec<String>,
    /// % do tempo em cada situação.
    shares: Vec<(Verdict, f64)>,
    fps: Option<Smoothness>,
    cpu: Option<Stat>,
    core: Option<Stat>,
    thread: Option<Stat>,
    gpu: Option<Stat>,
    vram: Option<Stat>,
    ram: Option<Stat>,
    cpu_temp: Option<Stat>,
    gpu_temp: Option<Stat>,
}

struct Sample {
    r: Reading,
    cpu_temp: Option<f64>,
    gpu_temp: Option<f64>,
    /// CPU e GPU reduzindo o clock por temperatura.
    hot: (bool, bool),
}

pub fn start(ctx: &Arc<Ctx>, a: StartArgs) -> Res<JobStatus<Session>> {
    if !(10..=1800).contains(&a.seconds) {
        return Err(ApiError::invalid("Escolha uma duração entre 10 s e 30 min."));
    }
    let c = ctx.clone();
    JOB.start("gargalo", Session { seconds: a.seconds, phase: "waiting", ..Default::default() }, move |w| {
        match run(&c, w, a.seconds) {
            Ok(Some(r)) => {
                let id = r.id;
                match save(&c, |l| l.push(r)) {
                    Ok(()) => w.update(|s| s.done = Some(id)),
                    Err(e) => w.update(|s| s.error = Some(e.message)),
                }
            }
            Ok(None) => {}
            Err(e) => w.update(|s| s.error = Some(e.message)),
        }
    })?;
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

/// `None` = interrompida antes de ter dados suficientes.
fn run(ctx: &Arc<Ctx>, w: &'static Worker<Session>, seconds: u32) -> Res<Option<Report>> {
    let _fast = ctx.hub.fast();
    let error = fps::watch(&ctx.hub).err();
    let measured = error.is_none();
    w.update(|s| s.fps_error = error);

    // Espera um programa em primeiro plano. Com o medidor de FPS, exige que ele esteja desenhando.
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
            return Err(ApiError::new("Nenhum jogo apareceu em primeiro plano. Inicie a sessão e volte ao jogo."));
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
    let mut ms: Vec<f32> = vec![];
    let mut from = win::qpc();
    let t = Instant::now();
    let mut stopped = false;
    while t.elapsed() < Duration::from_secs(seconds as u64) {
        if !w.sleep(Duration::from_millis(500)) {
            stopped = true;
            break;
        }
        if fps::process_name(pid).as_deref() != Some(&name) {
            break; // O jogo fechou.
        }
        if measured {
            if let Ok(m) = fps::watch(&ctx.hub) {
                let (new, last) = m.since(from);
                if ctx.hub.fps.read().as_ref().is_some_and(|f| f.pid == pid) {
                    ms.extend(new);
                }
                from = last;
            }
        }
        let thread = threads.sample(pid);
        // Fora do jogo (Alt+Tab), as leituras não dizem nada sobre ele.
        if fps::foreground() == Some(pid) {
            let s = ctx.hub.latest();
            let f = ctx.hub.fps.read().as_ref().filter(|f| f.pid == pid).map(|f| f.fps);
            samples.push(Sample {
                r: reading(&s, thread, f),
                cpu_temp: s.cpu.temp.get(),
                gpu_temp: s.gpu().and_then(|g| g.temp.get()),
                hot: (
                    s.cpu.limits.contains(&Limit::Thermal),
                    s.gpu().is_some_and(|g| g.limits.contains(&Limit::Thermal)),
                ),
            });
        }
        w.update(|s| s.elapsed = t.elapsed().as_secs_f64());
    }
    if samples.len() < MIN_SAMPLES {
        return if stopped {
            Ok(None)
        } else {
            Err(ApiError::new("O jogo ficou pouco tempo em primeiro plano para uma conclusão."))
        };
    }
    Ok(Some(report(&name, t.elapsed().as_secs_f64(), &samples, &ms, monitor_hz())))
}

fn stat(v: impl Iterator<Item = Option<f64>>) -> Option<Stat> {
    let v: Vec<f64> = v.flatten().collect();
    (!v.is_empty())
        .then(|| Stat { avg: v.iter().sum::<f64>() / v.len() as f64, max: v.iter().fold(f64::MIN, |a, b| a.max(*b)) })
}

fn report(process: &str, seconds: f64, samples: &[Sample], ms: &[f32], hz: Option<u32>) -> Report {
    let n = samples.len() as f64;
    let verdicts: Vec<Verdict> = samples.iter().map(|s| judge(&s.r)).collect();
    let mut shares: Vec<(Verdict, f64)> = [Verdict::Gpu, Verdict::Cpu, Verdict::Vram, Verdict::None, Verdict::Unknown]
        .into_iter()
        .map(|v| (v, verdicts.iter().filter(|x| **x == v).count() as f64 / n * 100.0))
        .filter(|(_, p)| *p > 0.0)
        .collect();
    shares.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (verdict, share) = shares[0];
    let mixed = share < 60.0;
    let of = |f: fn(&Sample) -> Option<f64>| stat(samples.iter().map(f));
    let fps = smoothness(ms);
    let avg = Reading {
        cpu: of(|s| s.r.cpu).map(|s| s.avg),
        core: of(|s| s.r.core).map(|s| s.avg),
        thread: of(|s| s.r.thread).map(|s| s.avg),
        gpu: of(|s| s.r.gpu).map(|s| s.avg),
        vram: of(|s| s.r.vram).map(|s| s.avg),
        ram: of(|s| s.r.ram).map(|s| s.avg),
        fps: fps.map(|f| f.avg),
    };
    let title = match (mixed, verdict) {
        (true, _) => "O limite variou durante a partida",
        (_, Verdict::Cpu) => "A CPU limitou o jogo",
        (_, Verdict::Gpu) => "A GPU limitou o jogo",
        (_, Verdict::Vram) => "A memória de vídeo limitou o jogo",
        (_, Verdict::None) => "Nada chegou ao limite",
        (_, Verdict::Unknown) => "Sem leitura da GPU",
    };
    let mut text = explain(verdict, &avg, hz);
    if mixed {
        text = format!("{} foi o mais frequente, em {}% do tempo. {text}", name_of(verdict), num(share, 0));
    } else if verdict != Verdict::Unknown {
        text = format!("Em {}% de {}: {}", num(share, 0), span(seconds), lower(&text));
    }
    let mut list: Vec<String> = vec![];
    let hot = |f: fn(&Sample) -> bool| samples.iter().filter(|s| f(s)).count() as f64 / n * 100.0;
    let (cpu_hot, gpu_hot) = (hot(|s| s.hot.0), hot(|s| s.hot.1));
    if cpu_hot >= 5.0 {
        list.push(format!(
            "A CPU reduziu a velocidade por temperatura em {}% do tempo. Limpe o cooler e confira a pasta térmica.",
            num(cpu_hot, 0)
        ));
    }
    if gpu_hot >= 5.0 {
        list.push(format!(
            "A GPU reduziu a velocidade por temperatura em {}% do tempo. Melhore a ventilação do gabinete.",
            num(gpu_hot, 0)
        ));
    }
    if avg.ram.is_some_and(|r| r >= verdict::RAM_HIGH) {
        list.push(
            "A memória RAM ficou quase cheia. Feche programas em segundo plano ou considere mais memória.".into(),
        );
    }
    list.extend(tips(verdict, avg.fps.is_some()).iter().map(|t| t.to_string()));
    Report {
        id: now_ms(),
        process: process.into(),
        seconds,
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

fn name_of(v: Verdict) -> &'static str {
    match v {
        Verdict::Cpu => "CPU no limite",
        Verdict::Gpu => "GPU no limite",
        Verdict::Vram => "Memória de vídeo no limite",
        Verdict::None => "Nada no limite",
        Verdict::Unknown => "Sem leitura da GPU",
    }
}

fn lower(s: &str) -> String {
    // Siglas e "O FPS" continuam como estão.
    let mut c = s.chars();
    match (c.next(), c.next()) {
        (Some(a), Some(b)) if a.is_uppercase() && !b.is_uppercase() => {
            a.to_lowercase().chain(s.chars().skip(1)).collect()
        }
        _ => s.into(),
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
    write_json(&path, &l).map_err(|e| ApiError::from(e).context("Não foi possível salvar o relatório"))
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
            },
            cpu_temp: Some(80.0),
            gpu_temp: None,
            hot: (true, false),
        }
    }

    #[test]
    fn resume_a_partida() {
        let s: Vec<Sample> = (0..100).map(|i| if i < 80 { sample(98.0, 50.0) } else { sample(60.0, 97.0) }).collect();
        let r = report("jogo.exe", 60.0, &s, &[11.1; 500], Some(165));
        assert_eq!((r.verdict, r.mixed), (Verdict::Gpu, false));
        assert_eq!(r.shares, [(Verdict::Gpu, 80.0), (Verdict::Cpu, 20.0)]);
        assert!(r.text.starts_with("Em 80% de 1 min: a placa de vídeo"), "{}", r.text);
        assert!(r.tips[0].contains("temperatura em 100%") && r.tips[1].contains("RAM"));
        assert!((r.fps.unwrap().avg - 90.09).abs() < 0.1);
        assert_eq!(r.gpu, Some(Stat { avg: 90.4, max: 98.0 }));
        assert_eq!(r.gpu_temp, None);
    }

    #[test]
    fn limite_variavel_e_dito_como_tal() {
        let s: Vec<Sample> =
            (0..100).map(|i| if i % 2 == 0 { sample(98.0, 50.0) } else { sample(60.0, 97.0) }).collect();
        let r = report("jogo.exe", 60.0, &s, &[], None);
        assert!(r.mixed && r.text.contains("50% do tempo") && r.fps.is_none());
    }

    #[test]
    fn historico_guarda_os_ultimos() {
        let ctx = Ctx::new(Paths::at(temp_dir("gargalo")));
        for i in 0..KEEP + 3 {
            let mut r = report("jogo.exe", 30.0, &[sample(98.0, 1.0)], &[], None);
            r.id = i as u64;
            save(&ctx, |l| l.push(r)).unwrap();
        }
        let l = history(&ctx, ()).unwrap();
        assert_eq!((l.len(), l[0].id), (KEEP, KEEP as u64 + 2));
        assert_eq!(delete(&ctx, IdArgs { id: l[0].id }).unwrap().len(), KEEP - 1);
    }
}
