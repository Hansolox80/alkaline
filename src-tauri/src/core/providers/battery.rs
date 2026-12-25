//! Batteries through IOCTL: factory and current capacity, cycles and charge/discharge rate.

use crate::core::sys::devices;
use crate::core::value::SensorValue;
use crate::core::win::{from_wide, Handle};
use crate::i18n::{msg, Text};
use serde::Serialize;
use windows::Win32::System::Power::*;
use windows::Win32::System::IO::DeviceIoControl;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Battery {
    pub name: String,
    pub manufacturer: Option<String>,
    pub chemistry: Text,
    /// mWh
    pub design_mwh: SensorValue,
    pub full_mwh: SensorValue,
    pub current_mwh: SensorValue,
    pub wear_pct: SensorValue,
    pub cycles: SensorValue,
    pub voltage_v: SensorValue,
    /// Positive = charging, negative = discharging, in W.
    pub rate_w: SensorValue,
    pub charging: bool,
    pub on_ac: bool,
}

const GENERIC_READ_WRITE: u32 = 0xC000_0000;

fn ioctl<I, O>(h: &Handle, code: u32, input: &I, out: &mut O) -> bool {
    let mut n = 0;
    unsafe {
        DeviceIoControl(
            h.raw(),
            code,
            Some(input as *const I as *const _),
            std::mem::size_of::<I>() as u32,
            Some(out as *mut O as *mut _),
            std::mem::size_of::<O>() as u32,
            Some(&mut n),
            None,
        )
    }
    .is_ok()
}

fn text(h: &Handle, tag: u32, level: BATTERY_QUERY_INFORMATION_LEVEL) -> Option<String> {
    let q = BATTERY_QUERY_INFORMATION { BatteryTag: tag, InformationLevel: level, AtRate: 0 };
    let mut buf = [0u16; 128];
    ioctl(h, IOCTL_BATTERY_QUERY_INFORMATION, &q, &mut buf)
        .then(|| from_wide(&buf).trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn read_all() -> Vec<Battery> {
    devices::interfaces(&GUID_DEVICE_BATTERY).iter().filter_map(|(path, _)| read(path)).collect()
}

fn read(path: &str) -> Option<Battery> {
    let h = devices::open(path, GENERIC_READ_WRITE).ok()?;
    let mut tag = 0u32;
    if !ioctl(&h, IOCTL_BATTERY_QUERY_TAG, &0u32, &mut tag) || tag == 0 {
        return None;
    }
    let q = BATTERY_QUERY_INFORMATION { BatteryTag: tag, InformationLevel: BatteryInformation, AtRate: 0 };
    let mut info = BATTERY_INFORMATION::default();
    if !ioctl(&h, IOCTL_BATTERY_QUERY_INFORMATION, &q, &mut info) {
        return None;
    }
    // Ignores UPSs and short-term batteries.
    if info.Capabilities & BATTERY_SYSTEM_BATTERY == 0 {
        return None;
    }
    let wait = BATTERY_WAIT_STATUS { BatteryTag: tag, ..Default::default() };
    let mut st = BATTERY_STATUS::default();
    let has_status = ioctl(&h, IOCTL_BATTERY_QUERY_STATUS, &wait, &mut st);
    // "Relative" batteries report a percentage, not mWh.
    let relative = info.Capabilities & BATTERY_CAPACITY_RELATIVE != 0;
    let mwh = |v: u32| {
        if relative {
            SensorValue::Unsupported
        } else if v == 0 || v == BATTERY_UNKNOWN_CAPACITY {
            SensorValue::unavailable(msg::battery_silent())
        } else {
            SensorValue::of(v as f64)
        }
    };
    let status = |ok: bool, v: f64| {
        if has_status && ok {
            SensorValue::of(v)
        } else {
            SensorValue::unavailable(msg::battery_silent())
        }
    };
    Some(Battery {
        name: text(&h, tag, BatteryDeviceName).unwrap_or_else(|| msg::battery_name().to_string()),
        manufacturer: text(&h, tag, BatteryManufactureName),
        chemistry: chemistry(&info.Chemistry),
        design_mwh: mwh(info.DesignedCapacity),
        full_mwh: mwh(info.FullChargedCapacity),
        current_mwh: if has_status { mwh(st.Capacity) } else { SensorValue::unavailable(msg::battery_silent()) },
        wear_pct: wear(info.DesignedCapacity, info.FullChargedCapacity),
        cycles: if info.CycleCount > 0 {
            SensorValue::of(info.CycleCount as f64)
        } else {
            SensorValue::unavailable(msg::battery_no_cycles())
        },
        voltage_v: status(st.Voltage != 0 && st.Voltage != BATTERY_UNKNOWN_VOLTAGE, st.Voltage as f64 / 1000.0),
        rate_w: status(!relative && st.Rate as u32 != BATTERY_UNKNOWN_RATE, st.Rate as f64 / 1000.0),
        charging: st.PowerState & BATTERY_CHARGING != 0,
        on_ac: st.PowerState & BATTERY_POWER_ON_LINE != 0,
    })
}

/// Wear in %. New batteries may charge above their nominal capacity: that counts as 0%.
pub fn wear(design: u32, full: u32) -> SensorValue {
    if design == 0 || full == 0 || design == BATTERY_UNKNOWN_CAPACITY || full == BATTERY_UNKNOWN_CAPACITY {
        return SensorValue::unavailable(msg::battery_no_design());
    }
    SensorValue::of((100.0 - full as f64 / design as f64 * 100.0).max(0.0))
}

fn chemistry(c: &[u8; 4]) -> Text {
    let s: String = c.iter().take_while(|b| **b != 0).map(|b| *b as char).collect();
    match s.trim() {
        "LION" | "LIon" | "LiIo" | "Li-I" => msg::battery_lion(),
        "LiP" | "LIP" | "LiPo" | "LIPO" => msg::battery_lipo(),
        "NiMH" | "NIMH" => Text::plain("NiMH"),
        "" => msg::battery_unknown(),
        o => Text::plain(o),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wear_of_the_battery() {
        assert_eq!(wear(86_000, 77_400), SensorValue::of(10.0));
        assert_eq!(wear(50_000, 52_000), SensorValue::of(0.0));
        assert!(!wear(0, 1).is_available());
        assert_eq!(chemistry(b"LION"), "Lithium-ion");
        assert_eq!(chemistry(&[0; 4]), "Not reported");
    }
}
