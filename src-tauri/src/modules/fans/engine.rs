//! Motor das curvas: uma leitura por segundo, com devolução ao controle automático em qualquer saída.
//!
//! Três proteções, da mais comum à mais rara:
//! 1. ao desligar, fechar o app ou perder a leitura de temperatura, a ventoinha volta ao automático;
//! 2. se o app cair, um processo guardião devolve o que o sidecar não controla (placa de vídeo e firmware);
//! 3. se os dois forem encerrados, o arquivo de pendências é tratado na próxima abertura.

use super::curve::{Curve, Follower, CRITICAL_CPU, CRITICAL_GPU};
use super::Config;
use crate::core::gpuctl;
use crate::core::paths::{read_json, write_json, Paths};
use crate::core::providers::adlx::FanState;
use crate::core::providers::vendor;
use crate::core::telemetry::Snapshot;
use crate::core::win::{now_ms, CREATE_NO_WINDOW};
use crate::core::wmi::Wmi;
use crate::core::{ApiError, Ctx, Res};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const HELD: &str = "fans_held.json";
const TICK: Duration = Duration::from_secs(1);
/// O valor é reenviado neste intervalo: o sidecar solta a ventoinha sem renovação e o driver a solta ao suspender.
const RENEW: Duration = Duration::from_secs(8);
/// Uma falha rápida de leitura não derruba o controle.
const MISSING: Duration = Duration::from_secs(5);
const STALE_MS: u64 = 6000;
const MAX_FAILS: u32 = 3;

/// Situação de uma curva em uso.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurveLive {
    pub temp: Option<f64>,
    /// Temperatura que está valendo, com a histerese.
    pub held: Option<f64>,
    pub percent: Option<f64>,
    pub critical: bool,
    pub note: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct FanLive {
    pub target: Option<f64>,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Runtime {
    alive: bool,
    /// Curva pedida pelo perfil do jogo aberto.
    pub game: Option<u32>,
    /// Ventoinha sendo identificada, a 100%, até este instante.
    pub probe: Option<(String, Instant)>,
    pub fans: HashMap<String, FanLive>,
    pub curves: HashMap<u32, CurveLive>,
}

pub static RUN: Mutex<Option<Runtime>> = Mutex::new(None);
static STOP: AtomicBool = AtomicBool::new(false);

pub fn with<R>(f: impl FnOnce(&mut Runtime) -> R) -> R {
    f(RUN.lock().get_or_insert_with(Default::default))
}

fn wanted(r: &Runtime, on: bool) -> bool {
    !STOP.load(Ordering::Relaxed) && (on || r.game.is_some() || r.probe.as_ref().is_some_and(|p| p.1 > Instant::now()))
}

/// Sobe o motor se houver o que controlar.
pub fn ensure(ctx: &Arc<Ctx>) {
    if !ctx.elevated {
        return;
    }
    let on = super::config(ctx).on;
    let start = with(|r| {
        let go = !r.alive && wanted(r, on);
        r.alive |= go;
        go
    });
    if !start {
        return;
    }
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new().name("ventoinhas".into()).spawn(move || run(&ctx));
    if spawned.is_err() {
        with(|r| r.alive = false);
    }
}

pub fn is_running() -> bool {
    with(|r| r.alive)
}

/// Devolve todas as ventoinhas e espera o motor terminar.
pub fn stop() {
    STOP.store(true, Ordering::Relaxed);
    let t = Instant::now();
    while is_running() && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn run(ctx: &Arc<Ctx>) {
    /// Uma falha interna também conta como saída: o motor pode ser ligado de novo.
    struct Alive;
    impl Drop for Alive {
        fn drop(&mut self) {
            if std::thread::panicking() {
                with(|r| r.alive = false);
            }
        }
    }
    let _alive = Alive;
    let _steady = ctx.hub.steady();
    let mut e = Engine::new(ctx.clone());
    loop {
        let cfg = super::config(ctx);
        if with(|r| !wanted(r, cfg.on)) {
            e.release_all();
            // Alguém pode ter religado enquanto as ventoinhas eram devolvidas.
            let done = with(|r| {
                let done = !wanted(r, super::config(ctx).on);
                if done {
                    r.alive = false;
                    r.fans.clear();
                    r.curves.clear();
                }
                done
            });
            if done {
                return;
            }
        }
        e.tick(&cfg);
        let next = Instant::now() + TICK;
        while Instant::now() < next && !STOP.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

enum Temp {
    Value(f64),
    /// GPU de notebook em repouso: fria por definição.
    Asleep,
    Missing,
}

struct Take {
    last: f64,
    at: Instant,
    fails: u32,
}

struct Engine {
    ctx: Arc<Ctx>,
    held: HashMap<String, Take>,
    followers: HashMap<u32, Follower>,
    missing: HashMap<u32, Instant>,
    /// Desistiu destas depois de falhas seguidas; volta a tentar quando a configuração mudar.
    refused: HashMap<String, String>,
    seen: Config,
    guard: Option<Guard>,
    last: Instant,
}

impl Engine {
    fn new(ctx: Arc<Ctx>) -> Self {
        Self {
            ctx,
            held: HashMap::new(),
            followers: HashMap::new(),
            missing: HashMap::new(),
            refused: HashMap::new(),
            seen: Config::default(),
            guard: None,
            last: Instant::now(),
        }
    }

    fn temp(&self, s: &Snapshot, source: &str) -> Temp {
        let v = match source {
            "cpu" => s.cpu.temp.get(),
            "gpu" => match s.gpu() {
                Some(g) if g.asleep => return Temp::Asleep,
                g => g.and_then(|g| g.temp.get()),
            },
            id => self.ctx.hub.table.lock().value(id),
        };
        v.map_or(Temp::Missing, Temp::Value)
    }

    /// Rotação pedida pela curva; `None` = devolver ao automático.
    fn follow(&mut self, c: &Curve, s: &Snapshot, seconds: f64) -> CurveLive {
        let (mut temps, mut critical, mut missing) = (vec![], false, now_ms().saturating_sub(s.ts) > STALE_MS);
        for src in &c.sources {
            match self.temp(s, src) {
                Temp::Value(v) => {
                    critical |= v >= if src == "gpu" { CRITICAL_GPU } else { CRITICAL_CPU };
                    temps.push(v);
                }
                Temp::Asleep => {}
                Temp::Missing => missing = true,
            }
        }
        let f = self.followers.entry(c.id).or_default();
        if missing {
            let since = *self.missing.entry(c.id).or_insert_with(Instant::now);
            if since.elapsed() < MISSING && f.out.is_some() {
                return CurveLive { held: f.held, percent: f.out, ..Default::default() };
            }
            *f = Follower::default();
            let note = Some("Sem leitura de temperatura: as ventoinhas ficaram no automático.".into());
            return CurveLive { note, ..Default::default() };
        }
        self.missing.remove(&c.id);
        // Só GPU em repouso: fica no ponto mais frio da curva.
        let t = c.mixed(&temps).unwrap_or(c.points[0].0);
        let percent = f.step(c, t, critical, seconds);
        CurveLive {
            temp: (!temps.is_empty()).then_some(t),
            held: f.held,
            percent: Some(percent),
            critical,
            note: temps.is_empty().then(|| "A placa de vídeo está em repouso.".into()),
        }
    }

    fn tick(&mut self, cfg: &Config) {
        if self.seen != *cfg {
            self.refused.clear();
            self.seen = cfg.clone();
        }
        let seconds = self.last.elapsed().as_secs_f64().clamp(0.5, 5.0);
        self.last = Instant::now();
        let (game, probe) = with(|r| (r.game, r.probe.clone().filter(|p| p.1 > Instant::now()).map(|p| p.0)));
        let snap = self.ctx.hub.latest();

        // Ventoinha → curva. O perfil do jogo troca a curva de todas.
        let mut plan: HashMap<String, u32> =
            if cfg.on || game.is_some() { cfg.assign.clone().into_iter().collect() } else { HashMap::new() };
        if let Some(g) = game {
            if plan.is_empty() {
                plan = super::fan_ids(&self.ctx).into_iter().map(|f| (f, g)).collect();
            }
            plan.values_mut().for_each(|c| *c = g);
        }
        let mut curves = HashMap::new();
        for c in cfg.curves.iter().filter(|c| plan.values().any(|v| *v == c.id)) {
            curves.insert(c.id, self.follow(c, &snap, seconds));
        }
        self.followers.retain(|id, _| curves.contains_key(id));

        let mut goal: HashMap<String, f64> =
            plan.iter().filter_map(|(fan, c)| Some((fan.clone(), curves.get(c)?.percent?))).collect();
        if let Some(p) = probe {
            goal.insert(p, 100.0);
        }
        let mut live: HashMap<String, FanLive> = HashMap::new();
        for (fan, pct) in &goal {
            let mut l = FanLive { target: Some(*pct), error: self.refused.get(fan).cloned() };
            if l.error.is_none() {
                l.error = self.drive(fan, *pct).err().map(|e| e.message);
            }
            live.insert(fan.clone(), l);
        }
        let idle: Vec<String> = self.held.keys().filter(|f| !goal.contains_key(*f)).cloned().collect();
        for f in idle {
            self.release(&f);
        }
        if self.held.is_empty() {
            self.dismiss_guard();
        }
        with(|r| {
            r.fans = live;
            r.curves = curves;
        });
    }

    fn drive(&mut self, fan: &str, percent: f64) -> Res<()> {
        let percent = percent.round();
        if let Some(t) = self.held.get(fan) {
            if t.fails == 0 && (t.last - percent).abs() < 1.0 && t.at.elapsed() < RENEW {
                return Ok(());
            }
        } else {
            self.take(fan)?;
        }
        let r = write(&self.ctx, fan, percent);
        let t = self.held.entry(fan.into()).or_insert(Take { last: percent, at: Instant::now(), fails: 0 });
        (t.last, t.at) = (percent, Instant::now());
        t.fails = if r.is_ok() { 0 } else { t.fails + 1 };
        if let (Err(e), true) = (&r, t.fails >= MAX_FAILS) {
            self.refused.insert(fan.into(), e.message.clone());
            self.release(fan);
        }
        r
    }

    /// Antes da primeira escrita, deixa gravado o que precisa ser devolvido.
    fn take(&mut self, fan: &str) -> Res<()> {
        if fan.starts_with("lhm:") {
            return Ok(());
        }
        let original = match gpu_fan(fan) {
            Some((k, _)) => gpuctl::take_fan(k)?,
            None => None,
        };
        let mut l = pending(&self.ctx.paths);
        l.retain(|p| p.id != fan);
        l.push(Pending { id: fan.into(), original });
        write_json(&self.ctx.paths.file(HELD), &l)?;
        if self.guard.is_none() {
            self.guard = Guard::start(&self.ctx.paths);
        }
        Ok(())
    }

    fn release(&mut self, fan: &str) {
        self.held.remove(fan);
        if let Some(id) = fan.strip_prefix("lhm:") {
            let _ = self.ctx.hub.sidecar.lock().reset_fan(id);
            return;
        }
        let mut l = pending(&self.ctx.paths);
        let r = match gpu_fan(fan) {
            Some((k, i)) => {
                let original = l.iter().find(|p| p.id == fan).and_then(|p| p.original.clone());
                gpuctl::release_fan(k, i, original.as_ref())
            }
            None => self.ctx.hub.vendor.lock().set_boost(fan, 0.0),
        };
        match r {
            Ok(()) => {
                l.retain(|p| p.id != fan);
                save_pending(&self.ctx.paths, &l);
            }
            // Fica no arquivo de pendências, tratado na próxima abertura.
            Err(e) => eprintln!("alkaline: {fan} não voltou ao automático: {e}"),
        }
    }

    fn release_all(&mut self) {
        let fans: Vec<String> = self.held.keys().cloned().collect();
        for f in fans {
            self.release(&f);
        }
        self.followers.clear();
        self.dismiss_guard();
    }

    fn dismiss_guard(&mut self) {
        // Com pendências, o guardião tenta de novo depois que o app sair.
        if pending(&self.ctx.paths).is_empty() {
            if let Some(g) = self.guard.take() {
                g.dismiss();
            }
        }
    }
}

/// Vale também para uma falha interna: nenhuma ventoinha fica presa no último valor sem ninguém olhando a temperatura.
impl Drop for Engine {
    fn drop(&mut self) {
        self.release_all();
    }
}

/// "gpu:10de:2504@1#0" → (placa, ventoinha)
fn gpu_fan(id: &str) -> Option<(&str, u32)> {
    let (k, i) = id.strip_prefix("gpu:")?.rsplit_once('#')?;
    Some((k, i.parse().ok()?))
}

fn write(ctx: &Ctx, fan: &str, percent: f64) -> Res<()> {
    if let Some(id) = fan.strip_prefix("lhm:") {
        let mut s = ctx.hub.sidecar.lock();
        if !s.controls().iter().any(|c| c.id == id) {
            return Err(ApiError::unsupported("Esta ventoinha não respondeu."));
        }
        s.set_fan(id, percent)
    } else if let Some((k, i)) = gpu_fan(fan) {
        gpuctl::set_fan(k, i, percent)
    } else {
        ctx.hub.vendor.lock().set_boost(fan, percent)
    }
}

/// Ventoinha fora do automático, com o estado original quando o driver não sabe voltar sozinho.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Pending {
    id: String,
    original: Option<FanState>,
}

fn pending(p: &Paths) -> Vec<Pending> {
    read_json(&p.file(HELD)).unwrap_or_default()
}

fn save_pending(p: &Paths, l: &[Pending]) {
    if l.is_empty() {
        let _ = std::fs::remove_file(p.file(HELD));
    } else {
        let _ = write_json(&p.file(HELD), &l);
    }
}

/// Devolve o que uma execução anterior deixou fora do automático.
pub fn recover(paths: &Paths, wmi: &Wmi) {
    let mut l = pending(paths);
    if l.is_empty() {
        return;
    }
    let boost_ok = l.iter().any(|p| gpu_fan(&p.id).is_none()) && vendor::release_boost(wmi).is_ok();
    l.retain(|p| match gpu_fan(&p.id) {
        Some((k, i)) => gpuctl::release_fan(k, i, p.original.as_ref()).is_err(),
        None => !boost_ok,
    });
    save_pending(paths, &l);
}

/// Processo auxiliar que só age se o app cair com ventoinhas em controle manual.
struct Guard(Child);

impl Guard {
    fn start(paths: &Paths) -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        Command::new(exe)
            .arg("--fan-guard")
            .arg(&paths.root)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .ok()
            .map(Self)
    }

    fn dismiss(mut self) {
        if let Some(mut s) = self.0.stdin.take() {
            let _ = s.write_all(b"ok\n");
        }
        for _ in 0..40 {
            if matches!(self.0.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.0.kill();
    }
}

/// Entrada de `alkaline.exe --fan-guard <pasta>`: espera o app terminar e confere se tudo foi devolvido.
pub fn guard_main(dir: &str) {
    if watch(std::io::stdin().lock()) {
        return;
    }
    let paths = Paths::at(dir.into());
    // O driver pode estar se recuperando do mesmo problema que derrubou o app.
    for wait in [0, 2, 5] {
        std::thread::sleep(Duration::from_secs(wait));
        recover(&paths, &Wmi::default());
        if pending(&paths).is_empty() {
            return;
        }
    }
}

/// `true` quando o app avisou que devolveu tudo; `false` quando ele sumiu.
fn watch(mut from: impl BufRead) -> bool {
    let mut line = String::new();
    let _ = from.read_line(&mut line);
    line.trim() == "ok"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;
    use crate::core::providers::gpu::GpuLive;
    use crate::core::value::SensorValue;

    fn engine(tag: &str) -> Engine {
        Engine::new(Ctx::new(Paths::at(temp_dir(tag))))
    }

    fn snap(cpu: Option<f64>, gpu: Option<f64>, asleep: bool) -> Snapshot {
        let v = |x: Option<f64>| SensorValue::from_opt(x, SensorValue::Unsupported);
        let mut s = Snapshot { ts: now_ms(), ..Default::default() };
        s.cpu.temp = v(cpu);
        s.gpus = vec![GpuLive { temp: v(gpu), asleep, ..GpuLive::for_test() }];
        s
    }

    fn curve() -> Curve {
        super::super::curve::defaults(false).remove(1)
    }

    #[test]
    fn usa_a_maior_temperatura_e_ignora_gpu_em_repouso() {
        let mut e = engine("fan1");
        let c = curve();
        let l = e.follow(&c, &snap(Some(50.0), Some(65.0), false), 1.0);
        assert_eq!((l.temp, l.percent), (Some(65.0), Some(55.0)));
        let l = e.follow(&Curve { id: 9, ..c.clone() }, &snap(Some(50.0), None, true), 1.0);
        assert_eq!((l.temp, l.percent), (Some(50.0), Some(35.0)));
        // Só a GPU, e ela está em repouso.
        let l = e.follow(&Curve { id: 8, sources: vec!["gpu".into()], ..c }, &snap(None, None, true), 1.0);
        assert_eq!((l.temp, l.percent), (None, Some(25.0)));
    }

    #[test]
    fn sem_leitura_devolve_ao_automatico() {
        let mut e = engine("fan2");
        let c = curve();
        // Nunca houve leitura: não assume o controle.
        assert_eq!(e.follow(&c, &snap(None, Some(50.0), false), 1.0).percent, None);
        // Falha curta mantém o último valor; falha longa devolve.
        e.follow(&c, &snap(Some(50.0), Some(50.0), false), 1.0);
        assert_eq!(e.follow(&c, &snap(None, Some(50.0), false), 1.0).percent, Some(35.0));
        e.missing.insert(c.id, Instant::now() - MISSING);
        let l = e.follow(&c, &snap(None, Some(50.0), false), 1.0);
        assert!(l.percent.is_none() && l.note.is_some());
        // Telemetria parada também conta como falta de leitura.
        let old = Snapshot { ts: now_ms() - 60_000, ..snap(Some(50.0), Some(50.0), false) };
        assert!(e.follow(&Curve { id: 5, ..c }, &old, 1.0).percent.is_none());
    }

    #[test]
    fn temperatura_critica_vai_a_100() {
        let mut e = engine("fan3");
        let mut c = curve();
        c.points = vec![(40.0, 10.0), (99.0, 20.0)];
        let l = e.follow(&c, &snap(Some(60.0), Some(91.0), false), 1.0);
        assert!(l.critical);
        assert_eq!(l.percent, Some(100.0));
    }

    #[test]
    fn ventoinha_que_nao_responde_e_abandonada() {
        let mut e = engine("fan4");
        for _ in 0..MAX_FAILS {
            assert!(e.drive("lhm:/nao/existe", 50.0).is_err());
        }
        assert!(e.refused.contains_key("lhm:/nao/existe") && e.held.is_empty());
    }

    #[test]
    fn pendencias_e_guardiao() {
        let p = Paths::at(temp_dir("fan5"));
        let l = vec![Pending { id: "gpu:10de:2504@1#0".into(), original: None }];
        save_pending(&p, &l);
        assert_eq!(pending(&p).len(), 1);
        assert_eq!(gpu_fan(&l[0].id), Some(("10de:2504@1", 0)));
        assert_eq!(gpu_fan("awcc/32"), None);
        // A placa não existe aqui: a pendência continua anotada.
        recover(&p, &Wmi::default());
        assert_eq!(pending(&p).len(), 1);
        save_pending(&p, &[]);
        assert!(!p.file(HELD).exists());

        assert!(watch(&b"ok\n"[..]));
        assert!(!watch(&b""[..]));
    }
}
