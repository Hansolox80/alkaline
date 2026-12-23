//! Snapshots com nome: hardware, versões, ajustes, temperaturas e notas em um momento, para comparar depois de uma mudança.
//!
//! As medições usam o stress test e os benchmarks já existentes, um de cada vez.

mod facts;

use crate::core::heavy::Heavy;
use crate::core::load::Kind;
use crate::core::outcome::{span, Outcome};
use crate::core::paths::{read_json, write_json};
use crate::core::win::now_ms;
use crate::core::worker::{Status, Worker};
use crate::core::{ApiError, Ctx, Res};
use crate::modules::{bench, stress};
use facts::{Fact, Idle};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

const DIR: &str = "snapshots";
const POLL: Duration = Duration::from_millis(250);
/// Acima disso a medição em repouso perde o sentido.
const BUSY_CPU: f64 = 12.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Snap {
    pub id: String,
    pub ts: u64,
    pub name: String,
    #[serde(default)]
    pub note: String,
    pub facts: Vec<Fact>,
    /// Ressalvas das medições: PC ocupado, resultado antigo, teste que falhou.
    #[serde(default)]
    pub remarks: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct LoadArgs {
    cpu: bool,
    gpu: bool,
    seconds: u32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "use", rename_all = "camelCase")]
pub enum BenchArg {
    /// Resultado que já está no histórico.
    Last {
        ts: u64,
    },
    Now {
        job: bench::Job,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartArgs {
    name: String,
    #[serde(default)]
    note: String,
    /// `0` = não medir em repouso.
    #[serde(default)]
    idle_seconds: u32,
    #[serde(default)]
    load: Option<LoadArgs>,
    cpu_limit: f64,
    gpu_limit: f64,
    #[serde(default)]
    allow_blind: bool,
    #[serde(default)]
    bench: Vec<BenchArg>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum StepState {
    #[default]
    Waiting,
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Step {
    title: String,
    state: StepState,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    steps: Vec<Step>,
    /// Andamento da etapa atual, de 0 a 1.
    progress: f64,
    detail: String,
    /// Identificador do snapshot salvo.
    saved: Option<String>,
    stopped: bool,
    error: Option<String>,
}

static W: LazyLock<Worker<State>> = LazyLock::new(Default::default);

pub fn start(ctx: &Arc<Ctx>, a: StartArgs) -> Res<()> {
    let name = clean(&a.name)?;
    if let Some(what) = Heavy::current() {
        return Err(ApiError::new(format!("Encerre antes o teste em andamento: {what}.")));
    }
    if let Some(l) = a.load.filter(|l| l.cpu || l.gpu) {
        // A falta de sensor precisa ser aceita antes de começar, não no meio do caminho.
        stress::check_sensors(ctx, l.cpu, l.gpu, a.allow_blind)?;
    }
    let c = ctx.clone();
    let first = State { steps: steps(&a), ..Default::default() };
    W.start("snapshot", first, move |w| {
        let r = run(w, &c, &a, name);
        w.update(|s| match r {
            Ok(Some(id)) => (s.saved, s.progress) = (Some(id), 1.0),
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
    W.stop_and_wait(Duration::from_secs(6));
}

/// Do mais antigo para o mais novo.
pub fn list(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Snap>> {
    let mut v: Vec<Snap> = std::fs::read_dir(ctx.paths.dir(DIR))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| read_json(&p))
        .collect();
    v.sort_by_key(|s| s.ts);
    Ok(v)
}

#[derive(Deserialize)]
pub struct RenameArgs {
    id: String,
    name: String,
    #[serde(default)]
    note: String,
}

pub fn rename(ctx: &Arc<Ctx>, a: RenameArgs) -> Res<()> {
    let p = path(ctx, &a.id)?;
    let mut s: Snap = read_json(&p).ok_or_else(|| ApiError::new("Este snapshot não existe mais."))?;
    s.name = clean(&a.name)?;
    s.note = a.note.trim().chars().take(400).collect();
    Ok(write_json(&p, &s)?)
}

#[derive(Deserialize)]
pub struct IdArgs {
    id: String,
}

pub fn delete(ctx: &Arc<Ctx>, a: IdArgs) -> Res<()> {
    match std::fs::remove_file(path(ctx, &a.id)?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

fn clean(name: &str) -> Res<String> {
    let n: String = name.trim().chars().filter(|c| !c.is_control()).take(80).collect();
    if n.is_empty() {
        return Err(ApiError::invalid("Dê um nome ao snapshot."));
    }
    Ok(n)
}

/// O identificador vem da interface: só dígitos, para nunca apontar para fora da pasta.
fn path(ctx: &Ctx, id: &str) -> Res<PathBuf> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ApiError::invalid("Snapshot inválido"));
    }
    Ok(ctx.paths.dir(DIR).join(format!("{id}.json")))
}

fn steps(a: &StartArgs) -> Vec<Step> {
    let mut v = vec!["Hardware, versões e ajustes".to_string()];
    if a.idle_seconds > 0 {
        v.push(format!("PC em repouso por {}", span(a.idle_seconds as f64)));
    }
    v.extend(a.bench.iter().filter_map(|b| match b {
        BenchArg::Now { job } => Some(job.bench().title().to_string()),
        BenchArg::Last { .. } => None,
    }));
    if let Some(l) = a.load.filter(|l| l.cpu || l.gpu) {
        v.push(format!("{} em carga por {}", target(&l), span(l.seconds as f64)));
    }
    v.into_iter().map(|title| Step { title, ..Default::default() }).collect()
}

fn target(l: &LoadArgs) -> &'static str {
    match (l.cpu, l.gpu) {
        (true, true) => "CPU e GPU",
        (true, false) => "CPU",
        _ => "GPU",
    }
}

type W = Worker<State>;

/// Passa para a próxima etapa.
fn enter(w: &W, n: &mut usize) {
    w.update(|s| {
        if let Some(prev) = n.checked_sub(1).and_then(|i| s.steps.get_mut(i)).filter(|p| p.state == StepState::Running)
        {
            prev.state = StepState::Done;
        }
        if let Some(x) = s.steps.get_mut(*n) {
            x.state = StepState::Running;
        }
        (s.progress, s.detail) = (0.0, String::new());
    });
    *n += 1;
}

fn failed(w: &W) {
    w.update(|s| {
        if let Some(x) = s.steps.iter_mut().find(|x| x.state == StepState::Running) {
            x.state = StepState::Failed;
        }
    });
}

/// `None` = cancelado: nada é salvo.
fn run(w: &'static W, ctx: &Arc<Ctx>, a: &StartArgs, name: String) -> Res<Option<String>> {
    let ts = now_ms();
    let mut n = 0;
    let mut remarks = vec![];
    enter(w, &mut n);
    let mut list = facts::hardware(ctx);
    if a.idle_seconds > 0 {
        enter(w, &mut n);
        let Some(i) = idle(w, ctx, a.idle_seconds.clamp(5, 600))? else { return Ok(None) };
        if let Some(v) = i.mean(4).filter(|v| *v > BUSY_CPU) {
            remarks.push(format!("A CPU ficou com {v:.0}% de uso durante a medição em repouso. Feche programas para comparar temperaturas."));
        }
        list.extend(i.facts());
    }
    for b in &a.bench {
        match b {
            BenchArg::Last { ts } => {
                if let Some(e) = bench::results(ctx, ())?.iter().find(|e| e.ts == *ts) {
                    list.extend(facts::score(e));
                }
            }
            BenchArg::Now { job } => {
                enter(w, &mut n);
                match benchmark(w, ctx, job.clone()) {
                    Ok(Some(e)) => list.extend(facts::score(&e)),
                    Ok(None) if w.cancelled() => return Ok(None),
                    Ok(None) => {
                        failed(w);
                        remarks.push(format!("{}: interrompido antes do fim.", job.bench().title()));
                    }
                    Err(e) => {
                        failed(w);
                        remarks.push(format!("{}: {}", job.bench().title(), e.message));
                    }
                }
            }
        }
    }
    if let Some(l) = a.load.filter(|l| l.cpu || l.gpu) {
        enter(w, &mut n);
        match load(w, ctx, a, l) {
            _ if w.cancelled() => return Ok(None),
            Ok(s) => {
                if let Some(e) = s.end.as_ref().filter(|e| e.outcome != Outcome::Passed) {
                    failed(w);
                    remarks.push(format!("Carga: {}. {}", e.title, e.text));
                }
                list.extend(facts::load(&s, (l.cpu, l.gpu), l.seconds));
            }
            Err(e) => {
                failed(w);
                remarks.push(format!("Carga: {}", e.message));
            }
        }
    }
    if w.cancelled() {
        return Ok(None);
    }
    enter(w, &mut n);
    let s =
        Snap { id: ts.to_string(), ts, name, note: a.note.trim().chars().take(400).collect(), facts: list, remarks };
    write_json(&path(ctx, &s.id)?, &s)?;
    Ok(Some(s.id))
}

/// Tempo máximo de espera para o PC esfriar depois de uma carga.
const COOL_MAX: f64 = 120.0;
/// A temperatura está estável quando cai menos de 1 °C neste intervalo.
const COOL_SPAN: f64 = 12.0;

/// Espera as temperaturas pararem de cair. Sem isso, o "repouso" mediria o calor do teste anterior.
fn cool_down(w: &'static W, ctx: &Arc<Ctx>) -> bool {
    let start = Instant::now();
    let mut seen: Vec<(f64, [Option<f64>; 2])> = vec![];
    loop {
        if !w.sleep(POLL) {
            return false;
        }
        let t = start.elapsed().as_secs_f64();
        let s = ctx.hub.latest();
        let now = [s.cpu.temp.get(), s.gpu().and_then(|g| g.temp.get())];
        seen.push((t, now));
        if now == [None, None] || t > COOL_MAX || is_cool(&seen) {
            return true;
        }
        w.update(|x| {
            let hot = now.iter().flatten().fold(0.0f64, |a, b| a.max(*b));
            x.detail = format!("Esperando a temperatura parar de cair: {hot:.0} °C agora.");
        });
    }
}

fn is_cool(seen: &[(f64, [Option<f64>; 2])]) -> bool {
    let Some((t, now)) = seen.last() else { return false };
    let Some((_, before)) = seen.iter().rev().find(|(x, _)| t - x >= COOL_SPAN) else { return false };
    before.iter().zip(now).all(|(a, b)| a.zip(*b).is_none_or(|(a, b)| a - b < 1.0))
}

fn idle(w: &'static W, ctx: &Arc<Ctx>, seconds: u32) -> Res<Option<Idle>> {
    let _heavy = Heavy::begin("snapshot")?;
    let _fast = ctx.hub.fast();
    if !cool_down(w, ctx) {
        return Ok(None);
    }
    let mut out = Idle::new(seconds);
    let (start, total) = (Instant::now(), seconds as f64);
    let mut last = 0;
    loop {
        if !w.sleep(POLL) {
            return Ok(None);
        }
        let t = start.elapsed().as_secs_f64();
        let s = ctx.hub.latest();
        // Os primeiros segundos ainda refletem o clique no botão.
        if s.ts != last && t > (total * 0.2).min(5.0) {
            out.push(&s);
        }
        last = s.ts;
        w.update(|x| {
            x.progress = (t / total).min(1.0);
            x.detail = format!("Não use o PC por {}.", span((total - t).max(1.0).ceil()));
        });
        if t >= total {
            return Ok(Some(out));
        }
    }
}

fn benchmark(w: &'static W, ctx: &Arc<Ctx>, job: bench::Job) -> Res<Option<bench::Entry>> {
    bench::start(ctx, job)?;
    loop {
        let s = bench::status(ctx, ())?;
        w.update(|x| {
            x.progress = s.data.progress;
            x.detail.clone_from(&s.data.phase);
        });
        if !s.running {
            return match s.data.error {
                Some(e) => Err(ApiError::new(e)),
                None => Ok(s.data.result),
            };
        }
        if w.cancelled() {
            bench::stop(ctx, ())?;
        }
        std::thread::sleep(POLL);
    }
}

fn load(w: &'static W, ctx: &Arc<Ctx>, a: &StartArgs, l: LoadArgs) -> Res<stress::State> {
    let args = stress::StartArgs {
        cpu: l.cpu,
        gpu: l.gpu,
        kind: Kind::default(),
        threads: 0,
        seconds: l.seconds.clamp(10, 1800),
        cpu_limit: a.cpu_limit,
        gpu_limit: a.gpu_limit,
        allow_blind: a.allow_blind,
    };
    stress::start(ctx, args)?;
    loop {
        let s = stress::status(ctx, ())?;
        w.update(|x| {
            x.progress = (s.data.elapsed / s.data.seconds.max(1) as f64).min(1.0);
            x.detail = if s.data.starting { "Abrindo a cena 3D".into() } else { String::new() };
        });
        if !s.running {
            return Ok(s.data);
        }
        if w.cancelled() {
            stress::stop(ctx, ())?;
        }
        std::thread::sleep(POLL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};

    #[test]
    fn so_mede_depois_de_esfriar() {
        let at = |t: usize, gpu: f64| (t as f64, [None, Some(gpu)]);
        // Caindo 1 °C a cada 4 s: ainda não.
        let falling: Vec<_> = (0..40).map(|t| at(t, 80.0 - t as f64 / 4.0)).collect();
        assert!(!is_cool(&falling));
        let mut stable = falling;
        stable.extend((40..53).map(|t| at(t, 70.2)));
        assert!(is_cool(&stable));
        // Poucos segundos de leitura não bastam.
        assert!(!is_cool(&stable[45..]));
    }

    #[test]
    fn identificador_nao_sai_da_pasta() {
        let ctx = Ctx::new(Paths::at(temp_dir("snap-id")));
        for id in ["", "..", r"..\config", "1/2", "1a"] {
            assert!(path(&ctx, id).is_err(), "{id}");
        }
        assert!(path(&ctx, "1798017350539").is_ok());
    }

    #[test]
    fn mede_salva_renomeia_e_apaga() {
        let _g = crate::core::heavy::TEST.lock();
        let ctx = Ctx::new(Paths::at(temp_dir("snap")));
        let args = |name: &str| StartArgs {
            name: name.into(),
            note: " pasta nova ".into(),
            idle_seconds: 0,
            load: Some(LoadArgs { cpu: true, gpu: false, seconds: 10 }),
            cpu_limit: 95.0,
            gpu_limit: 88.0,
            allow_blind: true,
            bench: vec![],
        };
        assert_eq!(start(&ctx, args("  ")).unwrap_err().code, "invalid");
        start(&ctx, args(" Antes ")).unwrap();
        assert_eq!(W.get().steps.len(), 2);
        let t = Instant::now();
        while W.is_running() && t.elapsed() < Duration::from_secs(25) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let s = W.get();
        assert!(s.error.is_none() && !s.stopped, "{s:?}");
        assert!(s.steps.iter().all(|s| s.state == StepState::Done), "{:?}", s.steps);
        let v = list(&ctx, ()).unwrap();
        assert_eq!((v.len(), v[0].name.as_str(), v[0].note.as_str()), (1, "Antes", "pasta nova"));
        assert_eq!(Some(&v[0].id), s.saved.as_ref());
        let end = v[0].facts.iter().find(|f| f.id == "load.cpu.10.end").unwrap();
        assert_eq!(end.text.as_deref(), Some("Aprovado"));
        let mut ids: Vec<_> = v[0].facts.iter().map(|f| &f.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), v[0].facts.len(), "identificadores repetidos");

        rename(&ctx, RenameArgs { id: v[0].id.clone(), name: "Depois".into(), note: String::new() }).unwrap();
        assert_eq!(list(&ctx, ()).unwrap()[0].name, "Depois");
        delete(&ctx, IdArgs { id: v[0].id.clone() }).unwrap();
        assert!(list(&ctx, ()).unwrap().is_empty());
    }

    #[test]
    fn cancelar_nao_salva() {
        let _g = crate::core::heavy::TEST.lock();
        let ctx = Ctx::new(Paths::at(temp_dir("snap-stop")));
        let a = StartArgs {
            name: "x".into(),
            note: String::new(),
            idle_seconds: 60,
            load: None,
            cpu_limit: 95.0,
            gpu_limit: 88.0,
            allow_blind: true,
            bench: vec![],
        };
        start(&ctx, a).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        stop(&ctx, ()).unwrap();
        assert!(W.stop_and_wait(Duration::from_secs(20)));
        assert!(W.get().stopped);
        assert!(list(&ctx, ()).unwrap().is_empty());
    }
}
