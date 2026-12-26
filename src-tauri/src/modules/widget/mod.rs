//! Mini-widget: a small, translucent panel on the desktop, with CPU, GPU, RAM and network. It's a native window: it
//! stays on the screen with alkaline only in the tray, without opening WebView2.

use crate::core::fmt::{degree, degrees, num, rate, size};
use crate::core::hud::{self, Act, Cell, Item, Place, Spec, Tone};
use crate::core::telemetry::Snapshot;
use crate::core::{Ctx, Res, SensorValue};
use crate::i18n::msg;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const PANEL: &str = "widget";
const SIZES: [&str; 3] = ["small", "medium", "large"];

/// Held while a frame is being sent, so that the panel doesn't come back after being turned off.
static ON: Mutex<bool> = Mutex::new(false);

pub fn start(ctx: &Arc<Ctx>) {
    let c = Arc::downgrade(ctx);
    hud::on_act(move |a| {
        if let Some(c) = c.upgrade() {
            act(&c, a);
        }
    });
    let c = Arc::downgrade(ctx);
    ctx.hub.subscribe(move |s| {
        let on = ON.lock();
        if let Some(c) = c.upgrade().filter(|_| *on) {
            show(&c, s);
        }
    });
    // The first telemetry reading already shows the panel.
    *ON.lock() = ctx.config().widget.restore_on_start;
}

pub fn stop() {
    set(false);
}

pub fn is_on() -> bool {
    *ON.lock()
}

fn set(on: bool) {
    let mut g = ON.lock();
    *g = on;
    if !on {
        hud::hide(PANEL);
    }
}

pub fn turn(ctx: &Arc<Ctx>, on: bool) {
    set(on);
    if on {
        show(ctx, &ctx.hub.latest());
    }
}

fn act(ctx: &Arc<Ctx>, a: Act) {
    match a {
        Act::Moved(x, y) => {
            let _ = ctx.update_config(|c| (c.widget.x, c.widget.y) = (Some(x), Some(y)));
        }
        Act::Open => {
            if let Some(app) = ctx.app() {
                crate::app::show_window(app, ctx);
            }
        }
        Act::ToggleTop => {
            let _ = ctx.update_config(|c| c.widget.always_on_top ^= true);
            show(ctx, &ctx.hub.latest());
        }
        Act::Close => set(false),
    }
}

fn show(ctx: &Ctx, s: &Snapshot) {
    let c = &ctx.config().widget;
    let px = match c.size.as_str() {
        "small" => 11.0,
        "large" => 16.0,
        _ => 13.0,
    };
    let place = Place::Free { at: c.x.zip(c.y), on_top: c.always_on_top };
    hud::show(PANEL, Spec { items: items(s), px, opacity: c.opacity as f32, place });
}

fn items(s: &Snapshot) -> Vec<Item> {
    // `shown` is what appears; the color always comes from the reading itself, in °C.
    let cell = |v: &SensorValue, unit, shown: fn(f64) -> f64, tone: fn(f64) -> Tone| match v.get() {
        Some(v) => Cell::new(num(shown(v), 0).to_string(), unit, tone(v)),
        None => Cell::new("—".into(), "", Tone::Dim),
    };
    let chip = |label: &str, load: &SensorValue, temp: &SensorValue, tone: fn(f64) -> Tone| Item::Bar {
        label: label.into(),
        part: load.get().map(|v| (v / 100.0) as f32),
        tone: Tone::Text,
        cells: vec![cell(load, "%", |v| v, |_| Tone::Text), cell(temp, degree(), degrees, tone)],
    };
    let mut out = vec![chip("CPU", &s.cpu.load, &s.cpu.temp, |v| Tone::at(v, 88.0, 95.0))];
    if let Some(g) = s.gpu() {
        out.push(chip("GPU", &g.load, &g.temp, |v| Tone::at(v, 82.0, 88.0)));
    }
    if s.ram.total > 0.0 {
        let p = s.ram.used / s.ram.total * 100.0;
        let tone = Tone::at(p, 90.0, 96.0);
        let used = size(s.ram.used as u64).to_string();
        let (used, unit) = used.rsplit_once(' ').map_or(("—", ""), |(v, u)| (v, if u == "GB" { "GB" } else { "MB" }));
        out.push(Item::Bar {
            label: "RAM".into(),
            part: Some((p / 100.0) as f32),
            tone,
            cells: vec![Cell::new(num(p, 0).to_string(), "%", tone), Cell::new(used.into(), unit, Tone::Text)],
        });
    }
    let flow = |arrow: &str, v: &SensorValue| {
        let (value, unit) = v.get().map(rate).map_or(("—".into(), ""), |(v, unit)| (v.to_string(), unit));
        Cell { value: format!("{arrow} {value}"), unit, tone: Tone::Text }
    };
    out.push(Item::Loose {
        label: msg::net().to_string(), cells: vec![flow("↓", &s.net.down), flow("↑", &s.net.up)]
    });
    out
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    on: bool,
    size: String,
    opacity: f64,
    always_on_top: bool,
    restore_on_start: bool,
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let c = ctx.config().widget.clone();
    Ok(Status {
        on: is_on(),
        size: c.size,
        opacity: c.opacity,
        always_on_top: c.always_on_top,
        restore_on_start: c.restore_on_start,
    })
}

#[derive(Deserialize)]
pub struct OnArgs {
    on: bool,
}

pub fn enable(ctx: &Arc<Ctx>, a: OnArgs) -> Res<Status> {
    turn(ctx, a.on);
    status(ctx, ())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigArgs {
    #[serde(default)]
    size: Option<String>,
    #[serde(default)]
    opacity: Option<f64>,
    #[serde(default)]
    always_on_top: Option<bool>,
    #[serde(default)]
    restore_on_start: Option<bool>,
    /// Goes back to the bottom right corner.
    #[serde(default)]
    recenter: bool,
}

pub fn config(ctx: &Arc<Ctx>, a: ConfigArgs) -> Res<Status> {
    ctx.update_config(|c| {
        let w = &mut c.widget;
        if let Some(s) = a.size.filter(|s| SIZES.contains(&s.as_str())) {
            w.size = s;
        }
        w.opacity = a.opacity.unwrap_or(w.opacity);
        w.always_on_top = a.always_on_top.unwrap_or(w.always_on_top);
        w.restore_on_start = a.restore_on_start.unwrap_or(w.restore_on_start);
        if a.recenter {
            (w.x, w.y) = (None, None);
        }
    })?;
    let on = ON.lock();
    if *on {
        show(ctx, &ctx.hub.latest());
    }
    drop(on);
    status(ctx, ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::hud::tests::flaws;
    use crate::core::hud::Painter;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::providers::gpu::GpuLive;
    use crate::core::telemetry::Ram;
    use crate::i18n::{with, Lang, TempUnit};

    #[test]
    fn four_rows_with_real_data() {
        let mut s = Snapshot::default();
        s.cpu.load = SensorValue::of(48.4);
        s.cpu.temp = SensorValue::RequiresAdmin;
        s.ram = Ram { used: 9.9 * 1073741824.0, total: 16.0 * 1073741824.0, load: 61.9, ..Default::default() };
        s.net.down = SensorValue::of(1_260_000.0);
        s.net.up = SensorValue::of(120_000.0);
        s.gpus.push(GpuLive { load: SensorValue::of(97.0), temp: SensorValue::of(90.0), ..GpuLive::for_test() });
        let l = items(&s);
        let [Item::Bar { cells: cpu, .. }, Item::Bar { cells: gpu, part, .. }, Item::Bar { cells: ram, .. }, Item::Loose { cells: net, .. }] =
            l.as_slice()
        else {
            panic!("{l:?}")
        };
        // Without a reading a dash appears, never a zero.
        assert_eq!(cpu[1].as_ref().unwrap().value, "—");
        assert_eq!((gpu[1].as_ref().unwrap().tone, *part), (Tone::Crit, Some(0.97)));
        assert_eq!((ram[0].as_ref().unwrap().value.as_str(), ram[1].as_ref().unwrap().value.as_str()), ("62", "9.9"));
        assert_eq!((net[0].value.as_str(), net[1].unit), ("↓ 1.3", "KB/s"));
    }

    #[test]
    fn nothing_is_out_of_place_in_any_size_or_language() {
        let of = SensorValue::of;
        let mut most = Snapshot::default();
        (most.cpu.load, most.cpu.temp) = (of(100.0), of(105.0));
        most.ram = Ram { used: 1023.9 * 1073741824.0, total: 1024.0 * 1073741824.0, load: 100.0, ..Default::default() };
        (most.net.down, most.net.up) = (of(999.9e6), of(1_234.5e6));
        most.gpus.push(GpuLive { load: of(100.0), temp: of(110.0), ..GpuLive::for_test() });
        let mut least = Snapshot::default();
        least.ram = Ram { used: 512.0 * 1048576.0, total: 4.0 * 1073741824.0, load: 12.5, ..Default::default() };
        for lang in [Lang::En, Lang::PtBr] {
            for px in [11, 13, 16, 20, 24, 32, 48] {
                // The same panel goes from one reading to the other without moving its columns.
                let mut p = Painter::default();
                for s in [&most, &least, &most] {
                    let i = with(lang, TempUnit::F, || items(s));
                    assert_eq!(flaws(&mut p, &i, px), [""; 0], "{px} px, {i:?}");
                }
            }
        }
    }

    #[test]
    fn settings_are_saved_and_kept_within_limits() {
        let ctx = Ctx::new(Paths::at(temp_dir("widget")));
        let a = |j: &str| serde_json::from_str::<ConfigArgs>(j).unwrap();
        let s = config(&ctx, a(r#"{"size":"large","opacity":0.01,"alwaysOnTop":false}"#)).unwrap();
        assert_eq!((s.size.as_str(), s.opacity, s.always_on_top, s.on), ("large", 0.3, false, false));
        assert_eq!(config(&ctx, a(r#"{"size":"huge"}"#)).unwrap().size, "large");
        act(&ctx, Act::Moved(10, -20));
        assert_eq!(ctx.config().widget.x.zip(ctx.config().widget.y), Some((10, -20)));
        config(&ctx, a(r#"{"recenter":true}"#)).unwrap();
        assert_eq!(ctx.config().widget.x, None);
    }
}
