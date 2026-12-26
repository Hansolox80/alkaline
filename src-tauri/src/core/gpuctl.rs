//! Graphics card controls: power (or clock) limit and fans.
//!
//! NVIDIA uses NVML and AMD uses ADLX, both loaded only when someone opens a tuning screen. On many laptops the
//! manufacturer blocks the limit in watts; there, the clock is the control that works. Some drivers only reveal this
//! when the change is made, so every stored value carries its unit.

use super::error::{ApiError, Res};
use super::lease::Leased;
use super::providers::adlx::{Adlx, FanState};
use super::providers::gpu::{enumerate, Adapter, Vendor};
use super::providers::nvml::{clock, Nvml, PowerLimits};
use crate::i18n::{msg, Text};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    /// Maximum power draw of the card.
    #[default]
    Watts,
    /// Change relative to the factory limit (AMD).
    Percent,
    /// Maximum core clock.
    Mhz,
}

impl Unit {
    /// "120 W", "+5%" or "1470 MHz".
    pub fn show(self, v: f64) -> String {
        match self {
            Self::Watts => format!("{v:.0} W"),
            Self::Percent => format!("{v:+.0}%"),
            Self::Mhz => format!("{v:.0} MHz"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Limit {
    pub unit: Unit,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    /// Value in effect.
    pub current: f64,
    pub step: f64,
}

impl Limit {
    /// Value that corresponds to a fraction of the factory power draw (0.7 = 70%).
    pub fn at(&self, fraction: f64) -> f64 {
        let v = match self.unit {
            Unit::Watts => self.default * fraction,
            Unit::Percent => (fraction - 1.0) * 100.0,
            // Estimate: at full load a card works at about 79% of its maximum clock, and the power draw follows the
            // cube of the clock. A plain fraction of the maximum would give levels that the card never even reaches.
            Unit::Mhz => self.default * 0.79 * fraction.cbrt(),
        };
        self.fit(v)
    }

    /// Fits the value into the range and the step that the card accepts.
    pub fn fit(&self, v: f64) -> f64 {
        (self.min + ((v - self.min) / self.step).round() * self.step).clamp(self.min, self.max)
    }

    fn is_default(&self) -> bool {
        (self.current - self.default).abs() < self.step.max(1.0) * 0.6
    }
}

/// Ready-made levels, the same on the tuning screen and in the game profiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    Silent,
    Balanced,
    Standard,
    Max,
}

impl Preset {
    pub const ALL: [Self; 4] = [Self::Silent, Self::Balanced, Self::Standard, Self::Max];

    /// `None` = the card's default.
    pub fn value(self, l: &Limit) -> Option<f64> {
        match self {
            Self::Silent => Some(l.at(0.7)),
            Self::Balanced => Some(l.at(0.85)),
            Self::Standard => None,
            Self::Max => (l.max > l.default).then_some(l.max),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuCtl {
    /// Stays the same after the PC restarts.
    pub key: String,
    pub name: String,
    pub vendor: Vendor,
    pub limit: Option<Limit>,
    /// Power limit in effect, when the card only allows reading it.
    pub enforced_w: Option<f64>,
    /// Why the control, or part of it, isn't available.
    pub note: Option<Text>,
}

impl GpuCtl {
    /// Value in effect that differs from the default.
    pub fn applied(&self) -> Option<f64> {
        self.limit.as_ref().filter(|l| !l.is_default()).map(|l| l.current)
    }
}

/// Fan of the graphics card itself.
#[derive(Clone, Debug, PartialEq)]
pub struct GpuFan {
    pub gpu: String,
    pub index: u32,
    pub name: Text,
    pub min: f64,
    pub max: f64,
    pub percent: Option<f64>,
}

struct Libs {
    adapters: Vec<Adapter>,
    nvml: Option<Nvml>,
    adlx: Option<Adlx>,
}

static LIBS: Leased<Libs> = Leased::new(Duration::from_secs(30));
/// Lowest clock that alkaline accepts as a limit.
const MIN_MHZ: f64 = 300.0;

/// What NVML only reveals when the change is made.
#[derive(Clone, Copy, PartialEq)]
enum Known {
    /// Refuses watts and accepts the clock, with this limit in effect.
    ByClock(Option<f64>),
    /// Refuses both.
    Locked,
}

static KNOWN: Mutex<BTreeMap<String, Known>> = Mutex::new(BTreeMap::new());

/// An NVIDIA card. Kept apart from NVML so that the refusals can be tested without the card.
trait Board {
    fn power_limits(&self) -> Option<PowerLimits>;
    /// Highest core clock; `None` when the driver doesn't have the clock control.
    fn top_clock(&self) -> Option<f64>;
    fn set_watts(&self, watts: f64) -> Res<()>;
    /// `None` releases the clock.
    fn set_clock(&self, mhz: Option<f64>) -> Res<()>;
}

struct Card<'a>(&'a Nvml, usize);

impl Board for Card<'_> {
    fn power_limits(&self) -> Option<PowerLimits> {
        self.0.power_limits(self.1)
    }
    fn top_clock(&self) -> Option<f64> {
        self.0.max_clock(self.1, clock::GRAPHICS).filter(|m| *m > 600.0 && self.0.can_limit_clock())
    }
    fn set_watts(&self, watts: f64) -> Res<()> {
        self.0.set_power_limit(self.1, watts)
    }
    fn set_clock(&self, mhz: Option<f64>) -> Res<()> {
        mhz.map_or_else(|| self.0.unlock_clocks(self.1), |v| self.0.limit_clock(self.1, v))
    }
}

fn nvidia_limit(b: &dyn Board, key: &str) -> Option<Limit> {
    let known = KNOWN.lock().get(key).copied();
    let watts = b.power_limits().filter(|_| known.is_none());
    if let Some((p, (min, max))) = watts.and_then(|p| Some((p, p.range_w?))) {
        let default = p.default_w.unwrap_or(max);
        let min = watts_floor(min, default);
        return Some(Limit { unit: Unit::Watts, min, max, default, current: p.current_w, step: 1.0 });
    }
    let applied = match known {
        Some(Known::Locked) => return None,
        Some(Known::ByClock(v)) => v,
        None => None,
    };
    let max = b.top_clock()?;
    let current = applied.filter(|v| (MIN_MHZ..=max).contains(v)).unwrap_or(max);
    Some(Limit { unit: Unit::Mhz, min: MIN_MHZ, max, default: max, current, step: 15.0 })
}

/// `limit` is what [`nvidia_limit`] has just answered.
fn set_nvidia(b: &dyn Board, key: &str, limit: &Limit, v: f64) -> Res<()> {
    let learn = |k| KNOWN.lock().insert(key.into(), k);
    if limit.unit == Unit::Watts {
        // Without the safety floor: a lower limit, set by another program, goes back exactly as it was.
        let (min, max) = b.power_limits().and_then(|p| p.range_w).unwrap_or((limit.min, limit.max));
        let r = b.set_watts(v.clamp(min, max));
        if b.top_clock().is_some() && r.as_ref().is_err_and(is_refusal) {
            learn(Known::ByClock(None));
            return Err(ApiError::unsupported(msg::gpuctl_watts_blocked()));
        }
        return r;
    }
    let v = Some(limit.fit(v)).filter(|v| *v < limit.default);
    let r = b.set_clock(v);
    match &r {
        Ok(()) => learn(Known::ByClock(v)),
        Err(e) if is_refusal(e) => learn(Known::Locked),
        Err(_) => None,
    };
    r
}

fn libs() -> Res<Arc<Libs>> {
    LIBS.get(|| {
        let mut adapters = enumerate();
        adapters.retain(|a| !a.integrated && matches!(a.vendor, Vendor::Nvidia | Vendor::Amd));
        let has = |v| adapters.iter().any(|a| a.vendor == v);
        let nvml = has(Vendor::Nvidia).then(Nvml::load).flatten();
        let adlx = has(Vendor::Amd).then(Adlx::load).flatten();
        for a in &mut adapters {
            a.nvml = a.pci.and_then(|p| nvml.as_ref()?.index_by_bus(p.0));
            a.adl = a.instance_id.as_deref().and_then(|i| adlx.as_ref()?.index_of(i));
        }
        Ok(Libs { adapters, nvml, adlx })
    })
}

/// Dedicated cards and what can be adjusted on each one. Wakes up the GPU of hybrid laptops.
pub fn list() -> Res<Vec<GpuCtl>> {
    let l = libs()?;
    Ok(l.adapters.iter().map(|a| describe(&l, a)).collect())
}

pub fn find(k: &str) -> Res<GpuCtl> {
    list()?.into_iter().find(|g| g.key == k).ok_or_else(missing)
}

fn missing() -> ApiError {
    ApiError::new(msg::gpuctl_gone())
}

/// Some laptops report 1 W as the minimum, a value at which the card nearly stops. Below 40% of the default there is
/// nothing to gain.
fn watts_floor(min: f64, default: f64) -> f64 {
    min.max((default * 0.4).round())
}

fn describe(l: &Libs, a: &Adapter) -> GpuCtl {
    let mut g =
        GpuCtl { key: a.key(), name: a.name.clone(), vendor: a.vendor, limit: None, enforced_w: None, note: None };
    if let (Some(n), Some(i)) = (&l.nvml, a.nvml) {
        g.enforced_w = n.enforced_limit_w(i);
        g.limit = nvidia_limit(&Card(n, i), &g.key);
        g.note = match g.limit.as_ref().map(|l| l.unit) {
            Some(Unit::Mhz) => Some(msg::gpuctl_by_clock()),
            Some(_) => None,
            None => Some(msg::gpuctl_locked()),
        };
    } else if let (Some(n), Some(i)) = (&l.adlx, a.adl) {
        match n.power_limit(i) {
            Ok((min, max, current, default)) => {
                g.limit = Some(Limit { unit: Unit::Percent, min, max, default, current, step: 1.0 });
            }
            Err(e) => g.note = Some(e.message),
        }
    } else {
        g.note = Some(msg::gpuctl_no_answer());
    }
    g
}

/// Value that the card can take. What was stored in another unit doesn't fit: 120 W can't become 120 MHz.
fn usable(l: &Limit, value: Option<f64>, unit: Unit) -> f64 {
    value.filter(|_| l.unit == unit).unwrap_or(l.default)
}

/// Applies a limit; `None` gives back the card's default.
pub fn set_limit(k: &str, value: Option<f64>, unit: Unit) -> Res<()> {
    if unit == Unit::Mhz {
        KNOWN.lock().entry(k.into()).or_insert(Known::ByClock(None));
    }
    let l = libs()?;
    let a = l.adapters.iter().find(|a| a.key() == k).ok_or_else(missing)?;
    let g = describe(&l, a);
    let limit = g.limit.ok_or_else(|| ApiError::unsupported(g.note.unwrap_or_default()))?;
    let v = usable(&limit, value, unit);
    #[cfg(test)]
    crate::core::pretend::stop("the limit of the graphics card");
    match (&l.nvml, a.nvml, &l.adlx, a.adl) {
        (Some(n), Some(i), _, _) => set_nvidia(&Card(n, i), k, &limit, v),
        (_, _, Some(n), Some(i)) => n.set_power_limit(i, limit.fit(v)),
        _ => Err(missing()),
    }
}

fn is_refusal(e: &ApiError) -> bool {
    e.code == "unsupported"
}

/// Tries again when the card refuses watts: from the refusal on, the same request goes through the clock.
pub fn or_by_clock<T>(f: impl Fn() -> Res<T>) -> Res<T> {
    f().or_else(|e| if is_refusal(&e) { f() } else { Err(e) })
}

/// The history and the saved settings know what the driver doesn't tell: that the card is controlled by the clock, and
/// with which limit.
pub fn remember_clock(k: &str, mhz: Option<f64>) {
    KNOWN.lock().insert(k.into(), Known::ByClock(mhz));
}

pub fn fans() -> Res<Vec<GpuFan>> {
    let l = libs()?;
    let mut out = vec![];
    for a in &l.adapters {
        if let (Some(n), Some(i)) = (&l.nvml, a.nvml) {
            let count = if n.can_set_fan() { n.fan_count(i) } else { 0 };
            for f in 0..count {
                let (min, max) = n.fan_range(i).unwrap_or((0.0, 100.0));
                out.push(GpuFan {
                    gpu: a.key(),
                    index: f,
                    name: if count > 1 { msg::gpuctl_fan(&a.name, f + 1) } else { Text::plain(&a.name) },
                    min,
                    max,
                    percent: n.fan_percent(i, f),
                });
            }
        } else if let (Some(n), Some(i)) = (&l.adlx, a.adl) {
            if let Some((min, max)) = n.fan_range(i) {
                out.push(GpuFan { gpu: a.key(), index: 0, name: Text::plain(&a.name), min, max, percent: None });
            }
        }
    }
    Ok(out)
}

/// Takes over the fan. Returns the original state of AMD cards, which must be kept to be given back.
pub fn take_fan(k: &str) -> Res<Option<FanState>> {
    let l = libs()?;
    let a = l.adapters.iter().find(|a| a.key() == k).ok_or_else(missing)?;
    match (&l.adlx, a.adl) {
        (Some(n), Some(i)) => n.fan_state(i).map(Some),
        _ => Ok(None),
    }
}

pub fn set_fan(k: &str, fan: u32, percent: f64) -> Res<()> {
    let l = libs()?;
    let a = l.adapters.iter().find(|a| a.key() == k).ok_or_else(missing)?;
    #[cfg(test)]
    crate::core::pretend::stop("a fan");
    match (&l.nvml, a.nvml, &l.adlx, a.adl) {
        (Some(n), Some(i), _, _) => {
            let (lo, hi) = n.fan_range(i).unwrap_or((0.0, 100.0));
            n.set_fan(i, fan, percent.clamp(lo, hi))
        }
        (_, _, Some(n), Some(i)) => n.set_fan(i, percent),
        _ => Err(missing()),
    }
}

/// Gives the fan back to the driver's automatic control.
pub fn release_fan(k: &str, fan: u32, original: Option<&FanState>) -> Res<()> {
    let l = libs()?;
    let a = l.adapters.iter().find(|a| a.key() == k).ok_or_else(missing)?;
    #[cfg(test)]
    crate::core::pretend::stop("a fan");
    match (&l.nvml, a.nvml, &l.adlx, a.adl) {
        (Some(n), Some(i), _, _) => n.reset_fan(i, fan),
        (_, _, Some(n), Some(i)) => original.map_or(Ok(()), |s| n.restore_fan(i, s)),
        _ => Err(missing()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn safe_floor_in_watts() {
        assert_eq!(watts_floor(1.0, 115.0), 46.0);
        assert_eq!(watts_floor(100.0, 200.0), 100.0);
    }

    fn limit(unit: Unit, min: f64, max: f64, default: f64, step: f64) -> Limit {
        Limit { unit, min, max, default, current: default, step }
    }

    #[test]
    fn fractions_respect_the_range_of_the_card() {
        let w = limit(Unit::Watts, 100.0, 200.0, 170.0, 1.0);
        assert_eq!(w.at(0.7), 119.0);
        assert_eq!(w.at(0.3), 100.0);
        assert_eq!(w.at(9.0), 200.0);
        let p = limit(Unit::Percent, -10.0, 15.0, 0.0, 1.0);
        assert_eq!((p.at(1.0), p.at(0.95), p.at(0.7)), (0.0, -5.0, -10.0));
        let m = limit(Unit::Mhz, 300.0, 2100.0, 2100.0, 15.0);
        assert_eq!((m.at(0.85), m.at(0.7), m.at(0.5)), (1575.0, 1470.0, 1320.0));
        assert_eq!(m.fit(1473.0), 1470.0);
    }

    #[test]
    fn ready_made_levels() {
        let w = limit(Unit::Watts, 100.0, 200.0, 170.0, 1.0);
        let v = Preset::ALL.map(|p| p.value(&w));
        assert_eq!(v, [Some(119.0), Some(145.0), None, Some(200.0)]);
        // Without headroom above the default, the maximum is the default itself.
        assert_eq!(Preset::Max.value(&limit(Unit::Mhz, 300.0, 2100.0, 2100.0, 15.0)), None);
        assert_eq!((Unit::Watts.show(145.0), Unit::Percent.show(5.0)), ("145 W".into(), "+5%".into()));
    }

    #[test]
    fn the_default_value_does_not_count_as_applied() {
        let mut g = GpuCtl {
            key: "k".into(),
            name: "n".into(),
            vendor: Vendor::Nvidia,
            limit: Some(limit(Unit::Watts, 100.0, 200.0, 170.0, 1.0)),
            enforced_w: None,
            note: None,
        };
        assert_eq!(g.applied(), None);
        g.limit.as_mut().unwrap().current = 120.0;
        assert_eq!(g.applied(), Some(120.0));
    }

    #[test]
    fn a_value_in_another_unit_becomes_the_default() {
        let mhz = limit(Unit::Mhz, 300.0, 2100.0, 2100.0, 15.0);
        assert_eq!(usable(&mhz, Some(450.0), Unit::Watts), 2100.0);
        assert_eq!(usable(&mhz, Some(1470.0), Unit::Mhz), 1470.0);
        assert_eq!(usable(&mhz, None, Unit::Mhz), 2100.0);
        let w = limit(Unit::Watts, 46.0, 130.0, 115.0, 1.0);
        assert_eq!(usable(&w, Some(1470.0), Unit::Mhz), 115.0);
    }

    /// A pretend card: what it refuses and what is in effect on it.
    #[derive(Default)]
    struct Fake {
        range: Option<(f64, f64)>,
        refuses_watts: bool,
        refuses_clock: bool,
        watts: Cell<f64>,
        clock: Cell<Option<f64>>,
    }

    impl Board for Fake {
        fn power_limits(&self) -> Option<PowerLimits> {
            Some(PowerLimits { current_w: self.watts.get(), default_w: Some(115.0), range_w: self.range })
        }
        fn top_clock(&self) -> Option<f64> {
            Some(2100.0)
        }
        fn set_watts(&self, watts: f64) -> Res<()> {
            if self.refuses_watts {
                return Err(ApiError::unsupported(Text::plain("no")));
            }
            self.watts.set(watts);
            Ok(())
        }
        fn set_clock(&self, mhz: Option<f64>) -> Res<()> {
            if self.refuses_clock {
                return Err(ApiError::unsupported(Text::plain("no")));
            }
            self.clock.set(mhz);
            Ok(())
        }
    }

    /// The same request that Eco Mode and the profiles make.
    fn ask(b: &Fake, key: &str, fraction: Option<f64>) -> Res<Limit> {
        or_by_clock(|| {
            let l = nvidia_limit(b, key).ok_or_else(|| ApiError::unsupported(Text::plain("no control")))?;
            set_nvidia(b, key, &l, fraction.map_or(l.default, |f| l.at(f)))
        })?;
        Ok(nvidia_limit(b, key).unwrap())
    }

    #[test]
    fn a_desktop_card_uses_watts_and_returns_to_the_exact_value() {
        let b = Fake { range: Some((10.0, 130.0)), watts: Cell::new(30.0), ..Default::default() };
        let l = nvidia_limit(&b, "mesa").unwrap();
        assert_eq!((l.unit, l.min, l.max, l.current), (Unit::Watts, 46.0, 130.0, 30.0));
        assert_eq!(ask(&b, "mesa", Some(0.7)).unwrap().current, 81.0);
        // 30 W, set by another program, is below alkaline's floor.
        set_nvidia(&b, "mesa", &l, 30.0).unwrap();
        assert_eq!(b.watts.get(), 30.0);
    }

    #[test]
    fn a_laptop_that_refuses_watts_uses_the_clock() {
        // Reveals the refusal right away: the range doesn't even show up.
        let b = Fake { refuses_watts: true, ..Default::default() };
        assert_eq!(nvidia_limit(&b, "a").unwrap().unit, Unit::Mhz);
        assert_eq!(ask(&b, "a", Some(0.7)).unwrap().current, 1470.0);
        assert_eq!(b.clock.get(), Some(1470.0));
        assert_eq!(ask(&b, "a", None).unwrap().current, 2100.0);
        assert_eq!(b.clock.get(), None);
        // Only refuses when the change is made: the second attempt already goes through the clock.
        let b = Fake { range: Some((1.0, 130.0)), refuses_watts: true, watts: Cell::new(115.0), ..Default::default() };
        assert_eq!(nvidia_limit(&b, "b").unwrap().unit, Unit::Watts);
        assert_eq!(ask(&b, "b", Some(0.7)).unwrap().unit, Unit::Mhz);
        assert_eq!(b.clock.get(), Some(1470.0));
    }

    #[test]
    fn a_card_that_refuses_everything_has_no_control() {
        let b = Fake { refuses_watts: true, refuses_clock: true, ..Default::default() };
        assert!(ask(&b, "c", Some(0.7)).is_err());
        assert!(nvidia_limit(&b, "c").is_none());
    }

    #[test]
    fn only_the_refusal_gets_a_second_attempt() {
        let calls = Cell::new(0);
        let r: Res<()> = or_by_clock(|| {
            calls.set(calls.get() + 1);
            Err(ApiError::new(Text::plain("driver busy")))
        });
        assert!(r.is_err() && calls.get() == 1);
    }

    #[test]
    fn a_missing_card_gives_a_clear_error() {
        assert!(find("10de:0000@9").is_err());
        assert!(set_limit("10de:0000@9", None, Unit::Watts).is_err());
        assert!(fans().unwrap().is_empty());
    }
}
