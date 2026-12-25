//! What the local answers cost in electricity, against the price of the online services.

use super::server;
use super::settings::{self, Price, Prices, Totals};
use crate::core::{Ctx, Res};
use serde::Serialize;
use std::sync::Arc;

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
    /// Everything that the managed server has already done, including now.
    pub totals: Totals,
    /// Price of the kWh in the settings.
    pub kwh_price: f64,
    /// Electricity spent above the PC at rest. `null` = this PC doesn't measure the draw.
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
    Ok(compute(t, ctx.config().kwh_price, &settings::prices(ctx, &s)))
}

fn compute(t: Totals, kwh_price: f64, p: &Prices) -> Savings {
    let known = t.measured > 0 && t.wh > 0.0;
    let per_token = known.then(|| t.wh / 1000.0 / t.measured as f64);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Currency;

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
        let s = compute(t, 0.9, &settings::starting_prices(Currency::Usd));
        // 0.5 kWh for the million that was measured: 1 kWh for the two.
        assert!((s.kwh.unwrap() - 1.0).abs() < 1e-9 && (s.cost.unwrap() - 0.9).abs() < 1e-9);
        assert!((s.per_million.unwrap() - 0.45).abs() < 1e-9 && (s.measured - 50.0).abs() < 1e-9);
        // 1 million × 2 + 2 million × 10
        assert!((s.cloud[1].cost - 22.0).abs() < 1e-9 && (s.cloud[1].saved.unwrap() - 21.1).abs() < 1e-9);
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
        let s = compute(t, 0.9, &settings::starting_prices(Currency::Brl));
        assert_eq!((s.cost, s.kwh, s.per_million), (None, None, None));
        assert!(s.cloud.iter().all(|c| c.saved.is_none() && c.cost > 0.0));
    }
}
