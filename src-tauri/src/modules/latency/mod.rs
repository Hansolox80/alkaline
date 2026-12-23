//! Detector de latência DPC: mede quanto tempo os drivers seguram a CPU.
//!
//! Com Admin, os eventos do kernel dão a duração exata de cada DPC e interrupção, por driver. Sem Admin,
//! uma thread de prioridade máxima mede o atraso real para acordar, que é o efeito percebido em áudio e jogos.

mod hints;

use crate::core::etw::{Event, Session};
use crate::core::kmods::Modules;
use crate::core::lease::Leased;
use crate::core::win::{file_info, now_ms, qpc, qpc_freq, Handle};
use crate::core::{Ctx, Res};
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::GUID;
use windows::Win32::System::Diagnostics::Etw::{EVENT_TRACE_FLAG, EVENT_TRACE_FLAG_DPC, EVENT_TRACE_FLAG_INTERRUPT};
use windows::Win32::System::Threading::*;

const PERF_INFO: GUID = GUID::from_u128(0xce1dbfb4_137e_4da6_87b0_3f59aa102cbc);
const BUCKET: Duration = Duration::from_millis(500);
const KEEP: usize = 240;

#[derive(Clone, Copy, Default)]
struct Stat {
    count: u64,
    total_us: f64,
    max_us: f64,
}

impl Stat {
    fn add(&mut self, us: f64) {
        self.count += 1;
        self.total_us += us;
        self.max_us = self.max_us.max(us);
    }
}

#[derive(Clone, Copy, Default)]
struct Peak {
    dpc: f64,
    isr: f64,
    wake: f64,
}

#[derive(Default)]
struct Acc {
    started_ms: u64,
    /// Por endereço da rotina; o nome do driver é resolvido só na consulta.
    dpc: HashMap<u64, Stat>,
    isr: HashMap<u64, Stat>,
    now: Peak,
    max: Peak,
    over_1ms: u64,
    series: VecDeque<(u64, Peak)>,
}

impl Acc {
    fn event(&mut self, isr: bool, routine: u64, us: f64) {
        let (map, now, max) = if isr {
            (&mut self.isr, &mut self.now.isr, &mut self.max.isr)
        } else {
            (&mut self.dpc, &mut self.now.dpc, &mut self.max.dpc)
        };
        map.entry(routine).or_default().add(us);
        *now = now.max(us);
        *max = max.max(us);
        self.over_1ms += (us >= 1000.0) as u64;
    }
}

struct Live {
    acc: Arc<Mutex<Acc>>,
    stop: Arc<AtomicBool>,
    etw: Option<Session>,
    modules: Modules,
}

impl Live {
    fn start() -> Res<Self> {
        let acc = Arc::new(Mutex::new(Acc { started_ms: now_ms(), ..Default::default() }));
        let sink = acc.clone();
        let us = 1e6 / qpc_freq() as f64;
        let flags = EVENT_TRACE_FLAG(EVENT_TRACE_FLAG_DPC.0 | EVENT_TRACE_FLAG_INTERRUPT.0);
        let etw = Session::kernel("dpc", flags, move |e| {
            if let Some((isr, routine, t)) = decode(e, us) {
                sink.lock().event(isr, routine, t);
            }
        });
        let etw = match etw {
            Ok(s) => Some(s),
            Err(e) if e.code == "requires_admin" => None,
            Err(e) => return Err(e),
        };
        let modules = if etw.is_some() { Modules::load() } else { Modules::from_list(vec![]) };
        let stop = Arc::new(AtomicBool::new(false));
        let (a, s) = (acc.clone(), stop.clone());
        std::thread::Builder::new().name("latencia".into()).spawn(move || probe(&a, &s))?;
        Ok(Self { acc, stop, etw, modules })
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// `(é interrupção, endereço da rotina, duração em µs)`
fn decode(e: &Event, us_per_tick: f64) -> Option<(bool, u64, f64)> {
    if e.provider != PERF_INFO {
        return None;
    }
    let isr = match e.opcode {
        66 | 68 | 69 => false,
        67 => true,
        _ => return None,
    };
    let ticks = e.qpc - e.read::<i64>(0)?;
    // Descarta relógio inconsistente em vez de mostrar um pico falso.
    if !(0..=10_000_000).contains(&ticks) {
        return None;
    }
    Some((isr, e.read::<u64>(8)?, ticks as f64 * us_per_tick))
}

/// Pede para acordar a cada 1 ms e mede o atraso. Também fecha os intervalos do gráfico.
fn probe(acc: &Mutex<Acc>, stop: &AtomicBool) {
    let us = 1e6 / qpc_freq() as f64;
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let timer = CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)
            .or_else(|_| CreateWaitableTimerExW(None, None, 0, TIMER_ALL_ACCESS.0));
        let Ok(timer) = timer.map(Handle) else { return };
        let mut bucket = Instant::now();
        let mut peak = 0f64;
        while !stop.load(Ordering::Relaxed) {
            let due = -10_000i64;
            let t0 = qpc();
            if SetWaitableTimer(timer.raw(), &due, 0, None, None, false).is_err() {
                return;
            }
            WaitForSingleObject(timer.raw(), 100);
            peak = peak.max((qpc() - t0) as f64 * us - 1000.0);
            if bucket.elapsed() >= BUCKET {
                bucket = Instant::now();
                let mut a = acc.lock();
                a.now.wake = peak;
                a.max.wake = a.max.wake.max(peak);
                let p = std::mem::take(&mut a.now);
                a.series.push_back((now_ms(), p));
                if a.series.len() > KEEP {
                    a.series.pop_front();
                }
                peak = 0.0;
            }
        }
    }
}

static LIVE: Leased<Live> = Leased::new(Duration::from_secs(5));

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Driver {
    name: String,
    description: Option<String>,
    company: Option<String>,
    count: u64,
    max_us: f64,
    avg_us: f64,
    total_ms: f64,
    /// O que fazer quando este driver é o vilão.
    hint: Option<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Series {
    ts: Vec<u64>,
    /// Vazias sem Admin.
    dpc: Vec<f64>,
    isr: Vec<f64>,
    wake: Vec<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Há eventos do kernel (modo completo) ou só a medição de atraso.
    detailed: bool,
    elapsed_ms: u64,
    max_dpc_us: Option<f64>,
    max_isr_us: Option<f64>,
    max_wake_us: f64,
    over1ms: Option<u64>,
    dpc_pct: f64,
    isr_pct: f64,
    level: Level,
    series: Series,
    drivers: Vec<Driver>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Measuring,
    Great,
    Good,
    Warn,
    Bad,
}

const SETTLE_MS: u64 = 20_000;

/// Limites usuais para áudio em tempo real: buffers de 2 a 5 ms toleram rotinas de até cerca de 1 ms.
fn classify(elapsed_ms: u64, dpc: Option<f64>, wake: f64) -> Level {
    let (v, [great, good, warn]) = match dpc {
        Some(d) => (d, [500.0, 1000.0, 2000.0]),
        None => (wake, [1000.0, 2000.0, 4000.0]),
    };
    match v {
        // Um problema aparece na hora; para dizer que está tudo bem é preciso observar um pouco.
        v if v < good && elapsed_ms < SETTLE_MS => Level::Measuring,
        v if v < great => Level::Great,
        v if v < good => Level::Good,
        v if v < warn => Level::Warn,
        _ => Level::Bad,
    }
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let live = LIVE.get(Live::start)?;
    let s = ctx.hub.latest();
    let detailed = live.etw.is_some();
    let (elapsed_ms, max, over, series, stats) = {
        let a = live.acc.lock();
        let series: Vec<_> = a.series.iter().copied().collect();
        let stats: Vec<(u64, Stat)> = a.dpc.iter().chain(&a.isr).map(|(k, v)| (*k, *v)).collect();
        (now_ms().saturating_sub(a.started_ms), a.max, a.over_1ms, series, stats)
    };
    let col = |f: fn(&Peak) -> f64| series.iter().map(|(_, p)| f(p)).collect::<Vec<_>>();
    let worst = max.dpc.max(max.isr);
    Ok(Status {
        detailed,
        elapsed_ms,
        max_dpc_us: detailed.then_some(max.dpc),
        max_isr_us: detailed.then_some(max.isr),
        max_wake_us: max.wake,
        over1ms: detailed.then_some(over),
        dpc_pct: s.cpu.dpc as f64,
        isr_pct: s.cpu.isr as f64,
        level: classify(elapsed_ms, detailed.then_some(worst), max.wake),
        series: Series {
            ts: series.iter().map(|(t, _)| *t).collect(),
            dpc: if detailed { col(|p| p.dpc) } else { vec![] },
            isr: if detailed { col(|p| p.isr) } else { vec![] },
            wake: col(|p| p.wake),
        },
        drivers: by_driver(&live.modules, stats),
    })
}

fn by_driver(mods: &Modules, stats: Vec<(u64, Stat)>) -> Vec<Driver> {
    let mut by: HashMap<(String, String), Stat> = HashMap::new();
    for (addr, s) in stats {
        let key = mods
            .find(addr)
            .map(|m| (m.name.clone(), m.path.clone()))
            .unwrap_or_else(|| ("Desconhecido".into(), String::new()));
        let e = by.entry(key).or_default();
        e.count += s.count;
        e.total_us += s.total_us;
        e.max_us = e.max_us.max(s.max_us);
    }
    let mut v: Vec<Driver> = by
        .into_iter()
        .map(|((name, path), s)| {
            let info = if path.is_empty() { Default::default() } else { describe(&path) };
            Driver {
                hint: hints::hint(&name),
                description: info.description,
                company: info.company,
                count: s.count,
                max_us: s.max_us,
                avg_us: s.total_us / s.count.max(1) as f64,
                total_ms: s.total_us / 1000.0,
                name,
            }
        })
        .collect();
    v.sort_by(|a, b| b.max_us.total_cmp(&a.max_us));
    v.truncate(30);
    v
}

/// A leitura da versão do arquivo é lenta e não muda durante a execução.
fn describe(path: &str) -> crate::core::win::FileInfo {
    static CACHE: Mutex<Option<HashMap<String, crate::core::win::FileInfo>>> = Mutex::new(None);
    let mut c = CACHE.lock();
    c.get_or_insert_with(HashMap::new).entry(path.to_string()).or_insert_with(|| file_info(path)).clone()
}

/// Zera os acumulados sem interromper a sessão.
pub fn reset(_: &Arc<Ctx>, _: ()) -> Res<()> {
    if let Some(l) = LIVE.peek() {
        *l.acc.lock() = Acc { started_ms: now_ms(), ..Default::default() };
    }
    Ok(())
}

pub fn stop() {
    LIVE.release();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::kmods::Module;

    fn ev(opcode: u8, qpc: i64, data: &[u8]) -> Event<'_> {
        Event { provider: PERF_INFO, id: 0, opcode, pid: 0, qpc, cpu: 0, is_32bit: false, data }
    }

    #[test]
    fn decodifica_dpc_e_isr() {
        let mut d = 1000i64.to_le_bytes().to_vec();
        d.extend(0xFFFF_F800_1234_0000u64.to_le_bytes());
        // 10 MHz: 5000 ciclos = 500 µs
        assert_eq!(decode(&ev(68, 6000, &d), 0.1), Some((false, 0xFFFF_F800_1234_0000, 500.0)));
        assert!(decode(&ev(67, 6000, &d), 0.1).unwrap().0);
        assert_eq!(decode(&ev(50, 6000, &d), 0.1), None);
        assert_eq!(decode(&ev(68, 10, &d), 0.1), None);
        assert_eq!(decode(&ev(68, 6000, &d[..10]), 0.1), None);
    }

    #[test]
    fn agrupa_por_driver_e_ordena_pelo_pior() {
        let m = |base, name: &str| Module { base, name: name.into(), path: String::new() };
        let mods = Modules::from_list(vec![m(0x1000, "ndis.sys"), m(0x9000, "nvlddmkm.sys")]);
        let s = |count, total_us, max_us| Stat { count, total_us, max_us };
        let d = by_driver(
            &mods,
            vec![(0x1010, s(10, 100.0, 30.0)), (0x1020, s(10, 300.0, 80.0)), (0x9001, s(1, 900.0, 900.0))],
        );
        assert_eq!((d[0].name.as_str(), d[0].max_us), ("nvlddmkm.sys", 900.0));
        assert_eq!((d[1].count, d[1].max_us, d[1].avg_us), (20, 80.0, 20.0));
        assert!(d[0].hint.is_some());
    }

    #[test]
    fn classifica() {
        assert_eq!(classify(1000, Some(9.0), 0.0), Level::Measuring);
        assert_eq!(classify(6000, Some(120.0), 0.0), Level::Measuring);
        assert_eq!(classify(26_000, Some(120.0), 9e9), Level::Great);
        assert_eq!(classify(6000, Some(1500.0), 0.0), Level::Warn);
        assert_eq!(classify(26_000, None, 900.0), Level::Great);
        assert_eq!(classify(6000, None, 9000.0), Level::Bad);
    }

    #[test]
    fn mede_sem_admin_e_para_ao_soltar() {
        let l = Live::start().unwrap();
        std::thread::sleep(Duration::from_millis(1300));
        assert!(!l.acc.lock().series.is_empty());
        let stop = l.stop.clone();
        drop(l);
        assert!(stop.load(Ordering::Relaxed));
    }
}
