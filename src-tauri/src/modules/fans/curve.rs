//! Math of the curves: interpolation, hysteresis and smooth changes. No hardware access.

use crate::core::fmt::apart;
use crate::i18n::{msg, Key, Text};
use serde::{Deserialize, Serialize};

/// Above these temperatures the fan goes to 100%, whatever the curve.
pub const CRITICAL_CPU: f64 = 95.0;
pub const CRITICAL_GPU: f64 = 90.0;
/// Largest change in percentage points per second. Going up is fast; going down slowly avoids an audible back and
/// forth.
const RISE: f64 = 25.0;
const FALL: f64 = 6.0;

/// How to combine more than one temperature (mixed curve).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mix {
    #[default]
    Max,
    Average,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Curve {
    pub id: u32,
    pub name: Text,
    /// `cpu`, `gpu` or the identifier of a temperature sensor. More than one = mixed curve.
    pub sources: Vec<String>,
    pub mix: Mix,
    /// (temperature in °C, speed in %), in ascending order of temperature.
    pub points: Vec<(f64, f64)>,
    /// How many degrees the temperature has to drop for the fan to slow down.
    pub hysteresis: f64,
}

impl Curve {
    /// A factory name follows the language, even after going through the screen or an older version's file.
    pub fn recognize(&mut self) {
        self.name = std::mem::take(&mut self.name).recognize(&NAMES);
    }

    pub fn check(&self) -> Result<(), Text> {
        if self.name.is_empty() {
            return Err(msg::curve_no_name());
        }
        if self.sources.is_empty() {
            return Err(msg::curve_no_source());
        }
        if !(2..=12).contains(&self.points.len()) {
            return Err(msg::curve_points());
        }
        if !(0.0..=15.0).contains(&self.hysteresis) {
            return Err(msg::curve_hysteresis(apart(15.0)));
        }
        if self.points.iter().any(|(t, p)| !(0.0..=110.0).contains(t) || !(0.0..=100.0).contains(p)) {
            return Err(msg::curve_outside());
        }
        // A curve that slows down in the heat is always a mistake.
        if self.points.windows(2).any(|w| w[1].0 <= w[0].0 || w[1].1 < w[0].1) {
            return Err(msg::curve_slows());
        }
        Ok(())
    }

    pub fn percent(&self, t: f64) -> f64 {
        let p = &self.points;
        let Some(i) = p.iter().position(|x| x.0 >= t) else {
            return p.last().map_or(100.0, |x| x.1);
        };
        if i == 0 {
            return p[0].1;
        }
        let ((t0, p0), (t1, p1)) = (p[i - 1], p[i]);
        p0 + (p1 - p0) * (t - t0) / (t1 - t0)
    }

    pub fn mixed(&self, temps: &[f64]) -> Option<f64> {
        match self.mix {
            Mix::Max => temps.iter().copied().reduce(f64::max),
            Mix::Average if temps.is_empty() => None,
            Mix::Average => Some(temps.iter().sum::<f64>() / temps.len() as f64),
        }
    }
}

/// Follows a temperature over time.
#[derive(Clone, Copy, Debug, Default)]
pub struct Follower {
    /// Temperature in effect, already with hysteresis.
    pub held: Option<f64>,
    pub out: Option<f64>,
}

impl Follower {
    /// `critical`: some part went past the safety limit.
    pub fn step(&mut self, c: &Curve, temp: f64, critical: bool, seconds: f64) -> f64 {
        let held = match self.held {
            // Going up counts right away; going down, only after dropping enough.
            Some(h) if temp < h && temp > h - c.hysteresis => h,
            _ => temp,
        };
        self.held = Some(held);
        let goal = if critical { 100.0 } else { c.percent(held) };
        let out = match self.out {
            Some(o) if !critical => goal.clamp(o - FALL * seconds, o + RISE * seconds),
            _ => goal,
        };
        self.out = Some(out);
        out
    }
}

/// Names of the factory curves.
pub const NAMES: [Key; 4] = [Key::curve_silent, Key::curve_balanced, Key::curve_performance, Key::curve_boost];

/// Factory curves. They can be edited or deleted.
pub fn defaults(boost: bool) -> Vec<Curve> {
    let c = |id, name: Key, points: &[(f64, f64)]| Curve {
        id,
        name: name.into(),
        sources: vec!["cpu".into(), "gpu".into()],
        mix: Mix::Max,
        points: points.into(),
        hysteresis: 4.0,
    };
    let mut v = vec![
        c(1, Key::curve_silent, &[(40.0, 20.0), (60.0, 30.0), (75.0, 50.0), (85.0, 75.0), (92.0, 100.0)]),
        c(2, Key::curve_balanced, &[(35.0, 25.0), (50.0, 35.0), (65.0, 55.0), (78.0, 80.0), (88.0, 100.0)]),
        c(3, Key::curve_performance, &[(30.0, 40.0), (45.0, 55.0), (60.0, 75.0), (75.0, 95.0), (82.0, 100.0)]),
    ];
    if boost {
        // On Alienware the curve is added to the firmware's control: at idle, no boost.
        v.push(c(4, Key::curve_boost, &[(50.0, 0.0), (65.0, 15.0), (75.0, 35.0), (85.0, 70.0), (92.0, 100.0)]));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve() -> Curve {
        Curve {
            id: 1,
            name: "c".into(),
            sources: vec!["cpu".into()],
            points: vec![(40.0, 20.0), (60.0, 40.0), (80.0, 100.0)],
            hysteresis: 5.0,
            ..Default::default()
        }
    }

    #[test]
    fn interpolates_between_the_points() {
        let c = curve();
        let p = [10.0, 40.0, 50.0, 60.0, 70.0, 80.0, 99.0].map(|t| c.percent(t));
        assert_eq!(p, [20.0, 20.0, 30.0, 40.0, 70.0, 100.0, 100.0]);
    }

    #[test]
    fn hysteresis_holds_the_way_down_but_not_the_way_up() {
        let c = curve();
        let mut f = Follower::default();
        assert_eq!(f.step(&c, 60.0, false, 1.0), 40.0);
        // Dropped less than 5 °C: stays the same.
        assert_eq!(f.step(&c, 56.0, false, 1.0), 40.0);
        assert_eq!(f.held, Some(60.0));
        // Went up: follows right away.
        f.step(&c, 61.0, false, 1.0);
        assert_eq!(f.held, Some(61.0));
        // Dropped enough: the new temperature takes effect.
        f.step(&c, 55.0, false, 1.0);
        assert_eq!(f.held, Some(55.0));
    }

    #[test]
    fn changes_are_smooth_and_critical_ignores_smoothing() {
        let c = curve();
        let mut f = Follower::default();
        f.step(&c, 40.0, false, 1.0);
        assert_eq!(f.step(&c, 80.0, false, 1.0), 45.0);
        assert_eq!(f.step(&c, 96.0, true, 1.0), 100.0);
        // Comes back slowly.
        assert_eq!(f.step(&c, 40.0, false, 1.0), 94.0);
        for _ in 0..30 {
            f.step(&c, 40.0, false, 1.0);
        }
        assert_eq!(f.out, Some(20.0));
    }

    #[test]
    fn mixed_curve() {
        let mut c = curve();
        assert_eq!(c.mixed(&[50.0, 70.0]), Some(70.0));
        c.mix = Mix::Average;
        assert_eq!(c.mixed(&[50.0, 70.0]), Some(60.0));
        assert_eq!(c.mixed(&[]), None);
    }

    #[test]
    fn refuses_dangerous_curves() {
        assert!(curve().check().is_ok());
        let bad = |f: fn(&mut Curve)| {
            let mut c = curve();
            f(&mut c);
            c.check().is_err()
        };
        assert!(bad(|c| c.points[2].1 = 10.0), "less speed in the heat");
        assert!(bad(|c| c.points[1].0 = 40.0), "two points at the same temperature");
        assert!(bad(|c| c.points.truncate(1)));
        assert!(bad(|c| c.sources.clear()));
        assert!(bad(|c| c.points[2].1 = f64::NAN));
        assert!(defaults(true).iter().all(|c| c.check().is_ok()));
        assert_eq!(defaults(false).len(), 3);
    }
}
