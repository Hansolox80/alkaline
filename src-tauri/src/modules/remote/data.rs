//! O que sai deste PC: a leitura completa para o celular e a linha compacta para um display.

use crate::core::telemetry::{Fps, Io, Snapshot};
use crate::core::{fps, Ctx, SensorValue};
use parking_lot::{Condvar, Mutex};
use serde::Serialize;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Entrega cada leitura nova a quem estiver esperando.
#[derive(Default)]
pub struct Feed {
    last: Mutex<(u64, Arc<Snapshot>)>,
    ready: Condvar,
}

impl Feed {
    /// Espera uma leitura mais nova que `seen`. `None` = o prazo acabou.
    pub fn next(&self, seen: &mut u64, wait: Duration) -> Option<Arc<Snapshot>> {
        let mut g = self.last.lock();
        if g.0 == *seen {
            self.ready.wait_for(&mut g, wait);
        }
        (g.0 != *seen).then(|| {
            *seen = g.0;
            g.1.clone()
        })
    }

    fn push(&self, s: &Arc<Snapshot>) {
        let mut g = self.last.lock();
        *g = (g.0 + 1, s.clone());
        self.ready.notify_all();
    }
}

/// A inscrição na telemetria acontece no primeiro uso.
pub fn feed(ctx: &Ctx) -> &'static Feed {
    static FEED: OnceLock<Feed> = OnceLock::new();
    static SUBSCRIBED: OnceLock<()> = OnceLock::new();
    let f = FEED.get_or_init(Feed::default);
    SUBSCRIBED.get_or_init(|| ctx.hub.subscribe(|s| FEED.get().into_iter().for_each(|f| f.push(s))));
    f
}

/// Mantém o medidor de FPS ligado enquanto alguém acompanha de fora. Sem Admin ele não existe.
pub fn keep_fps(ctx: &Ctx) {
    static FAILED: Mutex<Option<Instant>> = Mutex::new(None);
    if !ctx.elevated || FAILED.lock().is_some_and(|t| t.elapsed() < Duration::from_secs(20)) {
        return;
    }
    let failed = fps::watch(&ctx.hub).is_err();
    *FAILED.lock() = failed.then(Instant::now);
}

fn short(v: &SensorValue) -> Option<f64> {
    v.get().map(|v| (v * 10.0).round() / 10.0)
}

fn why(v: &SensorValue) -> Option<&str> {
    match v {
        SensorValue::Available(_) => None,
        SensorValue::RequiresAdmin => Some("só com o alkaline em modo completo no PC"),
        SensorValue::Unsupported => Some("este PC não informa"),
        SensorValue::Unavailable(r) => Some(r),
    }
}

/// CPU ou GPU. Leitura ausente vai como `null`, com o motivo da temperatura em `why`.
#[derive(Serialize)]
struct Chip<'a> {
    load: Option<f64>,
    temp: Option<f64>,
    clock: Option<f64>,
    power: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<&'a str>,
}

/// Uma leitura para o celular.
#[derive(Serialize)]
pub struct Live<'a> {
    t: u64,
    cpu: Chip<'a>,
    gpu: Option<Chip<'a>>,
    /// Bytes em uso e total.
    ram: [f64; 2],
    vram: Option<[f64; 2]>,
    /// Bytes por segundo: recebidos e enviados.
    net: [Option<f64>; 2],
    /// Bytes por segundo lidos e gravados, e % do tempo ocupado.
    disk: [Option<f64>; 3],
    fps: Option<&'a Fps>,
    battery: Option<u8>,
    plugged: Option<bool>,
}

fn flow(io: &Io) -> [Option<f64>; 2] {
    [&io.down, &io.up].map(|v| v.get().map(f64::round))
}

impl<'a> Live<'a> {
    pub fn of(s: &'a Snapshot) -> Self {
        let g = s.gpu();
        let vram = g.and_then(|g| Some([g.vram_used.get()?, g.vram_total.get()?])).filter(|v| v[1] > 0.0);
        let [read, write] = flow(&s.disk);
        Self {
            t: s.ts,
            cpu: Chip {
                load: short(&s.cpu.load),
                temp: short(&s.cpu.temp),
                clock: short(&s.cpu.clock_mhz),
                power: short(&s.cpu.power_w),
                why: why(&s.cpu.temp),
            },
            gpu: g.map(|g| Chip {
                load: short(&g.load),
                temp: short(&g.temp),
                clock: short(&g.core_mhz),
                power: short(&g.power_w),
                why: why(&g.temp),
            }),
            ram: [s.ram.used, s.ram.total],
            vram,
            net: flow(&s.net),
            disk: [read, write, short(&s.disk_active)],
            fps: s.fps.as_ref(),
            battery: s.battery_percent,
            plugged: s.on_ac,
        }
    }
}

/// Uma linha por segundo para um display com microcontrolador: chaves curtas, números inteiros, só ASCII.
/// Sem leitura = `null`.
#[derive(Serialize)]
struct Line {
    /// CPU: uso em % e temperatura em °C.
    c: Option<i64>,
    ct: Option<i64>,
    /// GPU: uso em % e temperatura em °C.
    g: Option<i64>,
    gt: Option<i64>,
    /// RAM e memória de vídeo em uso, em %.
    r: Option<i64>,
    v: Option<i64>,
    /// Rede em KB/s: recebendo e enviando.
    d: Option<i64>,
    u: Option<i64>,
    /// FPS do jogo aberto.
    f: Option<i64>,
}

pub fn line(s: &Snapshot) -> String {
    let int = |v: &SensorValue| v.get().map(|v| v.round() as i64);
    let kb = |v: &SensorValue| v.get().map(|v| (v / 1000.0).round() as i64);
    let part = |used: f64, total: f64| (total > 0.0).then(|| (used / total * 100.0).round() as i64);
    let g = s.gpu();
    let l = Line {
        c: int(&s.cpu.load),
        ct: int(&s.cpu.temp),
        g: g.and_then(|g| int(&g.load)),
        gt: g.and_then(|g| int(&g.temp)),
        r: part(s.ram.used, s.ram.total),
        v: g.and_then(|g| part(g.vram_used.get()?, g.vram_total.get()?)),
        d: kb(&s.net.down),
        u: kb(&s.net.up),
        f: s.fps.as_ref().map(|f| f.fps.round() as i64),
    };
    serde_json::to_string(&l).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::providers::gpu::GpuLive;

    fn snap() -> Snapshot {
        let mut s = Snapshot::default();
        s.cpu.load = SensorValue::of(12.34);
        s.cpu.temp = SensorValue::RequiresAdmin;
        s.ram = crate::core::telemetry::Ram { used: 10.0, total: 16.0, load: 62.5 };
        s.net.down = SensorValue::of(1_234_567.0);
        s.net.up = SensorValue::of(400.0);
        s.gpus.push(GpuLive {
            load: SensorValue::of(97.6),
            temp: SensorValue::of(71.0),
            vram_used: SensorValue::of(3.0),
            vram_total: SensorValue::of(6.0),
            ..GpuLive::for_test()
        });
        s
    }

    #[test]
    fn linha_para_o_display() {
        let l = line(&snap());
        assert_eq!(l, r#"{"c":12,"ct":null,"g":98,"gt":71,"r":63,"v":50,"d":1235,"u":0,"f":null}"#);
        assert!(l.is_ascii());
        // Tudo no máximo ainda cabe no buffer comum de 128 bytes de um Arduino.
        let mut s = snap();
        s.cpu.temp = SensorValue::of(100.0);
        s.net.up = SensorValue::of(1.25e9);
        s.net.down = SensorValue::of(1.25e9);
        s.fps = Some(Fps { process: "x".into(), pid: 1, fps: 1000.0, frametime_ms: 1.0, low1: None, low01: None });
        assert!(line(&s).len() < 100, "{}", line(&s));
    }

    #[test]
    fn leitura_para_o_celular_diz_o_motivo_do_que_falta() {
        let s = snap();
        let j = serde_json::to_value(Live::of(&s)).unwrap();
        assert_eq!(j["cpu"]["load"], 12.3);
        assert!(j["cpu"]["temp"].is_null());
        assert!(j["cpu"]["why"].as_str().unwrap().contains("modo completo"));
        assert!(j["gpu"].get("why").is_none());
        assert_eq!(j["vram"], serde_json::json!([3.0, 6.0]));
    }

    #[test]
    fn cada_leitura_chega_uma_vez() {
        let f = Feed::default();
        let mut seen = 0;
        assert!(f.next(&mut seen, Duration::from_millis(5)).is_none());
        f.push(&Arc::new(snap()));
        assert!(f.next(&mut seen, Duration::ZERO).is_some());
        assert!(f.next(&mut seen, Duration::from_millis(5)).is_none());
    }
}
