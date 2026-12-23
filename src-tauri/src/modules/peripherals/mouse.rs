//! Mouse polling rate and clicks.

use serde::Serialize;
use std::collections::VecDeque;

const KEEP: usize = 16_384;
/// A longer pause than this between readings means a still mouse, not a low rate.
const IDLE_MS: f64 = 20.0;
/// People take at least some 60 ms between two clicks; less than that is the contact bouncing.
const CHATTER_MS: f64 = 45.0;
const RATES: [u32; 7] = [125, 250, 500, 1000, 2000, 4000, 8000];
const BUTTONS: [(u32, u32, &str); 5] = [
    (0x0001, 0x0002, "left"),
    (0x0004, 0x0008, "right"),
    (0x0010, 0x0020, "middle"),
    (0x0040, 0x0080, "side1"),
    (0x0100, 0x0200, "side2"),
];

#[derive(Clone, Copy, Default, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Button {
    id: &'static str,
    down: bool,
    clicks: u32,
    /// Clicks duplicated by contact bounce.
    chatter: u32,
    /// Shortest interval between releasing and pressing again, in ms.
    min_gap: Option<f64>,
    #[serde(skip)]
    last_up: Option<f64>,
}

#[derive(Default)]
pub struct Meter {
    device: isize,
    moves: VecDeque<f64>,
    total: u64,
    peak: f64,
    buttons: Option<[Button; 5]>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Rate measured now; `null` with the mouse still.
    hz: Option<f64>,
    /// Typical factory rate closest to the measured peak.
    nominal: Option<u32>,
    peak: Option<f64>,
    avg_ms: Option<f64>,
    /// Variation between readings (5th to 95th percentile), in ms.
    p5_ms: Option<f64>,
    p95_ms: Option<f64>,
    events: u64,
    /// Most recent intervals, in ms.
    intervals: Vec<f32>,
    buttons: [Button; 5],
}

fn fresh() -> [Button; 5] {
    std::array::from_fn(|i| Button { id: BUTTONS[i].2, ..Default::default() })
}

/// Readings per second considering only the time in motion.
fn rate(v: &[f64]) -> Option<f64> {
    let (mut n, mut t) = (0u32, 0.0);
    for w in v.windows(2) {
        let d = w[1] - w[0];
        if d < IDLE_MS {
            n += 1;
            t += d;
        }
    }
    (n >= 20 && t > 0.0).then(|| n as f64 / t * 1000.0)
}

fn nominal(hz: f64) -> u32 {
    RATES.into_iter().min_by(|a, b| (hz / *a as f64).ln().abs().total_cmp(&(hz / *b as f64).ln().abs())).unwrap()
}

impl Meter {
    pub fn event(&mut self, device: isize, ms: f64, moved: bool, flags: u32) {
        if moved {
            if device != self.device {
                // Changing mouse (or using the touchpad) restarts the rate measurement.
                self.device = device;
                self.moves.clear();
                self.peak = 0.0;
            }
            if self.moves.len() == KEEP {
                self.moves.pop_front();
            }
            self.moves.push_back(ms);
            self.total += 1;
        }
        let b = self.buttons.get_or_insert_with(fresh);
        for (i, (down, up, _)) in BUTTONS.into_iter().enumerate() {
            let x = &mut b[i];
            if flags & down != 0 {
                x.down = true;
                x.clicks += 1;
                if let Some(u) = x.last_up {
                    let gap = ms - u;
                    x.min_gap = Some(x.min_gap.map_or(gap, |g| g.min(gap)));
                    x.chatter += (gap < CHATTER_MS) as u32;
                }
            }
            if flags & up != 0 {
                x.down = false;
                x.last_up = Some(ms);
            }
        }
    }

    pub fn status(&mut self, now: f64) -> Status {
        let v: Vec<f64> = self.moves.iter().copied().collect();
        let from = v.partition_point(|t| *t < now - 500.0);
        let hz = rate(&v[from..]);
        // The peak uses the window with the most readings and ignores stretches that are too short.
        self.peak = self.peak.max(hz.unwrap_or(0.0));
        let mut d: Vec<f64> = v.windows(2).map(|w| w[1] - w[0]).filter(|d| *d < IDLE_MS).collect();
        let recent: Vec<f32> = d.iter().rev().take(400).rev().map(|x| *x as f32).collect();
        let avg = (d.len() >= 20).then(|| d.iter().sum::<f64>() / d.len() as f64);
        d.sort_by(f64::total_cmp);
        let at = |q: f64| (d.len() >= 20).then(|| d[((d.len() - 1) as f64 * q) as usize]);
        Status {
            hz,
            nominal: (self.peak > 0.0).then(|| nominal(self.peak)),
            peak: (self.peak > 0.0).then_some(self.peak),
            avg_ms: avg,
            p5_ms: at(0.05),
            p95_ms: at(0.95),
            events: self.total,
            intervals: recent,
            buttons: self.buttons.unwrap_or_else(fresh),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_the_rate_ignoring_pauses() {
        let mut m = Meter::default();
        for i in 0..300 {
            // A 100 ms pause in the middle doesn't lower the rate.
            let t = i as f64 + if i > 150 { 100.0 } else { 0.0 };
            m.event(1, t, true, 0);
        }
        let s = m.status(400.0);
        assert!((s.hz.unwrap() - 1000.0).abs() < 1.0, "{:?}", s.hz);
        assert_eq!(s.nominal, Some(1000));
        assert!(m.status(5000.0).hz.is_none());
        assert_eq!(m.status(5000.0).nominal, Some(1000));
    }

    #[test]
    fn closest_nominal_rate() {
        assert_eq!((nominal(118.0), nominal(960.0), nominal(7100.0), nominal(3500.0)), (125, 1000, 8000, 4000));
    }

    #[test]
    fn detects_a_duplicated_click() {
        let mut m = Meter::default();
        m.event(1, 0.0, false, 1);
        m.event(1, 80.0, false, 2);
        m.event(1, 90.0, false, 1); // bounce
        m.event(1, 95.0, false, 2);
        m.event(1, 300.0, false, 1); // normal click
        let b = m.status(400.0).buttons[0];
        assert_eq!((b.clicks, b.chatter, b.min_gap, b.down), (3, 1, Some(10.0), true));
    }

    #[test]
    fn changing_mouse_starts_over() {
        let mut m = Meter::default();
        for i in 0..100 {
            m.event(1, i as f64, true, 0);
        }
        m.event(2, 200.0, true, 0);
        assert!(m.status(201.0).hz.is_none());
    }
}
