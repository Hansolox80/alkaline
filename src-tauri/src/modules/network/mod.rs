//! Network: lag source, bufferbloat, usage by program, continuous ping and connected devices.

mod bloat;
mod lag;
mod lan;
mod ping;

pub use bloat::{bloat_start, bloat_status, bloat_stop};
pub use lag::{lag_start, lag_status, lag_stop};
pub use lan::{scan_start, scan_status, scan_stop};
pub use ping::ping_status;

use crate::core::ip::{self, Adapter};
use crate::core::{Ctx, Res};
use serde::Serialize;
use std::sync::Arc;

#[derive(Serialize)]
pub struct Info {
    adapter: Option<Adapter>,
}

/// Adapter in use, to give context to all the network screens.
pub fn info(_: &Arc<Ctx>, _: ()) -> Res<Info> {
    Ok(Info { adapter: ip::default_adapter() })
}

pub fn stop() {
    ping::stop();
}

/// Summary of a sequence of pings.
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub sent: u32,
    pub lost: u32,
    pub loss_pct: f64,
    pub avg: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// Typical response. Each lost packet counts as the slowest one, otherwise losing the worst answers would improve
    /// the result; `None` if most were lost.
    pub median: Option<f64>,
    pub p95: Option<f64>,
    /// Average of the difference between consecutive answers.
    pub jitter: Option<f64>,
}

impl Stats {
    pub fn of(v: &[Option<f64>]) -> Self {
        let ok: Vec<f64> = v.iter().flatten().copied().collect();
        let mut sorted = ok.clone();
        sorted.sort_by(f64::total_cmp);
        let at = |q: f64| sorted.get(((sorted.len().max(1) - 1) as f64 * q).round() as usize).copied();
        let lost = (v.len() - ok.len()) as u32;
        Self {
            sent: v.len() as u32,
            lost,
            loss_pct: if v.is_empty() { 0.0 } else { lost as f64 / v.len() as f64 * 100.0 },
            avg: (!ok.is_empty()).then(|| ok.iter().sum::<f64>() / ok.len() as f64),
            min: sorted.first().copied(),
            max: sorted.last().copied(),
            median: sorted.get(v.len() / 2).copied(),
            p95: at(0.95),
            jitter: (ok.len() > 1)
                .then(|| ok.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / (ok.len() - 1) as f64),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_of_the_pings() {
        let s = Stats::of(&[Some(10.0), Some(14.0), None, Some(12.0)]);
        assert_eq!((s.sent, s.lost, s.loss_pct), (4, 1, 25.0));
        assert_eq!(
            (s.avg, s.min, s.max, s.median, s.jitter),
            (Some(12.0), Some(10.0), Some(14.0), Some(14.0), Some(3.0))
        );
        assert_eq!(Stats::of(&[Some(10.0), None, None]).median, None);
        let e = Stats::of(&[None, None]);
        assert_eq!((e.avg, e.loss_pct, e.jitter), (None, 100.0, None));
        assert_eq!(Stats::of(&[]).loss_pct, 0.0);
    }
}
