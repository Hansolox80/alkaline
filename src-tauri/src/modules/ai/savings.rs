//! What the local answers cost in electricity, against the price of the online services.

use super::runs::Missing;
use super::server::{self, Session};
use super::settings::{self, Price, Prices, Totals};
use super::talk::Stats;
use crate::core::config::Config;
use crate::core::{Ctx, Res};
use parking_lot::Mutex;
use serde::Serialize;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cloud {
    /// small, medium or large
    pub tier: &'static str,
    pub price: Price,
    /// What the same tokens would cost there.
    pub cost: f64,
    /// Difference to the electricity. Negative = the online service would be cheaper.
    pub saved: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Savings {
    /// Everything that the managed server has already done, including now, and what the person asked to the other programs.
    pub totals: Totals,
    /// Price of the kWh in the settings.
    pub kwh_price: f64,
    /// Electricity spent above the PC at rest, with what the power supply loses. `null` = this PC doesn't measure the draw.
    pub cost: Option<f64>,
    pub kwh: Option<f64>,
    /// Electricity for one million tokens written, with what was measured.
    pub per_million: Option<f64>,
    /// Part of the tokens written while the draw was being measured, in %.
    pub measured: f64,
    pub cloud: Vec<Cloud>,
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Savings> {
    let s = settings::read(ctx);
    let mut t = s.totals;
    // What is still only in the memory of the server.
    server::unsaved().add_to(&mut t);
    Ok(compute(t, &ctx.config(), &settings::prices(ctx, &s)))
}

fn compute(t: Totals, cfg: &Config, p: &Prices) -> Savings {
    let kwh_price = cfg.kwh_price;
    let known = t.measured > 0 && t.wh > 0.0;
    // The watts are read after the power supply, and the bill is of what leaves the wall.
    let per_token = known.then(|| cfg.at_wall(t.wh) / 1000.0 / t.measured as f64);
    // Tokens written without a measurement cost about the same as the measured ones.
    let kwh = per_token.map(|k| k * t.tokens as f64);
    let cost = kwh.map(|k| k * kwh_price);
    let tier = |tier: &'static str, price: Price| {
        let there = (t.prompt as f64 * price.input + t.tokens as f64 * price.output) / 1e6;
        Cloud { tier, price, cost: there, saved: cost.map(|c| there - c) }
    };
    Savings {
        kwh_price,
        kwh,
        cost,
        per_million: per_token.map(|k| k * 1e6 * kwh_price),
        measured: if t.tokens > 0 { t.measured as f64 / t.tokens as f64 * 100.0 } else { 0.0 },
        cloud: vec![tier("small", p.small), tier("medium", p.medium), tier("large", p.large)],
        totals: t,
    }
}

// ---------------------------------------------------------------- answers of the other programs

/// Draw of the PC, the sensors that measured it and the parts without one.
type Draw = (f64, &'static str, Missing);

/// What an answer spent above the PC at rest, in watt-hours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spent {
    wh: f64,
    missing: Missing,
}

/// The draw at rest, and when it was seen.
#[derive(Clone, Copy)]
struct Rest {
    watts: f64,
    source: &'static str,
    seen: Instant,
}

static REST: Mutex<Option<Rest>> = Mutex::new(None);

impl Rest {
    /// Right after an answer, the draw hasn't come down yet: the lower one of the last minutes still counts.
    fn now(before: Option<Self>, (watts, source, _): Draw, seen: Instant) -> Self {
        let recent = before.filter(|b| b.source == source && seen - b.seen < Duration::from_secs(600));
        recent.filter(|b| b.watts <= watts).unwrap_or(Self { watts, source, seen })
    }
}

/// Time between two readings of the draw, in hours. `None` = the PC slept in between, and nobody was answering then.
pub fn hours(took: Duration) -> Option<f64> {
    (took < Duration::from_secs(30)).then_some(took.as_secs_f64() / 3600.0)
}

/// Does the work while another thread adds up the draw. `None` = without a sensor.
fn follow<T>(
    rest: Option<Rest>,
    every: Duration,
    read: impl Fn() -> Option<Draw> + Sync,
    work: impl FnOnce() -> T,
) -> (T, Option<Spent>) {
    let Some(rest) = rest else { return (work(), None) };
    std::thread::scope(|s| {
        let (alive, end) = mpsc::channel::<()>();
        let eyes = s.spawn(|| {
            let end = end;
            let (mut spent, mut last) = (None, Instant::now());
            loop {
                let over = end.recv_timeout(every) != Err(mpsc::RecvTimeoutError::Timeout);
                let hours = hours(last.elapsed());
                last = Instant::now();
                if let Some(((w, _, missing), hours)) = read().filter(|d| d.1 == rest.source).zip(hours) {
                    let s: &mut Spent = spent.get_or_insert(Spent { wh: 0.0, missing });
                    s.wh += (w - rest.watts).max(0.0) * hours;
                    s.missing = s.missing.or(missing);
                }
                if over {
                    return spent;
                }
            }
        });
        let done = work();
        drop(alive);
        (done, eyes.join().ok().flatten())
    })
}

/// Asks something to a program of this PC, and measures what the answer spends.
pub fn measured<T>(ctx: &Ctx, work: impl FnOnce() -> T) -> (T, Option<Spent>) {
    let read = || {
        let p = &ctx.hub.latest().power;
        p.measured_w.get().map(|w| (w, p.source, Missing::of(p)))
    };
    let rest = read().map(|now| {
        let mut kept = REST.lock();
        let rest = Rest::now(*kept, now, Instant::now());
        *kept = Some(rest);
        rest
    });
    follow(rest, Duration::from_secs(1), read, work)
}

/// The managed server counts by itself. The answers of the others enter here.
pub fn count(ctx: &Ctx, s: &Stats, spent: Option<Spent>) {
    let tokens = u64::from(s.tokens.unwrap_or(0));
    if tokens == 0 {
        return;
    }
    let prompt = u64::from(s.prompt.unwrap_or(0).saturating_sub(s.cached));
    let seconds = |n: u64, speed: Option<f64>| speed.filter(|v| *v > 0.0).map_or(0.0, |v| n as f64 / v);
    let done = Session {
        prompt,
        tokens,
        seconds: seconds(tokens, s.speed) + seconds(prompt, s.reading),
        wh: spent.map_or(0.0, |x| x.wh),
        measured: if spent.is_some() { tokens } else { 0 },
        missing: spent.map(|x| x.missing).unwrap_or_default(),
    };
    let _ = settings::update(ctx, |x| done.add_to(&mut x.totals));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Currency;

    #[test]
    fn an_answer_spends_what_goes_above_the_rest() {
        let draw = Mutex::new((50.0, "components", Missing::default()));
        let read = || Some(*draw.lock());
        let rest = Some(Rest::now(None, read().unwrap(), Instant::now()));
        let every = Duration::from_millis(20);
        let (r, spent) = follow(rest, every, read, || {
            *draw.lock() = (150.0, "components", Missing { gpu: true, cpu: false });
            std::thread::sleep(Duration::from_millis(300));
            7
        });
        // 100 W for 0.3 s.
        let spent = spent.unwrap();
        assert!(r == 7 && (0.007..0.02).contains(&spent.wh) && spent.missing.gpu, "{spent:?}");
        // Without a sensor there's nothing to invent, and two sensors can't be compared.
        assert_eq!(follow(None, every, read, || 1), (1, None));
        *draw.lock() = (15.0, "battery", Missing::default());
        assert_eq!(follow(rest, every, read, || 1), (1, None));
    }

    /// With the lid closed in the middle of an answer, the next reading is of the next morning.
    #[test]
    fn a_night_asleep_is_not_on_the_bill_of_the_answer() {
        assert_eq!(hours(Duration::from_secs(9)), Some(0.0025));
        assert_eq!(hours(Duration::from_secs(8 * 3600)), None);
    }

    #[test]
    fn right_after_an_answer_the_draw_is_not_the_one_of_the_rest() {
        let t = Instant::now();
        let at = |before, w, source, seconds| {
            Rest::now(before, (w, source, Missing::default()), t + Duration::from_secs(seconds))
        };
        let calm = at(None, 50.0, "components", 0);
        assert_eq!(at(Some(calm), 120.0, "components", 5).watts, 50.0);
        assert_eq!(at(Some(calm), 40.0, "components", 5).watts, 40.0);
        assert_eq!(at(Some(calm), 120.0, "components", 700).watts, 120.0, "the PC may be doing something else now");
        assert_eq!(at(Some(calm), 20.0, "battery", 5).source, "battery");
    }

    #[test]
    fn the_answers_of_the_other_programs_count_too() {
        let _server = server::sample::alone();
        let ctx =
            crate::core::Ctx::new(crate::core::paths::Paths::at(crate::core::paths::temp_dir("ai-savings-other")));
        let s = Stats { prompt: Some(120), cached: 20, tokens: Some(50), speed: Some(25.0), ..Stats::default() };
        count(&ctx, &s, Some(Spent { wh: 0.5, missing: Missing::default() }));
        count(&ctx, &s, None);
        // Stopped before the first word.
        count(&ctx, &Stats::default(), None);
        let t = status(&ctx, ()).unwrap().totals;
        assert_eq!((t.prompt, t.tokens, t.measured, t.wh, t.seconds), (200, 100, 50, 0.5, 4.0));
        assert!(t.since > 0);
    }

    #[test]
    fn compares_the_same_tokens_on_both_sides() {
        let t = Totals {
            since: 1,
            prompt: 1_000_000,
            tokens: 2_000_000,
            wh: 500.0,
            measured: 1_000_000,
            ..Default::default()
        };
        let bill = |supply| Config { kwh_price: 0.9, psu_efficiency: supply, ..Default::default() };
        let s = compute(t, &bill(100.0), &settings::starting_prices(Currency::Usd));
        // 0.5 kWh for the million that was measured: 1 kWh for the two.
        assert!((s.kwh.unwrap() - 1.0).abs() < 1e-9 && (s.cost.unwrap() - 0.9).abs() < 1e-9);
        assert!((s.per_million.unwrap() - 0.45).abs() < 1e-9 && (s.measured - 50.0).abs() < 1e-9);
        // 1 million × 2 + 2 million × 10
        assert!((s.cloud[1].cost - 22.0).abs() < 1e-9 && (s.cloud[1].saved.unwrap() - 21.1).abs() < 1e-9);
        // A power supply that loses a fifth takes 1.25 kWh from the wall.
        let s = compute(t, &bill(80.0), &settings::starting_prices(Currency::Usd));
        assert!((s.kwh.unwrap() - 1.25).abs() < 1e-9 && (s.cost.unwrap() - 1.125).abs() < 1e-9);
    }

    #[test]
    fn counting_again_starts_from_zero_also_with_the_server_on() {
        let _server = server::sample::alone();
        let ctx = crate::core::Ctx::new(crate::core::paths::Paths::at(crate::core::paths::temp_dir("ai-savings")));
        server::sample::wrote(1000);
        assert_eq!(status(&ctx, ()).unwrap().totals.tokens, 1000);
        settings::reset_totals(&ctx, ()).unwrap();
        assert_eq!(status(&ctx, ()).unwrap().totals.tokens, 0);
        server::sample::wrote(1200);
        assert_eq!(status(&ctx, ()).unwrap().totals.tokens, 200);
        // A part without a reading counts for the whole sum.
        server::sample::without_the_card();
        assert!(status(&ctx, ()).unwrap().totals.missing.gpu);
    }

    #[test]
    fn without_a_sensor_there_is_no_cost_to_invent() {
        let t = Totals { tokens: 5000, prompt: 100, ..Default::default() };
        let s = compute(t, &Config::default(), &settings::starting_prices(Currency::Brl));
        assert_eq!((s.cost, s.kwh, s.per_million), (None, None, None));
        assert!(s.cloud.iter().all(|c| c.saved.is_none() && c.cost > 0.0));
    }
}
