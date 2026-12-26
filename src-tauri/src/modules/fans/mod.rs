//! Fan curves: temperature → speed, with hysteresis and mixed curves.
//!
//! Controls whatever the PC allows: motherboard headers (sidecar with PawnIO), graphics card fans (NVML/ADLX) and the
//! Alienware firmware boost.

mod curve;
mod engine;

pub use curve::{Curve, Mix};
pub use engine::{guard_main, By};

use crate::core::gpuctl::{self, GpuFan};
use crate::core::paths::{read_json, write_json};
use crate::core::providers::gpu::GpuLive;
use crate::core::providers::{sidecar, Kind};
use crate::core::value::SensorValue;
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Key, Text};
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
    /// Fan → curve. The ones that don't appear stay on automatic.
    pub assign: BTreeMap<String, u32>,
}

static CONFIG: Mutex<Option<Config>> = Mutex::new(None);
/// The graphics card's fans don't change while the app is open, and asking wakes up the GPU of laptops.
static GPU_FANS: Mutex<Option<Vec<GpuFan>>> = Mutex::new(None);

pub fn config(ctx: &Ctx) -> Config {
    CONFIG.lock().get_or_insert_with(|| saved(ctx)).clone()
}

/// The file may be damaged, or edited by hand: a curve that the screen would refuse doesn't control a fan. A fan that loses
/// its curve stays on automatic.
fn saved(ctx: &Ctx) -> Config {
    let mut c: Config = read_json(&ctx.paths.file(FILE)).unwrap_or_default();
    c.curves.iter_mut().for_each(Curve::recognize);
    c.curves.retain(|c| c.check().is_ok());
    c.assign.retain(|_, id| c.curves.iter().any(|c| c.id == *id));
    if c.curves.is_empty() {
        c.curves = curve::defaults(!ctx.hub.vendor.lock().controls().is_empty());
    }
    c
}

fn store(ctx: &Ctx, c: Config) -> Res<()> {
    write_json(&ctx.paths.file(FILE), &c).map_err(|e| ApiError::from(e).context(msg::fans_not_saved()))?;
    *CONFIG.lock() = Some(c);
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Control {
    /// Absolute speed.
    Duty,
    /// Added to what the firmware already does: 0% is automatic.
    Boost,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fan {
    id: String,
    name: Text,
    hw: Text,
    control: Control,
    min: f64,
    rpm: Option<f64>,
    percent: Option<f64>,
    curve: Option<u32>,
    /// Speed that alkaline is asking for now.
    target: Option<f64>,
    error: Option<Text>,
}

fn gpu_fans() -> Vec<GpuFan> {
    GPU_FANS.lock().get_or_insert_with(|| gpuctl::fans().unwrap_or_default()).clone()
}

/// Fans that accept control on this PC.
fn fans(ctx: &Ctx) -> Vec<Fan> {
    let blank = |id: String, name: Text, hw: Text, control, min| Fan {
        id,
        name,
        hw,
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
    // The graphics card's own come in through the maker's API.
    for c in controls.into_iter().filter(|c| !c.id.contains("gpu")) {
        let rpm = ctx.hub.table.lock().value(&format!("lhm{}", c.id.replace("/control/", "/fan/")));
        out.push(Fan {
            rpm,
            percent: c.value,
            ..blank(format!("lhm:{}", c.id), c.name.into(), c.hw.into(), Control::Duty, c.min)
        });
    }
    let boost = ctx.hub.vendor.lock().controls();
    for (id, name) in boost {
        let hex = id.trim_start_matches("awcc/").to_string();
        let t = ctx.hub.table.lock();
        out.push(Fan {
            rpm: t.value(&format!("awcc/fan/{hex}")),
            percent: t.value(&format!("awcc/fanpct/{hex}")),
            ..blank(id, name, Text::plain("Alienware"), Control::Boost, 0.0)
        });
    }
    let snap = ctx.hub.latest();
    for f in gpu_fans() {
        let live = reading(&snap.gpus, &f);
        out.push(Fan {
            rpm: live.and_then(|g| g.fan_rpm.get()),
            percent: live.and_then(|g| g.fan_pct.get()).or(f.percent),
            ..blank(format!("gpu:{}#{}", f.gpu, f.index), f.name, msg::fans_video_card(), Control::Duty, f.min)
        });
    }
    out
}

/// What the fan's own card shows now. A name isn't enough: a PC can have two equal cards.
fn reading<'a>(cards: &'a [GpuLive], f: &GpuFan) -> Option<&'a GpuLive> {
    cards.iter().find(|g| g.key == f.gpu)
}

fn fan_ids(ctx: &Ctx) -> Vec<String> {
    fans(ctx).into_iter().map(|f| f.id).collect()
}

#[derive(Serialize)]
pub struct Source {
    id: String,
    name: Text,
    hw: Text,
    temp: SensorValue,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    on: bool,
    /// The engine is controlling fans now.
    running: bool,
    curves: Vec<Curve>,
    fans: Vec<Fan>,
    sources: Vec<Source>,
    live: HashMap<u32, CurveLive>,
    /// One curve for all the fans, in place of the choices of this screen.
    asked: Option<Asked>,
    /// Why no fan showed up.
    reason: Option<Key>,
    critical: Critical,
}

#[derive(Serialize)]
struct Asked {
    by: By,
    curve: u32,
}

#[derive(Serialize)]
struct Critical {
    cpu: f64,
    gpu: f64,
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let cfg = config(ctx);
    let mut fans = fans(ctx);
    let (live, asked) = engine::with(|r| {
        for f in &mut fans {
            if let Some(l) = r.fans.get(&f.id) {
                (f.target, f.error) = (l.target, l.error.clone());
            }
        }
        (r.curves.clone(), r.asked())
    });
    for f in &mut fans {
        f.curve = cfg.assign.get(&f.id).copied();
    }
    let snap = ctx.hub.latest();
    let mut sources = vec![Source {
        id: "cpu".into(),
        name: Text::plain("CPU"),
        hw: (&snap.cpu.name).into(),
        temp: snap.cpu.temp.clone(),
    }];
    // The first two are already these sensors.
    let mut listed = vec!["cpu/temp".to_string()];
    if let Some(g) = snap.gpu() {
        sources.push(Source { id: "gpu".into(), name: Text::plain("GPU"), hw: (&g.name).into(), temp: g.temp.clone() });
        listed.push(format!("gpu/{}/temp", g.id));
    }
    let extra = ctx.hub.table.lock().of_kind(Kind::Temperature);
    let extra = extra.into_iter().filter(|r| !listed.contains(&r.id));
    sources.extend(extra.map(|r| Source { id: r.id, name: r.name, hw: r.hw, temp: r.value }));
    let reason = fans.is_empty().then(|| {
        if !ctx.elevated {
            Key::fans_need_admin
        } else if sidecar::executable().is_none() {
            Key::fans_no_component
        } else if sidecar::pawnio_version().is_none() {
            Key::fans_no_pawnio
        } else {
            Key::fans_not_allowed
        }
    });
    Ok(Status {
        on: cfg.on,
        running: engine::is_running(),
        curves: cfg.curves,
        fans,
        sources,
        live,
        asked: asked.map(|(by, curve)| Asked { by, curve }),
        reason,
        critical: Critical { cpu: curve::CRITICAL_CPU, gpu: curve::CRITICAL_GPU },
    })
}

#[derive(Deserialize)]
pub struct SaveArgs {
    curves: Vec<Curve>,
    assign: BTreeMap<String, u32>,
}

/// Saves the curves. The engine picks up the change within a second.
pub fn save(ctx: &Arc<Ctx>, a: SaveArgs) -> Res<Status> {
    let mut curves = a.curves;
    for c in &mut curves {
        c.name = Text::Plain(c.name.to_string().trim().chars().take(40).collect());
        c.recognize();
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
        return Err(ApiError::invalid(msg::curve_repeated()));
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
        ctx.require_admin(msg::fans_controlling())?;
        if config(ctx).assign.is_empty() {
            return Err(ApiError::invalid(msg::fans_choose()));
        }
    }
    store(ctx, Config { on: a.on, ..config(ctx) })?;
    engine::ensure(ctx);
    if !a.on {
        // The answer only comes back with the fans already given back.
        for _ in 0..40 {
            if !engine::is_running() || engine::with(|r| r.asked().is_some()) {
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

/// Takes a fan to 100% for a few seconds, so that the person finds out which one it is.
pub fn identify(ctx: &Arc<Ctx>, a: FanArgs) -> Res<()> {
    ctx.require_admin(msg::fans_controlling())?;
    if !fan_ids(ctx).contains(&a.id) {
        return Err(ApiError::invalid(msg::fans_unavailable()));
    }
    engine::with(|r| r.probe = Some((a.id, Instant::now() + PROBE)));
    engine::ensure(ctx);
    Ok(())
}

/// Available curves, for the game profiles.
pub fn curves(ctx: &Ctx) -> Vec<(u32, Text)> {
    config(ctx).curves.into_iter().map(|c| (c.id, c.name)).collect()
}

/// Is there any fan that alkaline can control?
pub fn ready(ctx: &Arc<Ctx>) -> bool {
    !fan_ids(ctx).is_empty()
}

/// One curve for all the fans, while a game is open or the PC is dedicated to AI. `None` gives back the usual choice.
pub fn follow(ctx: &Arc<Ctx>, by: By, curve: Option<u32>) -> Res<()> {
    if curve.is_some() && !ready(ctx) {
        ctx.require_admin(msg::fans_curve())?;
        return Err(ApiError::unsupported(msg::fans_none()));
    }
    follow_soon(ctx, by, curve)
}

/// The same when the app opens: the fans only show up seconds later, with the sensors, and the engine waits for them.
pub fn follow_soon(ctx: &Arc<Ctx>, by: By, curve: Option<u32>) -> Res<()> {
    if let Some(id) = curve {
        ctx.require_admin(msg::fans_curve())?;
        if !config(ctx).curves.iter().any(|c| c.id == id) {
            return Err(ApiError::invalid(msg::fans_curve_deleted()));
        }
    }
    engine::with(|r| r.ask(by, curve));
    engine::ensure(ctx);
    Ok(())
}

pub fn start(ctx: &Arc<Ctx>) {
    if !ctx.elevated {
        return;
    }
    let c = ctx.clone();
    // Querying the firmware takes a few seconds; the app doesn't wait for that to open.
    let _ = std::thread::Builder::new().name("alkaline-fans-start".into()).spawn(move || {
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
    fn saves_curves_and_drops_orphaned_links() {
        let ctx = Ctx::new(Paths::at(temp_dir("fans")));
        *CONFIG.lock() = None;
        let c = config(&ctx);
        assert_eq!((c.on, c.curves.len()), (false, 3));
        let mut curves = c.curves.clone();
        curves.push(Curve { id: 0, name: " New ".into(), ..curves[0].clone() });
        curves.remove(0);
        let assign = BTreeMap::from([("a".into(), 1), ("b".into(), 2)]);
        let s = save(&ctx, SaveArgs { curves: curves.clone(), assign }).unwrap();
        assert_eq!(s.curves.iter().map(|c| c.id).collect::<Vec<_>>(), [2, 3, 4]);
        assert_eq!(s.curves[2].name, "New");
        assert_eq!(config(&ctx).assign.keys().collect::<Vec<_>>(), ["b"]);
        // Survives reopening the app.
        *CONFIG.lock() = None;
        assert_eq!(config(&ctx).curves.len(), 3);
        curves[0].points.clear();
        assert!(save(&ctx, SaveArgs { curves, assign: BTreeMap::new() }).is_err());
        *CONFIG.lock() = None;
    }

    #[test]
    fn a_damaged_file_never_hands_over_a_curve_without_points() {
        let ctx = Ctx::new(Paths::at(temp_dir("fans2")));
        let file = ctx.paths.file(FILE);
        let good = r#"{"id":7,"name":"Mine","sources":["cpu"],"points":[[40,20],[80,100]],"hysteresis":4}"#;
        std::fs::write(&file, format!(r#"{{"on":true,"curves":[{{"id":3}},{good}],"assign":{{"a":3,"b":7}}}}"#))
            .unwrap();
        let c = saved(&ctx);
        assert_eq!(c.curves.iter().map(|c| c.id).collect::<Vec<_>>(), [7]);
        assert_eq!(c.assign, BTreeMap::from([("b".into(), 7)]), "the fan of the lost curve goes back to automatic");
        // None left: the ones that come with alkaline.
        for text in ["{}", r#"{"on":true,"curves":[{"id":3}],"assign":{"a":3}}"#, "not a file of alkaline"] {
            std::fs::write(&file, text).unwrap();
            let c = saved(&ctx);
            assert_eq!(c.curves.len(), 3, "{text}");
            assert!(c.curves.iter().all(|c| c.check().is_ok()) && c.assign.is_empty());
        }
    }

    #[test]
    fn each_fan_shows_the_reading_of_its_own_card() {
        let live = |key: &str, name: &str, rpm: f64| {
            let mut g = GpuLive::for_test();
            (g.key, g.name, g.fan_rpm) = (key.into(), name.into(), SensorValue::of(rpm));
            g
        };
        // One name is the start of the other, and two cards have the same name.
        let cards = [
            live("10de:2504@1", "NVIDIA GeForce RTX 3060", 1000.0),
            live("10de:2489@2", "NVIDIA GeForce RTX 3060 Ti", 2000.0),
            live("10de:2489@3", "NVIDIA GeForce RTX 3060 Ti", 3000.0),
        ];
        let rpm = |gpu: &str| {
            let f = GpuFan { gpu: gpu.into(), index: 0, name: Text::default(), min: 0.0, max: 100.0, percent: None };
            reading(&cards, &f).and_then(|g| g.fan_rpm.get())
        };
        assert_eq!(
            [rpm("10de:2504@1"), rpm("10de:2489@2"), rpm("10de:2489@3")],
            [Some(1000.0), Some(2000.0), Some(3000.0)]
        );
        assert_eq!(rpm("1002:744c@4"), None);
    }
}
