//! Stress test de CPU e GPU com corte térmico obrigatório e conferência de estabilidade.
//!
//! O backend manda em tudo: a janela 3D só desenha e informa que está viva. Se ela travar, o teste acaba.

mod log;

use crate::app::{clean_renderer, Scene};
use crate::core::heavy::Heavy;
use crate::core::hwwatch::{HwEvent, HwWatch};
use crate::core::load::{Kind, Load};
use crate::core::outcome::{span, End, Outcome};
use crate::core::providers::Limit;
use crate::core::telemetry::Snapshot;
use crate::core::win::now_ms;
use crate::core::worker::{Status, Worker};
use crate::core::{ApiError, Ctx, Res, SensorValue};
pub use log::Entry;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(200);
/// Sem leitura de temperatura não há corte automático: o teste fica curto.
const BLIND_SECONDS: u32 = 120;
const SENSOR_LOST: Duration = Duration::from_secs(6);
/// O ponto mais quente do chip trabalha acima da média: 15 a 20 °C é normal nas GPUs atuais.
const HOTSPOT_MARGIN: f64 = 17.0;
/// Tempo para a janela 3D abrir e, depois, para o driver compilar os shaders.
const GPU_OPEN: Duration = Duration::from_secs(20);
const GPU_COMPILE: Duration = Duration::from_secs(90);
const GPU_LOST: Duration = Duration::from_secs(6);
/// GPUs em repouso só mostram a temperatura alguns segundos depois de acordar.
const GPU_WAKE: Duration = Duration::from_secs(12);
/// O clock demora alguns segundos para se acomodar sob carga.
const SETTLE: Duration = Duration::from_secs(5);
const MAX_POINTS: usize = 600;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartArgs {
    pub cpu: bool,
    pub gpu: bool,
    #[serde(default)]
    pub kind: Kind,
    /// `0` = todos os processadores lógicos.
    #[serde(default)]
    pub threads: usize,
    /// `0` = até a pessoa parar.
    #[serde(default)]
    pub seconds: u32,
    pub cpu_limit: f64,
    pub gpu_limit: f64,
    /// A pessoa aceitou um teste curto sem leitura de temperatura.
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
    /// Menor clock sob carga, depois da acomodação inicial.
    pub cpu_mhz_min: Option<f64>,
    pub gpu_mhz_min: Option<f64>,
}

/// Curvas do teste inteiro. Ao encher, metade dos pontos sai e o passo dobra.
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
    /// Blocos de cálculo conferidos.
    checks: u64,
    errors: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuPart {
    /// GPU que está desenhando, segundo o driver. `null` até a janela 3D responder.
    renderer: Option<String>,
    fps: f64,
    frame_ms: f64,
    /// Conferências de cálculo concluídas.
    checks: u32,
    /// Conferências em que a GPU errou.
    artifacts: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// A janela 3D ainda está abrindo.
    pub starting: bool,
    pub elapsed: f64,
    pub seconds: u32,
    cpu_limit: f64,
    gpu_limit: f64,
    blind: bool,
    cpu: Option<CpuPart>,
    gpu: Option<GpuPart>,
    pub peak: Peak,
    /// Motivos de redução de clock vistos durante o teste.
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

/// Leituras exibidas na barra da janela 3D.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hud {
    elapsed: f64,
    seconds: u32,
    cpu_temp: SensorValue,
    gpu_temp: SensorValue,
    gpu_w: SensorValue,
}

/// Sinal de vida da janela 3D. Devolve `None` quando ela deve parar de desenhar.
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
    let none = || SensorValue::unavailable("GPU não encontrada");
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

/// Leitura da GPU que passou do corte: o nome dela, o valor e o limite.
fn gpu_over(s: &Snapshot, limit: f64) -> Option<(&'static str, f64, f64)> {
    let hot = s.gpus.iter().filter_map(|g| g.hotspot.get()).reduce(f64::max);
    [("GPU", hottest_gpu(s), limit), ("ponto mais quente da GPU", hot, limit + HOTSPOT_MARGIN)]
        .into_iter()
        .find_map(|(name, v, limit)| Some((name, v.filter(|v| *v >= limit)?, limit)))
}

/// Diz se o teste rodaria sem leitura de temperatura. Sem a concordância da pessoa, isso é um erro.
pub fn check_sensors(ctx: &Ctx, cpu: bool, gpu: bool, allow_blind: bool) -> Res<bool> {
    let s = ctx.hub.latest();
    let no_cpu = cpu && s.cpu.temp.get().is_none();
    let no_gpu = gpu && hottest_gpu(&s).is_none() && !s.gpus.iter().any(|g| g.asleep);
    let blind = no_cpu || no_gpu;
    if blind && !allow_blind {
        let what = if no_cpu { "da CPU" } else { "da GPU" };
        return Err(ApiError {
            code: "no_sensor",
            message: format!(
                "Este PC não informa a temperatura {what} agora, então o corte automático não funcionaria."
            ),
        });
    }
    Ok(blind)
}

pub fn start(ctx: &Arc<Ctx>, a: StartArgs) -> Res<()> {
    if !a.cpu && !a.gpu {
        return Err(ApiError::invalid("Escolha CPU, GPU ou os dois."));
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
    let heavy = Heavy::begin("stress test")?;
    let c = ctx.clone();
    W.start("stress", first, move |w| {
        let _heavy = heavy;
        let started = now_ms();
        let end = run(w, &c, &a).unwrap_or_else(|e| End::new(Outcome::Failed, "O teste não começou", e.message));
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

/// Encerra e espera as threads pararem. Usado ao fechar a janela ou sair do app.
pub fn shutdown() {
    W.stop_and_wait(Duration::from_secs(5));
}

pub fn history(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Entry>> {
    Ok(log::read(ctx))
}

pub fn clear_history(ctx: &Arc<Ctx>, _: ()) -> Res<()> {
    log::clear(ctx)
}

/// A janela 3D foi fechada pela pessoa (Alt+F4 ou barra de tarefas).
pub fn scene_closed() {
    if let Some(b) = BEAT.lock().as_mut().filter(|b| b.error.is_none()) {
        b.error = Some("closed".into());
    }
}

/// Abre a cena e espera o primeiro quadro. `Err(Some(fim))` encerra o teste sem ser um erro do aplicativo.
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
            None if t.elapsed() > GPU_OPEN => {
                return Err(ApiError::new("A janela 3D não respondeu. Atualize o driver de vídeo e tente de novo."))
            }
            _ if t.elapsed() > GPU_COMPILE => {
                return Err(ApiError::new("O driver de vídeo não conseguiu preparar a cena 3D."))
            }
            _ => {}
        }
    }
}

fn stopped(t: f64) -> End {
    End::new(Outcome::Stopped, "Encerrado por você", format!("O teste rodou por {} sem encontrar erros.", span(t)))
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

        // Temperatura primeiro: é a verificação que protege o hardware.
        if let Some(v) = s.cpu.temp.get().filter(|v| a.cpu && *v >= a.cpu_limit) {
            break too_hot("CPU", v, a.cpu_limit, t);
        }
        if let Some((what, v, limit)) = gpu_over(&s, a.gpu_limit).filter(|_| a.gpu) {
            break too_hot(what, v, limit, t);
        }
        if let Some(part) = seen.lost(a.cpu, a.gpu, Instant::now()) {
            break End::new(
                Outcome::Stopped,
                "Encerrado por segurança",
                format!("A temperatura da {part} parou de ser informada."),
            );
        }
        if let Some(l) = load.as_ref().filter(|l| l.errors() > 0) {
            break End::new(
                Outcome::Failed,
                "A CPU errou um cálculo",
                format!(
                    "Processador lógico {}. O sistema está instável: reduza overclock, undervolt ou o perfil XMP/EXPO.",
                    l.bad_cpus().iter().map(u32::to_string).collect::<Vec<_>>().join(", ")
                ),
            );
        }
        if a.gpu {
            if let Some(e) = gpu_problem(beat) {
                break e;
            }
        }
        if let Some(e) = events.first() {
            break End::new(
                Outcome::Failed,
                "O Windows registrou um erro de hardware",
                format!("{}. O sistema não está estável sob carga.", e.text),
            );
        }
        if a.seconds > 0 && t.as_secs() >= a.seconds as u64 {
            break End::new(
                Outcome::Passed,
                "Aprovado",
                format!("{} sob carga, sem erros de cálculo nem de hardware.", span(a.seconds as f64)),
            );
        }
    };
    drop(load);
    let late = watch.refresh().to_vec();
    if end.outcome == Outcome::Passed && !late.is_empty() {
        let text = format!("{}. O sistema não está estável sob carga.", late[0].text);
        w.update(|s| s.events = late);
        return Ok(End::new(Outcome::Failed, "O Windows registrou um erro de hardware", text));
    }
    Ok(end)
}

/// Quando cada temperatura chegou pela última vez em uma leitura nova. Se a telemetria travar, a última leitura se
/// repete para sempre: sem olhar o instante dela, o corte térmico ficaria cego sem perceber.
struct Seen {
    ts: u64,
    /// `None` = já não havia leitura no início, e a pessoa aceitou o teste curto sem ela.
    cpu: Option<Instant>,
    gpu: Option<Instant>,
    /// GPU de notebook acordando: a primeira leitura demora mais.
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

    /// Devolve se a leitura é nova.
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

fn too_hot(what: &str, v: f64, limit: f64, t: Duration) -> End {
    End::new(
        Outcome::Failed,
        format!("Corte térmico: {what} a {v:.0} °C"),
        format!(
            "O teste parou sozinho ao chegar ao limite de {limit:.0} °C, depois de {}. Verifique poeira, pasta térmica e ventoinhas.",
            span(t.as_secs_f64())
        ),
    )
}

fn gpu_problem(beat: Option<(Duration, GpuPart, Option<String>)>) -> Option<End> {
    let (age, part, error) = beat?;
    if let Some(e) = error {
        return Some(match e.as_str() {
            "closed" => End::new(Outcome::Stopped, "Encerrado por você", "A janela 3D foi fechada."),
            "lost" => End::new(
                Outcome::Failed,
                "A GPU parou de responder",
                "O driver de vídeo reiniciou durante o teste. Reduza overclock ou undervolt e atualize o driver.",
            ),
            _ => End::new(Outcome::Failed, "Falha na cena 3D", e),
        });
    }
    if part.artifacts > 0 {
        return Some(End::new(
            Outcome::Failed,
            "A GPU errou um cálculo",
            "O resultado de uma conta conferida saiu diferente do correto. É sinal de instabilidade: reduza o overclock do núcleo ou da memória.",
        ));
    }
    (age > GPU_LOST).then(|| {
        End::new(Outcome::Failed, "A cena 3D parou de responder", "A janela foi fechada ou o driver de vídeo travou.")
    })
}

/// Picos, menores clocks e motivos de limitação vistos até agora.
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
    max(&mut p.cpu_temp, s.cpu.temp.get());
    max(&mut p.gpu_temp, g.and_then(|g| g.temp.get()));
    max(&mut p.gpu_hotspot, g.and_then(|g| g.hotspot.get()));
    max(&mut p.cpu_w, s.cpu.power_w.get());
    max(&mut p.gpu_w, g.and_then(|g| g.power_w.get()));
    if t < SETTLE {
        return;
    }
    if a.cpu {
        min(&mut p.cpu_mhz_min, s.cpu.clock_avg_mhz.get());
        for l in &s.cpu.limits {
            if !x.cpu_limits.contains(l) {
                x.cpu_limits.push(*l);
            }
        }
    }
    if a.gpu {
        min(&mut p.gpu_mhz_min, g.and_then(|g| g.core_mhz.get()));
        // Tensão no limite é o estado normal da GPU em carga total.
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

    #[test]
    fn nome_da_gpu() {
        assert_eq!(
            clean_renderer(
                "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Laptop GPU (0x00002520) Direct3D11 vs_5_0 ps_5_0, D3D11)"
            ),
            "NVIDIA GeForce RTX 3060 Laptop GPU"
        );
        assert_eq!(clean_renderer("Adreno 740"), "Adreno 740");
    }

    #[test]
    fn corte_da_gpu_olha_tambem_o_ponto_mais_quente() {
        let at = |temp: f64, hotspot: Option<f64>| {
            let mut g = crate::core::providers::gpu::GpuLive::for_test();
            g.temp = SensorValue::of(temp);
            g.hotspot = SensorValue::from_opt(hotspot, SensorValue::Unsupported);
            gpu_over(&Snapshot { gpus: vec![g], ..Default::default() }, 88.0)
        };
        assert_eq!(at(86.0, Some(94.8)), None);
        assert_eq!(at(88.0, None), Some(("GPU", 88.0, 88.0)));
        assert_eq!(at(80.0, Some(106.0)), Some(("ponto mais quente da GPU", 106.0, 105.0)));
    }

    #[test]
    fn telemetria_parada_conta_como_sensor_perdido() {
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
        // A mesma leitura repetida não conta como sinal de vida.
        assert!(!seen.note(&hot, at(5)));
        assert_eq!(seen.lost(true, false, at(5)), None);
        assert_eq!(seen.lost(true, true, at(7)), Some("CPU"));
        assert_eq!(seen.lost(false, true, at(7)), Some("GPU"));
        // Leituras novas, mas sem a GPU.
        assert!(seen.note(&s(2, Some(81.0), None, false), at(7)));
        assert_eq!((seen.lost(true, false, at(8)), seen.lost(true, true, at(8))), (None, Some("GPU")));
        // GPU em repouso no início ganha mais tempo.
        let seen = Seen::new(&s(1, Some(50.0), None, true), t0);
        assert_eq!((seen.lost(false, true, at(10)), seen.lost(false, true, at(13))), (None, Some("GPU")));
        // Teste aceito sem o sensor da CPU: só a GPU continua vigiada.
        let seen = Seen::new(&s(1, None, Some(60.0), false), t0);
        assert_eq!(seen.lost(true, false, at(60)), None);
        assert_eq!(seen.lost(true, true, at(60)), Some("GPU"));
    }

    #[test]
    fn serie_longa_nao_cresce_sem_limite() {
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
    fn problemas_da_gpu() {
        let ok = GpuPart { fps: 60.0, ..Default::default() };
        let s = Duration::from_secs;
        assert!(gpu_problem(Some((s(1), ok.clone(), None))).is_none());
        assert_eq!(gpu_problem(Some((s(30), ok.clone(), None))).unwrap().outcome, Outcome::Failed);
        assert_eq!(gpu_problem(Some((s(0), ok.clone(), Some("closed".into())))).unwrap().outcome, Outcome::Stopped);
        assert_eq!(gpu_problem(Some((s(0), ok.clone(), Some("lost".into())))).unwrap().outcome, Outcome::Failed);
        assert_eq!(gpu_problem(Some((s(0), GpuPart { artifacts: 1, ..ok }, None))).unwrap().outcome, Outcome::Failed);
    }

    /// Sem sensores (Wine), o teste exige confirmação, roda curto e fica registrado.
    #[test]
    fn teste_de_cpu_completo() {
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
        assert!(s.cpu.unwrap().checks > 0);
        let h = log::read(&ctx);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].end.outcome, Outcome::Passed);
        log::clear(&ctx).unwrap();
        assert!(log::read(&ctx).is_empty());
    }
}
