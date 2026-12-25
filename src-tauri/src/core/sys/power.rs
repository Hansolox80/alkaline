use crate::core::cpuinfo;
use crate::core::error::{ApiError, Res};
use crate::core::win::{from_wide, system_dll};
use crate::i18n::msg;
use serde::Serialize;
use windows::core::GUID;
use windows::Win32::Foundation::{LocalFree, ERROR_SUCCESS, HLOCAL};
use windows::Win32::System::Power::*;

pub const HIGH_PERFORMANCE: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
pub const BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
pub const POWER_SAVER: &str = "a1841308-3541-4fab-bc81-f71556f20b4a";
pub const ULTIMATE: &str = "e9a42b02-d5df-448d-aa00-03f14749eb61";

pub const SUB_PROCESSOR: &str = "54533251-82be-4824-96c1-47b60b740d00";
pub const PROC_MAX_STATE: &str = "bc5038f7-23e0-4960-96da-33abaf5935ec";
/// Maximum processor state. On hybrid CPUs each class of core has its own; the missing ones give an error when read.
pub const PROC_MAX_STATES: [&str; 3] =
    [PROC_MAX_STATE, "bc5038f7-23e0-4960-96da-33abaf5935ed", "bc5038f7-23e0-4960-96da-33abaf5935ee"];

#[derive(Clone, Debug, Serialize)]
pub struct Scheme {
    pub guid: String,
    pub name: String,
    pub active: bool,
}

pub fn parse_guid(s: &str) -> Res<GUID> {
    let s = s.trim().trim_matches(|c| c == '{' || c == '}');
    if s.len() != 36 {
        return Err(ApiError::invalid(msg::power_bad_guid(s)));
    }
    u128::from_str_radix(&s.replace('-', ""), 16)
        .map(GUID::from_u128)
        .map_err(|_| ApiError::invalid(msg::power_bad_guid(s)))
}

pub fn fmt_guid(g: &GUID) -> String {
    format!("{g:?}").to_lowercase()
}

pub fn active() -> Res<String> {
    unsafe {
        let mut p: *mut GUID = std::ptr::null_mut();
        PowerGetActiveScheme(None, &mut p).ok()?;
        let s = fmt_guid(&*p);
        LocalFree(Some(HLOCAL(p as *mut _)));
        Ok(s)
    }
}

pub fn set_active(guid: &str) -> Res<()> {
    let g = parse_guid(guid)?;
    unsafe { PowerSetActiveScheme(None, Some(&g)).ok()? };
    Ok(())
}

fn friendly_name(g: &GUID) -> String {
    unsafe {
        let mut size = 0u32;
        let _ = PowerReadFriendlyName(None, Some(g), None, None, None, &mut size);
        let mut buf = vec![0u16; (size as usize / 2).max(1)];
        if size == 0
            || PowerReadFriendlyName(None, Some(g), None, None, Some(buf.as_mut_ptr() as *mut _), &mut size).is_err()
        {
            return fmt_guid(g);
        }
        from_wide(&buf)
    }
}

pub fn list() -> Vec<Scheme> {
    let cur = active().unwrap_or_default();
    let mut out = vec![];
    for i in 0..64 {
        let mut g = GUID::zeroed();
        let mut size = 16u32;
        let r =
            unsafe { PowerEnumerate(None, None, None, ACCESS_SCHEME, i, Some(&mut g as *mut _ as *mut u8), &mut size) };
        if r != ERROR_SUCCESS {
            break;
        }
        let guid = fmt_guid(&g);
        out.push(Scheme { name: friendly_name(&g), active: guid == cur, guid });
    }
    out
}

/// Identifier of the copy that alkaline makes of a template. It's always the same: the copy is reused and, when
/// undoing, it can be deleted without being mistaken for one of the person's plans.
pub fn copy_of(template: &str) -> Res<String> {
    let mut g = parse_guid(template)?;
    g.data1 ^= u32::from_be_bytes(*b"alka");
    Ok(fmt_guid(&g))
}

/// Makes sure that the plan exists; on some PCs High Performance comes hidden and has to be duplicated from the
/// template.
pub fn ensure_scheme(template: &str) -> Res<String> {
    let copy = copy_of(template)?;
    if let Some(s) = list().into_iter().find(|s| s.guid == template || s.guid == copy) {
        return Ok(s.guid);
    }
    let (src, mut own) = (parse_guid(template)?, parse_guid(&copy)?);
    let mut dest: *mut GUID = &mut own;
    unsafe { PowerDuplicateScheme(None, &src, &mut dest).ok()? };
    Ok(copy)
}

/// Deletes a copy created by `ensure_scheme`. Any other plan stays as it is.
pub fn drop_copy(guid: &str) {
    if [HIGH_PERFORMANCE, ULTIMATE].iter().any(|t| copy_of(t).is_ok_and(|c| c == guid)) {
        if let Ok(g) = parse_guid(guid) {
            unsafe {
                let _ = PowerDeleteScheme(None, &g);
            }
        }
    }
}

/// Lowest maximum processor state of the plan: (plugged in, battery), in %. On hybrid CPUs, the performance cores have
/// their own setting, which is the one that holds the PC back.
pub fn cpu_cap(scheme: &str) -> Option<(u32, u32)> {
    let hybrid = cpuinfo::topology().e_cores > 0;
    let settings = &PROC_MAX_STATES[..if hybrid { 3 } else { 1 }];
    settings
        .iter()
        .filter_map(|s| read_setting(scheme, SUB_PROCESSOR, s).ok())
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1)))
}

/// (plugged in, battery)
pub fn read_setting(scheme: &str, sub: &str, setting: &str) -> Res<(u32, u32)> {
    let (s, g, k) = (parse_guid(scheme)?, parse_guid(sub)?, parse_guid(setting)?);
    let (mut ac, mut dc) = (0, 0);
    unsafe {
        PowerReadACValueIndex(None, Some(&s), Some(&g), Some(&k), &mut ac).ok()?;
        windows::Win32::Foundation::WIN32_ERROR(PowerReadDCValueIndex(None, Some(&s), Some(&g), Some(&k), &mut dc))
            .ok()?;
    }
    Ok((ac, dc))
}

pub fn write_setting(scheme: &str, sub: &str, setting: &str, ac: u32, dc: u32) -> Res<()> {
    let (s, g, k) = (parse_guid(scheme)?, parse_guid(sub)?, parse_guid(setting)?);
    unsafe {
        PowerWriteACValueIndex(None, &s, Some(&g), Some(&k), ac).ok()?;
        windows::Win32::Foundation::WIN32_ERROR(PowerWriteDCValueIndex(None, &s, Some(&g), Some(&k), dc)).ok()?;
        // Applies the plan again so that the change takes effect immediately.
        if active()? == fmt_guid(&s) {
            PowerSetActiveScheme(None, Some(&s)).ok()?;
        }
    }
    Ok(())
}

/// Power mode of Windows 10/11 (Settings > System > Power), applied on top of the plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerMode {
    Efficiency,
    Balanced,
    Performance,
}

pub fn mode() -> Option<PowerMode> {
    // Exported by powrprof.dll since Windows 10 1709, without a declaration in the public headers.
    type Get = unsafe extern "system" fn(*mut GUID) -> u32;
    let g = unsafe {
        let lib = system_dll("powrprof.dll")?;
        let f: libloading::os::windows::Symbol<Get> = lib.get(b"PowerGetEffectiveOverlayScheme\0").ok()?;
        let mut g = GUID::zeroed();
        (f(&mut g) == 0).then_some(g)?
    };
    match fmt_guid(&g).as_str() {
        "961cc777-2547-4f9d-8174-7d86181b8a7a" => Some(PowerMode::Efficiency),
        "ded574b5-45a0-4f42-8737-46345c09c238" => Some(PowerMode::Performance),
        "00000000-0000-0000-0000-000000000000" | "3af9b8d9-7c97-431d-ad78-34a8bfea439f" => Some(PowerMode::Balanced),
        _ => None,
    }
}

#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PowerStatus {
    pub on_ac: Option<bool>,
    pub has_battery: bool,
    pub battery_percent: Option<u8>,
    pub seconds_left: Option<u32>,
}

pub fn status() -> PowerStatus {
    let mut s = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err() {
        return PowerStatus::default();
    }
    // BatteryFlag: 128 = no battery, 255 = unknown
    let has = s.BatteryFlag != 255 && s.BatteryFlag & 128 == 0;
    PowerStatus {
        on_ac: match s.ACLineStatus {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
        has_battery: has,
        battery_percent: (has && s.BatteryLifePercent <= 100).then_some(s.BatteryLifePercent),
        seconds_left: (has && s.BatteryLifeTime != u32::MAX).then_some(s.BatteryLifeTime),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_there_and_back() {
        for g in [HIGH_PERFORMANCE, BALANCED, POWER_SAVER, ULTIMATE] {
            assert_eq!(fmt_guid(&parse_guid(g).unwrap()), g);
        }
        let copy = copy_of(HIGH_PERFORMANCE).unwrap();
        assert!(copy != HIGH_PERFORMANCE && copy[8..] == HIGH_PERFORMANCE[8..]);
        assert_eq!(copy, copy_of(HIGH_PERFORMANCE).unwrap());
        assert!(parse_guid("xyz").is_err());
        assert!(parse_guid("{381b4222-f694-41f0-9685-ff5bb260df2e}").is_ok());
    }
}
