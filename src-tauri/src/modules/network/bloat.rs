//! Bufferbloat: quanto a latência sobe quando a conexão está em uso pesado.
//!
//! Baixa e envia dados aleatórios no serviço público de teste de velocidade da Cloudflare enquanto mede o ping.

use super::Stats;
use crate::core::http::Client;
use crate::core::ip::{self, Pinger};
use crate::core::worker::{Status, Worker};
use crate::core::{ApiError, Ctx, Res};
use serde::Serialize;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

const SERVER: &str = "https://speed.cloudflare.com";
const TARGET: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);
const IDLE: Duration = Duration::from_secs(5);
const LOAD: Duration = Duration::from_secs(10);
/// Os primeiros segundos de carga são aceleração do TCP e ficam fora da velocidade.
const RAMP: Duration = Duration::from_secs(2);
const PING_EVERY: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Idle,
    Download,
    Upload,
    Done,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Sample {
    /// ms desde o início do teste.
    t: u64,
    ms: Option<f64>,
    phase: Phase,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Grade {
    grade: &'static str,
    /// Aumento da latência em ms: baixando e enviando.
    down: f64,
    up: f64,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    phase: Phase,
    progress: f64,
    samples: Vec<Sample>,
    idle: Stats,
    down: Stats,
    up: Stats,
    /// Bits por segundo.
    down_bps: Option<f64>,
    up_bps: Option<f64>,
    data_used: u64,
    grade: Option<Grade>,
    wifi: bool,
    error: Option<String>,
}

static W: LazyLock<Worker<State>> = LazyLock::new(Default::default);

pub fn bloat_start(_: &Arc<Ctx>, _: ()) -> Res<()> {
    W.start("bufferbloat", State::default(), |w| {
        if let Err(e) = run(w) {
            w.update(|s| s.error = Some(e.message));
        }
    })
}

pub fn bloat_status(_: &Arc<Ctx>, _: ()) -> Res<Status<State>> {
    Ok(W.status())
}

pub fn bloat_stop(_: &Arc<Ctx>, _: ()) -> Res<()> {
    W.stop();
    Ok(())
}

fn run(w: &'static Worker<State>) -> Res<()> {
    let a = ip::default_adapter().ok_or_else(|| ApiError::new("Este PC está sem conexão de rede."))?;
    w.update(|s| s.wifi = a.kind == "wifi");
    // Falha cedo se não houver internet, antes de abrir as conexões de carga.
    let r = Client::new(SERVER, 8000)?.request("GET", "/__down?bytes=1000", "", &[])?;
    if r.status >= 400 {
        return Err(ApiError::new("O servidor de teste recusou a conexão. Tente de novo em alguns minutos."));
    }
    let start = Instant::now();
    let end = AtomicBool::new(false);
    std::thread::scope(|sc| {
        sc.spawn(|| {
            let Ok(p) = Pinger::new() else { return };
            let mut next = Instant::now();
            while !end.load(Ordering::Relaxed) {
                let ms = p.ping(TARGET, 64, 1000).ms();
                w.update(|s| s.samples.push(Sample { t: start.elapsed().as_millis() as u64, ms, phase: s.phase }));
                next = (next + PING_EVERY).max(Instant::now());
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        });
        let r = phases(w);
        end.store(true, Ordering::Relaxed);
        r
    })?;
    w.update(|s| {
        s.phase = Phase::Done;
        s.progress = 1.0;
        s.grade = grade(&s.idle, &s.down, &s.up);
        if s.grade.is_none() {
            s.error = Some("O ping está bloqueado nesta rede, então não dá para medir a latência.".into());
        }
    });
    Ok(())
}

fn phase_stats(w: &Worker<State>, p: Phase) -> Stats {
    w.update(|s| {
        let v: Vec<Option<f64>> = s.samples.iter().filter(|x| x.phase == p).map(|x| x.ms).collect();
        // Descarta a aceleração do início de cada fase de carga.
        let skip = if p == Phase::Idle { 0 } else { v.len() * RAMP.as_millis() as usize / LOAD.as_millis() as usize };
        Stats::of(&v[skip.min(v.len())..])
    })
}

fn phases(w: &'static Worker<State>) -> Res<()> {
    let cancelled = || ApiError::new("Teste cancelado.");
    let total = (IDLE + LOAD * 2).as_secs_f64();
    let begin = Instant::now();
    let tick = || w.update(|s| s.progress = (begin.elapsed().as_secs_f64() / total).min(0.99));
    let until = Instant::now() + IDLE;
    while Instant::now() < until {
        if !w.sleep(Duration::from_millis(100)) {
            return Err(cancelled());
        }
        tick();
    }
    let idle = phase_stats(w, Phase::Idle);
    w.update(|s| s.idle = idle);
    for (phase, streams) in [(Phase::Download, 6), (Phase::Upload, 4)] {
        w.update(|s| s.phase = phase);
        let bps = load(w, phase, streams, &tick)?;
        let st = phase_stats(w, phase);
        w.update(|s| {
            if phase == Phase::Download {
                s.down = st;
                s.down_bps = bps;
            } else {
                s.up = st;
                s.up_bps = bps;
            }
        });
        if w.cancelled() {
            return Err(cancelled());
        }
    }
    Ok(())
}

/// Ocupa a conexão com várias transferências em paralelo e devolve a velocidade sustentada.
fn load(w: &'static Worker<State>, phase: Phase, streams: usize, tick: &dyn Fn()) -> Res<Option<f64>> {
    let bytes = AtomicU64::new(0);
    let t0 = Instant::now();
    let live = || t0.elapsed() < LOAD && !w.cancelled();
    let (mut at_ramp, mut measured) = (0, None);
    std::thread::scope(|sc| {
        for _ in 0..streams {
            sc.spawn(|| {
                let Ok(c) = Client::new(SERVER, 5000) else { return };
                let mut buf = vec![0u8; 64 << 10];
                // Conteúdo pseudoaleatório: dados repetidos seriam comprimidos no caminho.
                let mut x = 0x9E37_79B9u32;
                buf.iter_mut().for_each(|b| {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    *b = x as u8;
                });
                while live() {
                    let count = |n: usize| {
                        bytes.fetch_add(n as u64, Ordering::Relaxed);
                        live()
                    };
                    let ok = if phase == Phase::Download {
                        download(&c, &mut buf, count)
                    } else {
                        c.upload("/__up", 10_000_000, &buf, count).is_ok()
                    };
                    if !ok && live() {
                        std::thread::sleep(Duration::from_millis(300));
                    }
                }
            });
        }
        while live() {
            std::thread::sleep(Duration::from_millis(100));
            let n = bytes.load(Ordering::Relaxed);
            if t0.elapsed() < RAMP {
                at_ramp = n;
            } else {
                measured = Some((n - at_ramp) as f64 * 8.0 / (t0.elapsed() - RAMP).as_secs_f64().max(0.1));
            }
            tick();
        }
    });
    let n = bytes.load(Ordering::Relaxed);
    w.update(|s| s.data_used += n);
    if n == 0 && !w.cancelled() {
        return Err(ApiError::new(
            "O servidor de teste não respondeu durante a medição. Tente de novo em alguns minutos.",
        ));
    }
    Ok(measured.filter(|v| *v > 0.0))
}

fn download(c: &Client, buf: &mut [u8], mut count: impl FnMut(usize) -> bool) -> bool {
    let Ok(mut r) = c.request("GET", "/__down?bytes=25000000", "", &[]) else { return false };
    if r.status >= 400 {
        return false;
    }
    loop {
        match r.read(buf) {
            Ok(0) => return true,
            Ok(n) if count(n) => {}
            Ok(_) => return true,
            Err(_) => return false,
        }
    }
}

/// Mesma escala dos testes públicos de bufferbloat: aumento da latência mediana sob carga.
fn grade(idle: &Stats, down: &Stats, up: &Stats) -> Option<Grade> {
    let base = idle.median?;
    let inc = |s: &Stats| Some((s.median? - base).max(0.0));
    let (d, u) = (inc(down)?, inc(up)?);
    let g = match d.max(u) {
        v if v < 5.0 => "A+",
        v if v < 30.0 => "A",
        v if v < 60.0 => "B",
        v if v < 200.0 => "C",
        v if v < 400.0 => "D",
        _ => "F",
    };
    Some(Grade { grade: g, down: d, up: u })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nota_pelo_pior_sentido() {
        let s = |m| Stats { median: Some(m), ..Default::default() };
        let g = |d, u| grade(&s(10.0), &s(d), &s(u)).unwrap().grade;
        assert_eq!(g(12.0, 13.0), "A+");
        assert_eq!(g(12.0, 45.0), "B");
        assert_eq!(g(300.0, 10.0), "D");
        assert_eq!(g(500.0, 10.0), "F");
        assert_eq!(g(5.0, 8.0), "A+");
        assert!(grade(&Stats::default(), &s(1.0), &s(1.0)).is_none());
    }
}
