//! Throttling X-ray: when and why the CPU and the GPU reduced their clock.

use crate::core::cpuinfo;
use crate::core::providers::{HardwareSensorProvider, Limit, ProviderState};
use crate::core::sys::power;
use crate::core::telemetry::Snapshot;
use crate::core::{Ctx, Res, SensorValue};
use crate::i18n::msg;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};

const WINDOW_MS: u64 = 15 * 60_000;
/// An interval longer than this between samples is a pause (sleep), not continuous limiting. The slowest pace is 10 s.
const MAX_STEP_MS: u64 = 25_000;
const LIMITS: [Limit; 6] =
    [Limit::Thermal, Limit::Power, Limit::Current, Limit::Vrm, Limit::Reliability, Limit::Policy];

#[derive(Clone, Copy, Default, Debug)]
struct Side {
    mask: u8,
    temp: Option<f32>,
    clock: Option<f32>,
    power: Option<f32>,
    /// Clock below base under high load: a hint of limiting when the reason can't be read.
    below_base: bool,
}

#[derive(Clone, Copy, Default, Debug)]
struct Sample {
    ts: u64,
    cpu: Side,
    gpu: Side,
}

static RING: Mutex<VecDeque<Sample>> = Mutex::new(VecDeque::new());

fn mask(l: &[Limit]) -> u8 {
    l.iter().fold(0, |m, x| m | 1 << LIMITS.iter().position(|y| y == x).unwrap_or(5))
}

fn base_mhz() -> Option<f64> {
    static B: OnceLock<Option<f64>> = OnceLock::new();
    *B.get_or_init(|| cpuinfo::base_mhz().map(f64::from))
}

fn sample(s: &Snapshot) -> Sample {
    let f = |v: &SensorValue| v.get().map(|x| x as f32);
    let c = &s.cpu;
    let below = c.load.get().is_some_and(|l| l >= 70.0) && c.pace.is_some_and(|p| p < 97.0);
    let cpu = Side {
        mask: mask(&c.limits),
        temp: f(&c.temp),
        clock: f(&c.clock_mhz),
        power: f(&c.power_w),
        below_base: below,
    };
    let gpu = s.gpu().map_or_else(Side::default, |g| Side {
        mask: mask(&g.limits),
        temp: f(&g.temp),
        clock: f(&g.core_mhz),
        power: f(&g.power_w),
        below_base: false,
    });
    Sample { ts: s.ts, cpu, gpu }
}

pub fn start(ctx: &Arc<Ctx>) {
    ctx.hub.subscribe(|s| {
        let x = sample(s);
        keep(&mut RING.lock(), x);
    });
}

fn keep(r: &mut VecDeque<Sample>, x: Sample) {
    // The clock of Windows was set back: the times of before don't fit any more.
    if r.back().is_some_and(|last| last.ts > x.ts) {
        r.clear();
    }
    while r.front().is_some_and(|f| f.ts + WINDOW_MS < x.ts) {
        r.pop_front();
    }
    r.push_back(x);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reason {
    pub limit: Limit,
    pub active: bool,
    /// Time limited in the last 15 minutes.
    pub seconds: f64,
}

/// Continuous stretch of limiting, for the timeline.
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Span {
    limit: Limit,
    from: u64,
    to: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub name: String,
    /// The hardware reports the reasons. When false, `why` explains what is missing.
    pub known: bool,
    pub why: Option<SensorValue>,
    pub reasons: Vec<Reason>,
    pub spans: Vec<Span>,
    /// Seconds with the clock below base under high load (CPU only).
    pub below_base_seconds: f64,
    pub base_mhz: Option<f64>,
    pub temp: SensorValue,
    pub clock: SensorValue,
    pub load: SensorValue,
    pub power: SensorValue,
    pub power_limit: SensorValue,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Series {
    ts: Vec<u64>,
    cpu_clock: Vec<Option<f32>>,
    gpu_clock: Vec<Option<f32>>,
    cpu_temp: Vec<Option<f32>>,
    gpu_temp: Vec<Option<f32>>,
    cpu_power: Vec<Option<f32>>,
    gpu_power: Vec<Option<f32>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub cpu: Part,
    pub gpu: Option<Part>,
    /// Maximum processor state in the power plan, when it's below 100%.
    pub plan_cap: Option<u32>,
    pub series: Series,
}

fn plan_cap(on_ac: Option<bool>) -> Option<u32> {
    let (ac, dc) = power::cpu_cap(&power::active().ok()?)?;
    Some(if on_ac == Some(false) { dc } else { ac }).filter(|v| (1..100).contains(v))
}

fn analyze(r: &VecDeque<Sample>, side: fn(&Sample) -> &Side) -> (Vec<Reason>, Vec<Span>, f64) {
    let mut seconds = [0f64; 6];
    let mut spans: Vec<Span> = vec![];
    let mut open: [Option<usize>; 6] = [None; 6];
    let mut below = 0.0;
    let mut prev: Option<u64> = None;
    for x in r {
        let s = side(x);
        let step = prev.map_or(0, |p| x.ts.saturating_sub(p));
        let continuous = step <= MAX_STEP_MS;
        let dt = if continuous { step as f64 / 1000.0 } else { 0.0 };
        for (i, l) in LIMITS.into_iter().enumerate() {
            if s.mask & (1 << i) == 0 {
                open[i] = None;
                continue;
            }
            seconds[i] += dt;
            match open[i].filter(|_| continuous) {
                Some(k) => spans[k].to = x.ts,
                None => {
                    spans.push(Span { limit: l, from: x.ts, to: x.ts });
                    open[i] = Some(spans.len() - 1);
                }
            }
        }
        below += if s.below_base { dt } else { 0.0 };
        prev = Some(x.ts);
    }
    let now = r.back().map_or(0, |x| side(x).mask);
    let reasons = LIMITS
        .into_iter()
        .enumerate()
        .map(|(i, limit)| Reason { limit, active: now & (1 << i) != 0, seconds: seconds[i] })
        .collect();
    (reasons, spans, below)
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let s = ctx.hub.latest();
    let r = RING.lock();
    let part = |name: String, side: fn(&Sample) -> &Side| {
        let (reasons, spans, below) = analyze(&r, side);
        Part {
            name,
            known: false,
            why: None,
            reasons,
            spans,
            below_base_seconds: below,
            base_mhz: None,
            temp: SensorValue::Unsupported,
            clock: SensorValue::Unsupported,
            load: SensorValue::Unsupported,
            power: SensorValue::Unsupported,
            power_limit: SensorValue::Unsupported,
        }
    };
    let c = &s.cpu;
    let cpu = Part {
        known: c.limits_known,
        why: (!c.limits_known).then(|| cpu_why(&ctx.hub.sidecar.lock().status().state)),
        base_mhz: base_mhz(),
        temp: c.temp.clone(),
        clock: c.clock_mhz.clone(),
        load: c.load.clone(),
        power: c.power_w.clone(),
        ..part(c.name.clone(), |x| &x.cpu)
    };
    let gpu = s.gpu().map(|g| Part {
        known: g.limits_known,
        why: (!g.limits_known).then(|| {
            if g.asleep {
                SensorValue::unavailable(msg::throttling_idle())
            } else {
                SensorValue::Unsupported
            }
        }),
        temp: g.temp.clone(),
        clock: g.core_mhz.clone(),
        load: g.load.clone(),
        power: g.power_w.clone(),
        power_limit: g.power_limit_w.clone(),
        ..part(g.name.clone(), |x| &x.gpu)
    });
    let col = |f: fn(&Sample) -> Option<f32>| r.iter().map(f).collect();
    Ok(Status {
        cpu,
        gpu,
        plan_cap: plan_cap(s.on_ac),
        series: Series {
            ts: r.iter().map(|x| x.ts).collect(),
            cpu_clock: col(|x| x.cpu.clock),
            gpu_clock: col(|x| x.gpu.clock),
            cpu_temp: col(|x| x.cpu.temp),
            gpu_temp: col(|x| x.gpu.temp),
            cpu_power: col(|x| x.cpu.power),
            gpu_power: col(|x| x.gpu.power),
        },
    })
}

fn cpu_why(s: &ProviderState) -> SensorValue {
    match s {
        ProviderState::RequiresAdmin => SensorValue::RequiresAdmin,
        ProviderState::MissingComponent => SensorValue::unavailable(msg::throttling_pawnio()),
        _ => SensorValue::unavailable(msg::throttling_unknown()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(ts: u64, cpu: &[Limit]) -> Sample {
        Sample { ts, cpu: Side { mask: mask(cpu), ..Default::default() }, ..Default::default() }
    }

    #[test]
    fn adds_up_time_and_joins_stretches() {
        let r = VecDeque::from([
            s(0, &[]),
            s(1000, &[Limit::Thermal]),
            s(2000, &[Limit::Thermal, Limit::Power]),
            s(3000, &[Limit::Thermal]),
            s(4000, &[]),
            s(5000, &[Limit::Thermal]),
        ]);
        let (reasons, spans, _) = analyze(&r, |x| &x.cpu);
        assert_eq!(reasons[0].seconds, 4.0);
        assert!(reasons[0].active && !reasons[1].active);
        let t: Vec<_> = spans.iter().filter(|x| x.limit == Limit::Thermal).map(|x| (x.from, x.to)).collect();
        assert_eq!(t, vec![(1000, 3000), (5000, 5000)]);
    }

    #[test]
    fn keeps_fifteen_minutes_of_one_clock() {
        let mut r = VecDeque::new();
        for ts in [1000, 2000, 2000 + WINDOW_MS] {
            keep(&mut r, s(ts, &[]));
        }
        assert_eq!(r.iter().map(|x| x.ts).collect::<Vec<_>>(), [2000, 2000 + WINDOW_MS]);
        keep(&mut r, s(500, &[]));
        assert_eq!(r.iter().map(|x| x.ts).collect::<Vec<_>>(), [500], "the clock of Windows was set back");
    }

    #[test]
    fn the_slowest_pace_of_the_readings_counts_whole() {
        // The settings go up to 10 s between readings, and each one takes a little more.
        let r = (0..=6).map(|i| s(i * 10_050, &[Limit::Thermal])).collect();
        let (reasons, spans, _) = analyze(&r, |x| &x.cpu);
        assert_eq!((reasons[0].seconds, spans.len()), (60.3, 1));
    }

    #[test]
    fn sleep_does_not_count_as_limiting() {
        let r = VecDeque::from([s(0, &[Limit::Power]), s(600_000, &[Limit::Power])]);
        let (reasons, spans, _) = analyze(&r, |x| &x.cpu);
        assert_eq!(reasons[1].seconds, 0.0);
        assert_eq!(spans.len(), 2);
    }

    #[test]
    fn detects_a_clock_below_base() {
        let mut x = Snapshot::default();
        x.cpu.load = SensorValue::of(95.0);
        x.cpu.pace = Some(78.0);
        assert!(sample(&x).cpu.below_base);
        x.cpu.load = SensorValue::of(20.0);
        assert!(!sample(&x).cpu.below_base);
        // The small cores of a hybrid CPU bring the average clock down without anything being wrong: what counts is the pace of
        // each core compared with its own base clock.
        (x.cpu.load, x.cpu.clock_avg_mhz) = (SensorValue::of(95.0), SensorValue::of(1100.0));
        x.cpu.pace = Some(121.0);
        assert!(!sample(&x).cpu.below_base);
        x.cpu.pace = None;
        assert!(!sample(&x).cpu.below_base, "nothing is said without a reading");
    }
}
