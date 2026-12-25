//! Sensors exposed by the firmware of the PC manufacturer, without an additional driver.
//!
//! Alienware / Dell G: WMI class `AWCCWmiMethodFunction` (Administrator). Operations follow the documentation of
//! Linux's `alienware-wmi` driver.

use super::{HardwareSensorProvider, Kind, ProviderState, ProviderStatus};
use crate::core::error::{ApiError, Res};
use crate::core::telemetry::SensorTable;
use crate::core::value::SensorValue;
use crate::core::wmi::{Arg, RowExt, Wmi};
use crate::i18n::{msg, Key, Text};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const NS: &str = r"ROOT\WMI";
const CLASS: &str = "AWCCWmiMethodFunction";
const HW: &str = "Alienware (firmware)";
const SRC: &str = "Alienware WMI";

const TEMP_CPU: u8 = 0x01;
const TEMP_GPU: u8 = 0x06;

#[derive(Clone, Debug, PartialEq)]
struct Layout {
    path: String,
    fans: Vec<(u8, f64)>,
    temps: Vec<u8>,
}

struct Reading {
    what: &'static str,
    id: u8,
    kind: Kind,
    value: SensorValue,
}

#[derive(Default)]
struct Shared {
    readings: Vec<Reading>,
    state: Option<ProviderState>,
}

pub struct Vendor {
    wmi: Arc<Wmi>,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    layout: Arc<Mutex<Option<Layout>>>,
    interval_ms: Arc<AtomicU64>,
}

fn fan_name(id: u8) -> Text {
    match id {
        0x32 => msg::vendor_fan_cpu(),
        0x33 => msg::vendor_fan_gpu(),
        0x34 => msg::vendor_fan_pci(),
        0x35 => msg::vendor_fan_middle(),
        0x36 => msg::vendor_fan_top(),
        0x37 => msg::vendor_fan_side(),
        0x3A => msg::vendor_fan_front(),
        0x3B => msg::vendor_fan_cpu2(),
        0x3C => msg::vendor_fan_gpu2(),
        _ => msg::vendor_fan_other(format!("{:02X}", id)),
    }
}

fn temp_name(id: u8) -> Text {
    match id {
        TEMP_CPU => Text::plain("CPU"),
        0x03 => msg::vendor_front(),
        TEMP_GPU => Text::plain("GPU"),
        _ => msg::vendor_sensor(format!("{:02X}", id)),
    }
}

/// Packs the operation and its arguments into the `uint32` that the firmware expects.
fn pack(op: u8, a: u8, b: u8) -> u32 {
    op as u32 | (a as u32) << 8 | (b as u32) << 16
}

fn call(wmi: &Wmi, path: &str, method: &str, arg: u32) -> Res<u32> {
    let r = wmi.exec(NS, path, CLASS, method, vec![("arg2", Arg::U32(arg))])?;
    // Some providers return uint32 as a signed integer.
    let v = r.num("argr").ok_or_else(|| ApiError::unsupported(msg::vendor_no_answer()))? as i64 as u32;
    if v >= 0xFFFF_FFFE {
        return Err(ApiError::unsupported(msg::vendor_refused()));
    }
    Ok(v)
}

fn discover(wmi: &Wmi) -> Res<Layout> {
    let rows = wmi.query(NS, &format!("SELECT * FROM {CLASS}"))?;
    let path =
        rows.first().and_then(|r| r.text("__PATH")).ok_or_else(|| ApiError::unsupported(msg::vendor_no_interface()))?;
    let info = |op, a| call(wmi, &path, "Thermal_Information", pack(op, a, 0));
    let d = info(0x02, 0)?;
    let (nf, nt) = ((d & 0xFF) as u8, (d >> 8 & 0xFF) as u8);
    if nf as u32 + nt as u32 > 32 {
        return Err(ApiError::unsupported(msg::vendor_bad_thermal()));
    }
    let ids: Vec<u8> = (0..nf + nt).filter_map(|i| info(0x03, i).ok().map(|v| v as u8)).collect();
    let nf = (nf as usize).min(ids.len());
    Ok(Layout {
        fans: ids[..nf].iter().map(|id| (*id, info(0x09, *id).unwrap_or(0) as f64)).collect(),
        temps: ids[nf..].to_vec(),
        path,
    })
}

fn read(wmi: &Wmi, l: &Layout) -> Vec<Reading> {
    let info = |op, a| call(wmi, &l.path, "Thermal_Information", pack(op, a, 0));
    let val = |r: Res<u32>| match r {
        Ok(v) => SensorValue::of(v as f64),
        Err(e) => SensorValue::unavailable(e.message),
    };
    let mut out = vec![];
    for t in &l.temps {
        let v = val(info(0x04, *t));
        // 0 °C is the answer of sensors that are off (a sleeping GPU, for example).
        let v = if v.get() == Some(0.0) { SensorValue::unavailable(msg::vendor_sensor_asleep()) } else { v };
        out.push(Reading { what: "temp", id: *t, kind: Kind::Temperature, value: v });
    }
    for (f, max) in &l.fans {
        let rpm = val(info(0x05, *f));
        if *max > 0.0 {
            let value = rpm.clone().map(|r| (r / max * 100.0).min(100.0));
            out.push(Reading { what: "fanpct", id: *f, kind: Kind::Control, value });
        }
        out.push(Reading { what: "fan", id: *f, kind: Kind::Fan, value: rpm });
    }
    out
}

/// Pauses between the attempts while Windows doesn't answer, as it may happen right after signing in.
const AGAIN: [Duration; 3] = [Duration::from_secs(5), Duration::from_secs(15), Duration::from_secs(45)];

/// Asks again only when no answer came: "it doesn't exist" is final.
fn insist<T>(pauses: &[Duration], stop: &AtomicBool, mut ask: impl FnMut() -> Res<T>) -> Res<T> {
    for p in pauses {
        let r = ask();
        if !r.as_ref().is_err_and(|e| e.message.is(Key::wmi_timeout)) || !nap(*p, stop) {
            return r;
        }
    }
    ask()
}

/// `false` = the app is closing.
fn nap(pause: Duration, stop: &AtomicBool) -> bool {
    let until = Instant::now() + pause;
    while Instant::now() < until && !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(100));
    }
    !stop.load(Ordering::Relaxed)
}

/// Zeroes the boost of every fan, leaving only the firmware's curve. It doesn't depend on the provider being active.
pub fn release_boost(wmi: &Wmi) -> Res<()> {
    let l = discover(wmi)?;
    for (f, _) in &l.fans {
        call(wmi, &l.path, "Thermal_Control", pack(0x02, *f, 0))?;
    }
    Ok(())
}

impl Vendor {
    pub fn start(wmi: Arc<Wmi>, elevated: bool) -> Self {
        let v = Self {
            wmi: wmi.clone(),
            shared: Arc::default(),
            stop: Arc::default(),
            layout: Arc::default(),
            interval_ms: Arc::new(AtomicU64::new(2000)),
        };
        if !elevated {
            v.shared.lock().state = Some(ProviderState::RequiresAdmin);
            return v;
        }
        let (shared, stop, layout, interval) =
            (v.shared.clone(), v.stop.clone(), v.layout.clone(), v.interval_ms.clone());
        let _ = std::thread::Builder::new().name("vendor".into()).spawn(move || {
            let l = match insist(&AGAIN, &stop, || discover(&wmi)) {
                Ok(l) => l,
                Err(_) => {
                    shared.lock().state = Some(ProviderState::NotPresent);
                    return;
                }
            };
            *layout.lock() = Some(l.clone());
            shared.lock().state = Some(ProviderState::Active);
            while !stop.load(Ordering::Relaxed) {
                let r = read(&wmi, &l);
                shared.lock().readings = r;
                nap(Duration::from_millis(interval.load(Ordering::Relaxed)), &stop);
            }
        });
        v
    }

    /// In the tray, the firmware readings are further apart.
    pub fn set_interval(&self, ms: u64) {
        self.interval_ms.store(ms.max(1000), Ordering::Relaxed);
    }

    pub fn cpu_temp(&self) -> Option<f64> {
        self.temp(TEMP_CPU)
    }

    fn temp(&self, id: u8) -> Option<f64> {
        let s = self.shared.lock();
        s.readings.iter().find(|r| r.kind == Kind::Temperature && r.id == id).and_then(|r| r.value.get())
    }

    /// Fans whose boost can be controlled: `(id, name)`.
    pub fn controls(&self) -> Vec<(String, Text)> {
        self.layout
            .lock()
            .as_ref()
            .map(|l| l.fans.iter().map(|(f, _)| (format!("awcc/{f:02x}"), fan_name(*f))).collect())
            .unwrap_or_default()
    }

    /// Boost from 0 to 100%, added to the firmware's automatic curve: it never makes the fan slower than automatic.
    pub fn set_boost(&self, id: &str, percent: f64) -> Res<()> {
        let fan = id
            .strip_prefix("awcc/")
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .ok_or_else(|| ApiError::invalid(msg::vendor_bad_fan()))?;
        let path = self
            .layout
            .lock()
            .as_ref()
            .filter(|l| l.fans.iter().any(|f| f.0 == fan))
            .map(|l| l.path.clone())
            .ok_or_else(|| ApiError::unsupported(msg::vendor_no_fan()))?;
        let boost = (percent.clamp(0.0, 100.0) / 100.0 * 255.0).round() as u8;
        call(&self.wmi, &path, "Thermal_Control", pack(0x02, fan, boost)).map(|_| ())
    }
}

impl Drop for Vendor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl HardwareSensorProvider for Vendor {
    fn status(&self) -> ProviderStatus {
        let s = self.shared.lock().state;
        ProviderStatus {
            id: "vendor",
            name: msg::vendor_name(),
            state: s.unwrap_or(ProviderState::NotPresent),
            detail: match s {
                Some(ProviderState::Active) => msg::vendor_active(),
                Some(ProviderState::RequiresAdmin) => msg::vendor_needs_admin(),
                _ => msg::vendor_absent(),
            },
        }
    }

    fn poll(&mut self, out: &mut SensorTable) {
        for r in &self.shared.lock().readings {
            let name = || if r.kind == Kind::Temperature { temp_name(r.id) } else { fan_name(r.id) };
            out.put(format_args!("awcc/{}/{:02x}", r.what, r.id), HW, r.kind, r.value.clone(), SRC, name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Right after signing in, WMI may take longer than usual. That used to turn the sensors off until the app was opened again.
    #[test]
    fn a_slow_windows_is_asked_again() {
        let stop = AtomicBool::new(false);
        let no = [Duration::ZERO; 3];
        let ask = |answers: &mut Vec<Res<u8>>| {
            let r = insist(&no, &stop, || answers.pop().unwrap());
            (r.ok(), answers.len())
        };
        let slow = || Err(ApiError::new(msg::wmi_timeout()));
        let absent = || Err(ApiError::unsupported(msg::vendor_no_interface()));
        assert_eq!(ask(&mut vec![Ok(7), slow(), slow()]), (Some(7), 0));
        // Another brand: there is nothing to wait for.
        assert_eq!(ask(&mut vec![Ok(7), absent()]), (None, 1));
        assert_eq!(ask(&mut vec![Ok(7), slow(), slow(), slow(), slow()]), (None, 1));
        stop.store(true, Ordering::Relaxed);
        assert_eq!(ask(&mut vec![Ok(7), slow()]), (None, 1));
    }

    #[test]
    fn packs_the_arguments() {
        assert_eq!(pack(0x05, 0x32, 0), 0x3205);
        assert_eq!(pack(0x02, 0x33, 0xFF), 0xFF3302);
        assert_eq!(fan_name(0x33), "GPU fan");
        assert_eq!(temp_name(0x20), "Sensor 0x20");
    }
}
