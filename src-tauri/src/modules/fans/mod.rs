//! Curvas de ventoinha: temperatura → rotação, com histerese e curva mista.
//!
//! Controla o que o PC permitir: conectores da placa-mãe (sidecar com PawnIO), ventoinhas da placa de vídeo
//! (NVML/ADLX) e o reforço do firmware Alienware.

mod curve;
mod engine;

pub use curve::{Curve, Mix};
pub use engine::guard_main;

use crate::core::gpuctl::{self, GpuFan};
use crate::core::paths::{read_json, write_json};
use crate::core::providers::{sidecar, Kind};
use crate::core::value::SensorValue;
use crate::core::{ApiError, Ctx, Res};
use engine::CurveLive;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

const FILE: &str = "fans.json";
const PROBE: Duration = Duration::from_secs(6);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub on: bool,
    pub curves: Vec<Curve>,
    /// Ventoinha → curva. As que não aparecem ficam no automático.
    pub assign: BTreeMap<String, u32>,
}

static CONFIG: Mutex<Option<Config>> = Mutex::new(None);
/// As ventoinhas da placa de vídeo não mudam com o app aberto, e perguntar acorda a GPU de notebooks.
static GPU_FANS: Mutex<Option<Vec<GpuFan>>> = Mutex::new(None);

pub fn config(ctx: &Ctx) -> Config {
    CONFIG
        .lock()
        .get_or_insert_with(|| {
            read_json(&ctx.paths.file(FILE)).unwrap_or_else(|| Config {
                curves: curve::defaults(!ctx.hub.vendor.lock().controls().is_empty()),
                ..Default::default()
            })
        })
        .clone()
}

fn store(ctx: &Ctx, c: Config) -> Res<()> {
    write_json(&ctx.paths.file(FILE), &c).map_err(|e| ApiError::from(e).context("As curvas não foram salvas"))?;
    *CONFIG.lock() = Some(c);
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Control {
    /// Rotação absoluta.
    Duty,
    /// Somado ao que o firmware já faz: 0% é o automático.
    Boost,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fan {
    id: String,
    name: String,
    hw: String,
    control: Control,
    min: f64,
    rpm: Option<f64>,
    percent: Option<f64>,
    curve: Option<u32>,
    /// Rotação que o alkaline está pedindo agora.
    target: Option<f64>,
    error: Option<String>,
}

fn gpu_fans() -> Vec<GpuFan> {
    GPU_FANS.lock().get_or_insert_with(|| gpuctl::fans().unwrap_or_default()).clone()
}

/// Ventoinhas que aceitam controle neste PC.
fn fans(ctx: &Ctx) -> Vec<Fan> {
    let blank = |id: String, name: String, hw: &str, control, min| Fan {
        id,
        name,
        hw: hw.into(),
        control,
        min,
        rpm: None,
        percent: None,
        curve: None,
        target: None,
        error: None,
    };
    let mut out = vec![];
    let controls = ctx.hub.sidecar.lock().controls();
    // As da placa de vídeo entram pela API do próprio fabricante.
    for c in controls.into_iter().filter(|c| !c.id.contains("gpu")) {
        let rpm = ctx.hub.table.lock().value(&format!("lhm{}", c.id.replace("/control/", "/fan/")));
        out.push(Fan { rpm, percent: c.value, ..blank(format!("lhm:{}", c.id), c.name, &c.hw, Control::Duty, c.min) });
    }
    let boost = ctx.hub.vendor.lock().controls();
    for (id, name) in boost {
        let hex = id.trim_start_matches("awcc/").to_string();
        let t = ctx.hub.table.lock();
        out.push(Fan {
            rpm: t.value(&format!("awcc/fan/{hex}")),
            percent: t.value(&format!("awcc/fanpct/{hex}")),
            ..blank(id, name, "Alienware", Control::Boost, 0.0)
        });
    }
    let snap = ctx.hub.latest();
    for f in gpu_fans() {
        let live = snap.gpus.iter().find(|g| f.name.starts_with(&g.name));
        out.push(Fan {
            rpm: live.and_then(|g| g.fan_rpm.get()),
            percent: live.and_then(|g| g.fan_pct.get()).or(f.percent),
            ..blank(format!("gpu:{}#{}", f.gpu, f.index), f.name, "Placa de vídeo", Control::Duty, f.min)
        });
    }
    out
}

fn fan_ids(ctx: &Ctx) -> Vec<String> {
    fans(ctx).into_iter().map(|f| f.id).collect()
}

#[derive(Serialize)]
pub struct Source {
    id: String,
    name: String,
    hw: String,
    temp: SensorValue,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    on: bool,
    /// O motor está controlando ventoinhas agora.
    running: bool,
    curves: Vec<Curve>,
    fans: Vec<Fan>,
    sources: Vec<Source>,
    live: HashMap<u32, CurveLive>,
    /// Curva pedida pelo perfil do jogo aberto.
    game: Option<u32>,
    /// Por que nenhuma ventoinha apareceu.
    reason: Option<&'static str>,
    critical: Critical,
}

#[derive(Serialize)]
struct Critical {
    cpu: f64,
    gpu: f64,
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let cfg = config(ctx);
    let mut fans = fans(ctx);
    let (live, game) = engine::with(|r| {
        for f in &mut fans {
            if let Some(l) = r.fans.get(&f.id) {
                (f.target, f.error) = (l.target, l.error.clone());
            }
        }
        (r.curves.clone(), r.game)
    });
    for f in &mut fans {
        f.curve = cfg.assign.get(&f.id).copied();
    }
    let snap = ctx.hub.latest();
    let mut sources =
        vec![Source { id: "cpu".into(), name: "CPU".into(), hw: snap.cpu.name.clone(), temp: snap.cpu.temp.clone() }];
    // As duas primeiras já são estes sensores.
    let mut listed = vec!["cpu/temp".to_string()];
    if let Some(g) = snap.gpu() {
        sources.push(Source { id: "gpu".into(), name: "GPU".into(), hw: g.name.clone(), temp: g.temp.clone() });
        listed.push(format!("gpu/{}/temp", g.id));
    }
    let extra = ctx.hub.table.lock().of_kind(Kind::Temperature);
    let extra = extra.into_iter().filter(|r| !listed.contains(&r.id));
    sources.extend(extra.map(|r| Source { id: r.id, name: r.name, hw: r.hw, temp: r.value }));
    let reason = fans.is_empty().then(|| {
        if !ctx.elevated {
            "O controle de ventoinhas exige o modo completo."
        } else if sidecar::executable().is_none() {
            "Esta versão foi gerada sem o componente de sensores profundos."
        } else if sidecar::pawnio_version().is_none() {
            "Falta o driver PawnIO, que dá acesso às ventoinhas da placa-mãe."
        } else {
            "A placa-mãe deste PC não permite que programas controlem as ventoinhas."
        }
    });
    Ok(Status {
        on: cfg.on,
        running: engine::is_running(),
        curves: cfg.curves,
        fans,
        sources,
        live,
        game,
        reason,
        critical: Critical { cpu: curve::CRITICAL_CPU, gpu: curve::CRITICAL_GPU },
    })
}

#[derive(Deserialize)]
pub struct SaveArgs {
    curves: Vec<Curve>,
    assign: BTreeMap<String, u32>,
}

/// Grava as curvas. O motor pega a mudança no segundo seguinte.
pub fn save(ctx: &Arc<Ctx>, a: SaveArgs) -> Res<Status> {
    let mut curves = a.curves;
    for c in &mut curves {
        c.name = c.name.trim().chars().take(40).collect();
        c.check().map_err(ApiError::invalid)?;
    }
    let free = curves.iter().map(|c| c.id).max().unwrap_or(0) + 1;
    for (id, c) in (free..).zip(curves.iter_mut().filter(|c| c.id == 0)) {
        c.id = id;
    }
    let mut ids: Vec<u32> = curves.iter().map(|c| c.id).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.len() != curves.len() {
        return Err(ApiError::invalid("Há duas curvas com o mesmo código."));
    }
    let assign = a.assign.into_iter().filter(|(_, c)| ids.contains(c)).collect();
    store(ctx, Config { on: config(ctx).on, curves, assign })?;
    status(ctx, ())
}

#[derive(Deserialize)]
pub struct PowerArgs {
    on: bool,
}

pub fn power(ctx: &Arc<Ctx>, a: PowerArgs) -> Res<Status> {
    if a.on {
        ctx.require_admin("Controlar as ventoinhas")?;
        if config(ctx).assign.is_empty() {
            return Err(ApiError::invalid("Escolha uma curva para pelo menos uma ventoinha."));
        }
    }
    store(ctx, Config { on: a.on, ..config(ctx) })?;
    engine::ensure(ctx);
    if !a.on {
        // A resposta só volta com as ventoinhas já devolvidas.
        for _ in 0..40 {
            if !engine::is_running() || engine::with(|r| r.game.is_some()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    status(ctx, ())
}

#[derive(Deserialize)]
pub struct FanArgs {
    id: String,
}

/// Leva uma ventoinha a 100% por alguns segundos, para a pessoa descobrir qual é.
pub fn identify(ctx: &Arc<Ctx>, a: FanArgs) -> Res<()> {
    ctx.require_admin("Controlar as ventoinhas")?;
    if !fan_ids(ctx).contains(&a.id) {
        return Err(ApiError::invalid("Esta ventoinha não está disponível."));
    }
    engine::with(|r| r.probe = Some((a.id, Instant::now() + PROBE)));
    engine::ensure(ctx);
    Ok(())
}

/// Curvas disponíveis, para os perfis de jogos.
pub fn curves(ctx: &Ctx) -> Vec<(u32, String)> {
    config(ctx).curves.into_iter().map(|c| (c.id, c.name)).collect()
}

/// Troca a curva de todas as ventoinhas enquanto um jogo está aberto. `None` devolve a escolha normal.
pub fn set_game(ctx: &Arc<Ctx>, curve: Option<u32>) -> Res<()> {
    if let Some(id) = curve {
        ctx.require_admin("A curva de ventoinha")?;
        if !config(ctx).curves.iter().any(|c| c.id == id) {
            return Err(ApiError::invalid("a curva escolhida foi apagada"));
        }
        if fan_ids(ctx).is_empty() {
            return Err(ApiError::unsupported("nenhuma ventoinha controlável"));
        }
    }
    engine::with(|r| r.game = curve);
    engine::ensure(ctx);
    Ok(())
}

pub fn start(ctx: &Arc<Ctx>) {
    if !ctx.elevated {
        return;
    }
    let c = ctx.clone();
    // Consultar o firmware leva alguns segundos; o app não espera por isso para abrir.
    let _ = std::thread::Builder::new().name("ventoinhas-inicio".into()).spawn(move || {
        engine::recover(&c.paths, &c.wmi);
        engine::ensure(&c);
    });
}

pub fn stop() {
    engine::stop();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};

    #[test]
    fn salva_curvas_e_descarta_ligacoes_orfas() {
        let ctx = Ctx::new(Paths::at(temp_dir("fans")));
        *CONFIG.lock() = None;
        let c = config(&ctx);
        assert_eq!((c.on, c.curves.len()), (false, 3));
        let mut curves = c.curves.clone();
        curves.push(Curve { id: 0, name: " Nova ".into(), ..curves[0].clone() });
        curves.remove(0);
        let assign = BTreeMap::from([("a".into(), 1), ("b".into(), 2)]);
        let s = save(&ctx, SaveArgs { curves: curves.clone(), assign }).unwrap();
        assert_eq!(s.curves.iter().map(|c| c.id).collect::<Vec<_>>(), [2, 3, 4]);
        assert_eq!(s.curves[2].name, "Nova");
        assert_eq!(config(&ctx).assign.keys().collect::<Vec<_>>(), ["b"]);
        // Sobrevive a reabrir o app.
        *CONFIG.lock() = None;
        assert_eq!(config(&ctx).curves.len(), 3);
        curves[0].points.clear();
        assert!(save(&ctx, SaveArgs { curves, assign: BTreeMap::new() }).is_err());
        *CONFIG.lock() = None;
    }
}
