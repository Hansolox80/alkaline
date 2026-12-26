//! Overlay: a panel on top of the game with FPS, temperatures and usage. It doesn't inject anything into the game.

use crate::core::config::OverlayConfig;
use crate::core::fmt::{degree, degrees, num, size};
use crate::core::host::{self, Event};
use crate::core::hud::{self, Cell, Item, Painter, Place, Spec, Tone};
use crate::core::telemetry::{Fps, Snapshot};
use crate::core::{elevation, fps, win, ApiError, Ctx, Res, SensorValue};
use crate::i18n::msg;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT};

const PANEL: &str = "overlay";
const HOTKEY: i32 = 1;
const TICK: Duration = Duration::from_millis(250);
/// Without Admin, the FPS meter always fails. There is no point in insisting on every frame.
const RETRY: Duration = Duration::from_secs(20);

static RUN: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
static FPS_ERROR: Mutex<Option<ApiError>> = Mutex::new(None);
/// Windows refused the shortcut because another program already uses it.
static TAKEN: AtomicBool = AtomicBool::new(false);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    on: bool,
    /// Why the FPS doesn't show up. Empty while the overlay is off.
    fps_error: Option<ApiError>,
    hotkey_taken: bool,
    fps: Option<Fps>,
}

#[derive(Deserialize)]
pub struct OnArgs {
    on: bool,
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    Ok(Status {
        on: is_on(),
        fps_error: FPS_ERROR.lock().clone(),
        hotkey_taken: TAKEN.load(Ordering::Relaxed),
        fps: ctx.hub.fps.read().clone(),
    })
}

pub fn set(ctx: &Arc<Ctx>, a: OnArgs) -> Res<Status> {
    if a.on {
        turn_on(ctx);
    } else {
        turn_off();
    }
    status(ctx, ())
}

/// Turns the Ctrl + Shift + O shortcut on or off.
pub fn hotkey(ctx: &Arc<Ctx>, a: OnArgs) -> Res<Status> {
    ctx.update_config(|c| c.overlay.hotkey = a.on)?;
    bind_hotkey(a.on);
    status(ctx, ())
}

pub fn is_on() -> bool {
    RUN.lock().is_some()
}

pub fn start(ctx: &Arc<Ctx>) {
    let c = ctx.clone();
    host::on_event(move |e| {
        if e == Event::Hotkey(HOTKEY) {
            if is_on() {
                turn_off();
            } else {
                turn_on(&c);
            }
        }
    });
    if ctx.config().overlay.hotkey {
        bind_hotkey(true);
    }
}

fn bind_hotkey(on: bool) {
    host::unregister_hotkey(HOTKEY);
    let ok = !on || host::register_hotkey(HOTKEY, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, b'O' as u32);
    TAKEN.store(!ok, Ordering::Relaxed);
}

pub fn turn_on(ctx: &Arc<Ctx>) {
    let mut run = RUN.lock();
    if run.is_some() {
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    *run = Some(stop.clone());
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new().name("overlay".into()).spawn(move || draw(&ctx, &stop));
}

pub fn turn_off() {
    if let Some(s) = RUN.lock().take() {
        s.store(true, Ordering::Relaxed);
    }
}

fn draw(ctx: &Arc<Ctx>, stop: &AtomicBool) {
    let mut failed: Option<Instant> = None;
    let mut rows: Vec<Item> = vec![];
    let mut last = (0u32, OverlayConfig::default());
    while !stop.load(Ordering::Relaxed) {
        let cfg = ctx.config().overlay.clone();
        let mut frames = vec![];
        if !wants_fps(&cfg) {
            *FPS_ERROR.lock() = None;
        } else if failed.is_none_or(|t| t.elapsed() > RETRY) {
            match fps::watch(&ctx.hub) {
                Ok(m) => {
                    failed = None;
                    *FPS_ERROR.lock() = None;
                    let since = win::qpc() - (hud::GRAPH_S * win::qpc_freq() as f64) as i64;
                    frames = m.since(since).0;
                }
                Err(e) => {
                    failed = Some(Instant::now());
                    *FPS_ERROR.lock() = Some(e);
                }
            }
        }
        // Numbers every 0.5 s, to give time to read; the chart moves every 0.25 s.
        if last.0 % 2 == 0 || last.1 != cfg {
            let fps = ctx.hub.fps.read().clone();
            rows = items(&cfg, &ctx.hub.latest(), fps.as_ref(), failed.is_none());
        }
        last = (last.0.wrapping_add(1), cfg);
        if let Some(Item::Graph(g)) = rows.iter_mut().find(|i| matches!(i, Item::Graph(_))) {
            *g = frames;
        }
        // Turned off in the meantime: doesn't bring the panel back.
        let run = RUN.lock();
        if stop.load(Ordering::Relaxed) {
            break;
        }
        hud::show(PANEL, spec(&last.1, rows.clone()));
        drop(run);
        std::thread::sleep(TICK);
    }
    // Another cycle may have already started; in that case, the panel is its own.
    let run = RUN.lock();
    if run.is_none() {
        hud::hide(PANEL);
        *FPS_ERROR.lock() = None;
    }
}

fn spec(cfg: &OverlayConfig, items: Vec<Item>) -> Spec {
    let px = match cfg.size.as_str() {
        "small" => 11.0,
        "large" => 18.0,
        _ => 14.0,
    };
    Spec { items, px, opacity: cfg.opacity as f32, place: Place::Corner(cfg.corner.clone()) }
}

/// The panel as it would look on the screen now, for the settings page.
pub fn preview(ctx: &Arc<Ctx>) -> Vec<u8> {
    let cfg = ctx.config().overlay.clone();
    let fps = ctx.hub.fps.read().clone();
    let s = spec(&cfg, items(&cfg, &ctx.hub.latest(), fps.as_ref(), elevation::is_elevated()));
    // Twice the size, so that it's sharp on scaled displays.
    Painter::default().paint(&s.items, (s.px * 2.0) as i32, s.opacity).map(|i| i.bytes()).unwrap_or_default()
}

fn wants_fps(c: &OverlayConfig) -> bool {
    ["fps", "frametime", "low1", "graph"].iter().any(|m| c.shows(m))
}

/// `measured` = the FPS meter is working.
fn items(c: &OverlayConfig, s: &Snapshot, fps: Option<&Fps>, measured: bool) -> Vec<Item> {
    let mut out = vec![];
    let row = |label: &str, cells: Vec<Option<Cell>>| Item::Row { label: label.into(), cells };
    let text = |v: Option<f64>, digits, unit| match v {
        Some(v) => Cell::new(num(v, digits).to_string(), unit, Tone::Text),
        None => Cell::new("—".into(), "", Tone::Dim),
    };
    let field = |f: &str| c.fields.iter().any(|x| x == f);
    // Without a reading, the cell stays empty. The settings page gives the reason for each one.
    let cell = |on: bool, v: &SensorValue, unit, tone: Option<(f64, f64)>| {
        let v = v.get().filter(|_| on)?;
        Cell::new(num(v, 0).to_string(), unit, tone.map_or(Tone::Text, |(a, b)| Tone::at(v, a, b)))
    };
    let heat = |v: &SensorValue, warn, critical| {
        let v = v.get().filter(|_| field("temp"))?;
        Cell::new(num(degrees(v), 0).to_string(), degree(), Tone::at(v, warn, critical))
    };

    if !measured && wants_fps(c) {
        out.push(Item::Note(msg::overlay_fps_admin().to_string()));
    } else {
        match (c.shows("fps"), c.shows("frametime")) {
            (true, ft) => {
                let ms = ft.then(|| text(fps.map(|f| f.frametime_ms), 1, "ms")).flatten();
                out.push(row("FPS", vec![text(fps.map(|f| f.fps), 0, ""), ms]));
            }
            (false, true) => {
                out.push(row(&msg::overlay_frame().to_string(), vec![None, text(fps.map(|f| f.frametime_ms), 1, "ms")]))
            }
            _ => {}
        }
        if c.shows("low1") {
            out.push(row("1% low", vec![text(fps.and_then(|f| f.low1), 0, "")]));
            out.push(row(&format!("{}% low", num(0.1, 1)), vec![text(fps.and_then(|f| f.low01), 0, "")]));
        }
        if c.shows("graph") {
            out.push(Item::Graph(vec![]));
        }
    }
    if let (true, Some(g)) = (c.shows("gpu"), s.gpu()) {
        out.push(row(
            "GPU",
            vec![
                cell(field("load"), &g.load, "%", None),
                heat(&g.temp, 82.0, 88.0),
                cell(field("power"), &g.power_w, "W", None),
                cell(field("clock"), &g.core_mhz, "MHz", None),
            ],
        ));
    }
    if c.shows("cpu") {
        out.push(row(
            "CPU",
            vec![
                cell(field("load"), &s.cpu.load, "%", None),
                heat(&s.cpu.temp, 88.0, 95.0),
                cell(field("power"), &s.cpu.power_w, "W", None),
                cell(field("clock"), &s.cpu.clock_mhz, "MHz", None),
            ],
        ));
    }
    let gb = |label: &str, used: f64, total: f64, warn: (f64, f64)| {
        let p = used / total * 100.0;
        let (v, unit) = match size(used as u64).to_string().rsplit_once(' ') {
            Some((v, "GB")) => (v.to_string(), "GB"),
            Some((v, _)) => (v.to_string(), "MB"),
            None => (String::new(), ""),
        };
        row(
            label,
            vec![Cell::new(num(p, 0).to_string(), "%", Tone::at(p, warn.0, warn.1)), Cell::new(v, unit, Tone::Text)],
        )
    };
    if let (true, Some(g)) = (c.shows("vram"), s.gpu()) {
        if let (Some(u), Some(t)) = (g.vram_used.get(), g.vram_total.get().filter(|t| *t > 0.0)) {
            out.push(gb("VRAM", u, t, (92.0, 98.0)));
        }
    }
    if c.shows("ram") && s.ram.total > 0.0 {
        out.push(gb("RAM", s.ram.used, s.ram.total, (90.0, 96.0)));
    }
    // A line with only the name says nothing.
    out.retain(|i| !matches!(i, Item::Row { cells, .. } if cells.iter().all(Option::is_none)));
    out
}

pub fn stop() {
    turn_off();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::hud::tests::flaws;
    use crate::core::providers::cpu::CpuLive;
    use crate::core::providers::gpu::GpuLive;
    use crate::i18n::{with, Lang, TempUnit};

    fn snap() -> Snapshot {
        let mut s = Snapshot::default();
        s.cpu.load = SensorValue::of(48.4);
        s.cpu.temp = SensorValue::RequiresAdmin;
        s.cpu.clock_mhz = SensorValue::of(4250.0);
        s.ram.total = 16.0 * 1073741824.0;
        s.ram.used = 12.4 * 1073741824.0;
        let g = GpuLive {
            load: SensorValue::of(97.0),
            temp: SensorValue::of(90.0),
            vram_used: SensorValue::of(5.1 * 1073741824.0),
            vram_total: SensorValue::of(6.0 * 1073741824.0),
            ..GpuLive::for_test()
        };
        s.gpus.push(g);
        s
    }

    fn show(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|i| match i {
                Item::Row { label, cells } => {
                    let c = cells.iter().map(|c| c.as_ref().map_or("·".into(), |c| format!("{}{}", c.value, c.unit)));
                    format!("{label}: {}", c.collect::<Vec<_>>().join(" "))
                }
                Item::Graph(_) => "chart".into(),
                Item::Note(t) => t.clone(),
                Item::Bar { .. } | Item::Loose { .. } => unreachable!("only in the mini-widget"),
            })
            .collect()
    }

    #[test]
    fn builds_the_lines_with_real_data() {
        let f =
            Fps { process: "game.exe".into(), pid: 1, fps: 142.6, frametime_ms: 7.01, low1: Some(98.0), low01: None };
        let c = OverlayConfig::default();
        assert_eq!(
            show(&items(&c, &snap(), Some(&f), true)),
            [
                "FPS: 143 7.0ms",
                "1% low: 98",
                "0.1% low: —",
                "chart",
                "GPU: 97% 90°C · ·",
                "CPU: 48% · · 4,250MHz",
                "VRAM: 85% 5.1GB",
                "RAM: 78% 12.4GB",
            ]
        );
    }

    /// The longest values that a PC can give, and the ones that are missing.
    fn extremes() -> [(Snapshot, Option<Fps>, bool); 3] {
        let mut most = snap();
        let of = SensorValue::of;
        most.cpu = CpuLive { load: of(100.0), temp: of(105.0), power_w: of(1250.0), clock_mhz: of(6200.0), ..most.cpu };
        (most.ram.used, most.ram.total) = (1023.9 * 1073741824.0, 1024.0 * 1073741824.0);
        let g = &mut most.gpus[0];
        (g.load, g.temp, g.power_w, g.core_mhz) = (of(100.0), of(110.0), of(1000.0), of(3500.0));
        (g.vram_used, g.vram_total) = (of(191.9 * 1073741824.0), of(192.0 * 1073741824.0));
        let fps = |fps, frametime_ms, low| Fps {
            process: "game.exe".into(),
            pid: 1,
            fps,
            frametime_ms,
            low1: low,
            low01: low,
        };
        [
            (most, Some(fps(12_345.6, 9_999.9, Some(10_000.0))), true),
            (snap(), Some(fps(59.9, 16.7, None)), true),
            (Snapshot::default(), None, false),
        ]
    }

    #[test]
    fn nothing_is_out_of_place_in_any_size_language_or_choice() {
        let all = ["fps", "frametime", "low1", "graph", "gpu", "cpu", "vram", "ram"];
        let mut seen = 0;
        for lang in [Lang::En, Lang::PtBr] {
            for (s, fps, measured) in &extremes() {
                // Everything, everything but one, and each one alone.
                let without = |x: &str| all.iter().filter(|m| **m != x).map(|m| m.to_string()).collect::<Vec<_>>();
                let choices =
                    std::iter::once(without("")).chain(all.map(without)).chain(all.map(|m| vec![m.to_string()]));
                for metrics in choices {
                    let c = OverlayConfig { metrics, ..Default::default() };
                    let i = with(lang, TempUnit::F, || items(&c, s, fps.as_ref(), *measured));
                    // Each size of the letters, from 100% to 300% of Windows.
                    for px in [11, 14, 18, 23, 28, 42, 54] {
                        assert_eq!(flaws(&mut Painter::default(), &i, px), [""; 0], "{px} px, {:?}", show(&i));
                        seen += 1;
                    }
                }
            }
        }
        assert_eq!(seen, 2 * 3 * 17 * 7);
    }

    #[test]
    fn respects_the_choice_and_warns_without_admin() {
        let c = OverlayConfig {
            metrics: ["fps", "gpu"].map(String::from).to_vec(),
            fields: vec!["temp".into()],
            ..Default::default()
        };
        let i = items(&c, &snap(), None, false);
        assert_eq!(show(&i), ["FPS needs Admin", "GPU: · 90°C · ·"]);
        let Item::Row { cells, .. } = &i[1] else { panic!() };
        assert_eq!(cells[1].as_ref().unwrap().tone, Tone::Crit);
        assert!(!wants_fps(&OverlayConfig { metrics: vec!["cpu".into()], ..Default::default() }));
    }
}
