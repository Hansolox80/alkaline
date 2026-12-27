use crate::core::cpuinfo;
use crate::core::error::{ApiError, Res};
#[cfg(test)]
use crate::core::pretend;
use crate::core::win::{from_wide, system_dll};
use crate::i18n::{msg, Key, Text};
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

/// Processor boost: 0 turns the turbo off, 2 is what Windows uses.
pub const PROC_BOOST: &str = "be337238-0d82-4146-a960-4f3749d470c7";
/// Highest clock, in MHz; 0 is no limit. On hybrid CPUs the second one is for the performance cores.
pub const PROC_MAX_CLOCKS: [&str; 2] = ["75b0ae3f-bce0-45a7-8c89-c9611c25e100", "75b0ae3f-bce0-45a7-8c89-c9611c25e101"];
/// How many cores stay awake at least, in %. On hybrid CPUs the second one is for the performance cores.
pub const PROC_MIN_CORES: [&str; 2] = ["0cc5b647-c1df-4637-891a-dec35c318583", "0cc5b647-c1df-4637-891a-dec35c318584"];

pub const SUB_USB: &str = "2a737441-1930-4402-8d77-b2bebba308a3";
/// Selective suspend: 0 off, 1 on.
pub const USB_SUSPEND: &str = "48e6b7a6-50f5-4782-a5d4-53bb8f07e226";
pub const SUB_PCIE: &str = "501a4d13-42af-4429-9fd1-a8218c268e20";
/// Link State Power Management: 0 off, 1 moderate, 2 maximum savings.
pub const PCIE_ASPM: &str = "ee12f906-d277-404b-b6da-e5fa1a576df5";

const SUB_VIDEO: &str = "7516b95f-f776-4464-8c53-06167f40cc99";
/// Brightness of the screen, in %. Windows keeps one for each plan:
/// https://learn.microsoft.com/previous-versions/windows/hardware/design/dn613907(v=vs.85)
const BRIGHTNESS: &str = "aded5e82-b909-4619-9949-f5d71dac0bcb";

const NO_SUBGROUP: &str = "fea3413e-7e05-4911-9a71-700331f1c294";
/// Kind of a plan: 0 power saver, 1 high performance, 2 balanced.
const PERSONALITY: &str = "245d8541-3943-4422-b025-13a784f679b7";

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
    #[cfg(test)]
    if let Some(guid) = pretend::get::<String>("power:active") {
        // Empty = a Windows that doesn't say.
        return parse_guid(&guid).map(|_| guid);
    }
    unsafe {
        let mut p: *mut GUID = std::ptr::null_mut();
        PowerGetActiveScheme(None, &mut p).ok()?;
        let s = fmt_guid(&*p);
        LocalFree(Some(HLOCAL(p as *mut _)));
        Ok(s)
    }
}

/// Switches to a plan. The copy that alkaline makes of a hidden template only starts to exist here.
pub fn set_active(guid: &str) -> Res<()> {
    let g = parse_guid(guid)?;
    if let Some(template) = template_of(guid) {
        if !list().iter().any(|s| s.guid == guid) {
            copy(template, g)?;
        }
        // The person chose how fast the PC works, not another brightness for the screen.
        let now = active().ok().filter(|now| now != guid);
        if let Some((ac, dc)) = now.and_then(|now| read_setting(&now, SUB_VIDEO, BRIGHTNESS).ok()) {
            let _ = write_setting(guid, SUB_VIDEO, BRIGHTNESS, ac, dc);
        }
    }
    #[cfg(test)]
    {
        if pretend::get::<Vec<String>>("power:plans").is_some_and(|plans| !plans.iter().any(|p| p == guid)) {
            return Err(windows::core::Error::from(windows::Win32::Foundation::ERROR_FILE_NOT_FOUND).into());
        }
        if pretend::put("power:active", &guid) {
            return Ok(());
        }
    }
    unsafe { PowerSetActiveScheme(None, Some(&g)).ok()? };
    Ok(())
}

fn copy(template: &str, mut own: GUID) -> Res<()> {
    #[cfg(test)]
    {
        let guid = fmt_guid(&own);
        if let Some(plans) = pretend::get::<Vec<String>>("power:plans") {
            pretend::put("power:plans", &[plans, vec![guid.clone()]].concat());
            for setting in pretend::under(&format!("power:{template}:")) {
                let value: Option<(u32, u32)> = pretend::get(&format!("power:{template}:{setting}"));
                pretend::put(&format!("power:{guid}:{setting}"), &value);
            }
            return Ok(());
        }
        pretend::stop("a power plan");
    }
    let src = parse_guid(template)?;
    let mut dest: *mut GUID = &mut own;
    unsafe { PowerDuplicateScheme(None, &src, &mut dest).ok()? };
    Ok(())
}

fn friendly_name(g: &GUID) -> Option<String> {
    unsafe {
        let mut size = 0u32;
        let _ = PowerReadFriendlyName(None, Some(g), None, None, None, &mut size);
        let mut buf = vec![0u16; (size as usize / 2).max(1)];
        if size == 0
            || PowerReadFriendlyName(None, Some(g), None, None, Some(buf.as_mut_ptr() as *mut _), &mut size).is_err()
        {
            return None;
        }
        Some(from_wide(&buf)).filter(|name| !name.is_empty())
    }
}

pub fn list() -> Vec<Scheme> {
    let cur = active().unwrap_or_default();
    #[cfg(test)]
    if let Some(plans) = pretend::get::<Vec<String>>("power:plans") {
        return plans.into_iter().map(|guid| Scheme { name: guid.clone(), active: guid == cur, guid }).collect();
    }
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
        out.push(Scheme { name: friendly_name(&g).unwrap_or_else(|| guid.clone()), active: guid == cur, guid });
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

/// Templates of Windows that some PCs hide, and that alkaline copies when they are chosen.
const COPIED: [&str; 2] = [HIGH_PERFORMANCE, ULTIMATE];

/// The template of a copy that `set_active` makes. `None` for any other plan.
fn template_of(guid: &str) -> Option<&'static str> {
    COPIED.into_iter().find(|t| copy_of(t).is_ok_and(|c| c == guid))
}

/// The plan that stands for a template: the template itself or, on the PCs that hide it, the copy that `set_active` makes.
pub fn plan_of(template: &str) -> Res<String> {
    Ok(if list().iter().any(|s| s.guid == template) { template.to_string() } else { copy_of(template)? })
}

/// The name of a plan as Windows shows it, also of a copy that doesn't exist yet. Where Windows doesn't even have the
/// template, the name is the one that alkaline gives to the choice.
pub fn name_of(guid: &str) -> Text {
    let template = template_of(guid).unwrap_or(guid);
    let windows = [guid, template].iter().find_map(|g| friendly_name(&parse_guid(g).ok()?));
    windows.map(Text::plain).unwrap_or_else(|| match template {
        HIGH_PERFORMANCE => Key::plan_high.into(),
        ULTIMATE => Key::choice_ultimate.into(),
        BALANCED => Key::choice_balanced.into(),
        _ => Text::plain(guid),
    })
}

/// Deletes a copy created by `set_active`. Any other plan stays as it is.
pub fn drop_copy(guid: &str) {
    if template_of(guid).is_some() {
        #[cfg(test)]
        if let Some(plans) = pretend::get::<Vec<String>>("power:plans") {
            pretend::put("power:plans", &plans.into_iter().filter(|p| p != guid).collect::<Vec<_>>());
            pretend::forget(&format!("power:{guid}:"));
            return;
        }
        #[cfg(test)]
        pretend::stop("a power plan");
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
    #[cfg(test)]
    {
        if let Some(v) = pretend::get(&format!("power:{scheme}:{setting}")) {
            return Ok(v);
        }
        if pretend::get::<Vec<String>>("power:plans").is_some() {
            return Err(windows::core::Error::from(windows::Win32::Foundation::ERROR_FILE_NOT_FOUND).into());
        }
    }
    let (s, g, k) = (parse_guid(scheme)?, parse_guid(sub)?, parse_guid(setting)?);
    let (mut ac, mut dc) = (0, 0);
    unsafe {
        PowerReadACValueIndex(None, Some(&s), Some(&g), Some(&k), &mut ac).ok()?;
        windows::Win32::Foundation::WIN32_ERROR(PowerReadDCValueIndex(None, Some(&s), Some(&g), Some(&k), &mut dc))
            .ok()?;
    }
    Ok((ac, dc))
}

/// The same, of the plan that a change will write to. A copy that doesn't exist yet comes with what its template has, and
/// Windows reads a template even where it hides it.
pub fn upcoming_setting(scheme: &str, sub: &str, setting: &str) -> Res<(u32, u32)> {
    read_setting(scheme, sub, setting).or_else(|e| match template_of(scheme) {
        Some(t) => read_setting(t, sub, setting),
        None => Err(e),
    })
}

/// What the setting has from the factory in a plan of this kind: (plugged in, battery). `None` when Windows doesn't tell.
pub fn default_setting(scheme: &str, sub: &str, setting: &str) -> Option<(u32, u32)> {
    #[cfg(test)]
    if let Some(v) = pretend::get(&format!("power:default:{setting}")) {
        return v;
    }
    // The factory values go by the kind of the plan, and the copies have the one of the plan that they came from.
    let kind = match upcoming_setting(scheme, NO_SUBGROUP, PERSONALITY) {
        Ok((0, _)) => POWER_SAVER,
        Ok((1, _)) => HIGH_PERFORMANCE,
        _ => BALANCED,
    };
    let (p, g, k) = (parse_guid(kind).ok()?, parse_guid(sub).ok()?, parse_guid(setting).ok()?);
    let (mut ac, mut dc) = (0, 0);
    unsafe {
        let r = PowerReadACDefaultIndex(None, &p, Some(&g), &k, &mut ac)
            | PowerReadDCDefaultIndex(None, &p, Some(&g), &k, &mut dc);
        (r == 0).then_some((ac, dc))
    }
}

pub fn write_setting(scheme: &str, sub: &str, setting: &str, ac: u32, dc: u32) -> Res<()> {
    #[cfg(test)]
    if pretend::put(&format!("power:{scheme}:{setting}"), &(ac, dc)) {
        return Ok(());
    }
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
    fn no_known_plan_shows_up_as_an_identifier() {
        let copies = COPIED.map(|t| copy_of(t).unwrap());
        for plan in [BALANCED, HIGH_PERFORMANCE, ULTIMATE, &copies[0], &copies[1]] {
            let name = name_of(plan).to_string();
            assert!(!name.is_empty() && parse_guid(&name).is_err(), "{plan}: {name}");
        }
    }

    /// Each plan has a brightness of its own, and the templates of Windows come with the one of the factory. A plan that the
    /// person already has keeps what the person chose for it.
    #[test]
    fn the_screen_keeps_its_brightness_in_the_copy_of_a_plan() {
        let _windows = crate::core::sys::tweaks::factory_windows();
        let brightness = |plan: &str| format!("power:{plan}:{BRIGHTNESS}");
        let copy = copy_of(ULTIMATE).unwrap();
        pretend::put("power:plans", &[BALANCED, HIGH_PERFORMANCE]);
        pretend::put("power:active", &BALANCED);
        for (plan, value) in [(BALANCED, (60, 35)), (HIGH_PERFORMANCE, (90, 80)), (ULTIMATE, (100, 100))] {
            pretend::put(&brightness(plan), &value);
        }
        set_active(&copy).unwrap();
        assert_eq!((active().unwrap(), read_setting(&copy, SUB_VIDEO, BRIGHTNESS).unwrap()), (copy.clone(), (60, 35)));
        // Chosen again, with the copy already there and another brightness.
        set_active(BALANCED).unwrap();
        pretend::put(&brightness(BALANCED), &(45, 20));
        set_active(&copy).unwrap();
        assert_eq!(read_setting(&copy, SUB_VIDEO, BRIGHTNESS).unwrap(), (45, 20));
        // Choosing the plan that is already in use changes nothing.
        pretend::put(&brightness(&copy), &(70, 70));
        set_active(&copy).unwrap();
        assert_eq!(read_setting(&copy, SUB_VIDEO, BRIGHTNESS).unwrap(), (70, 70));
        set_active(HIGH_PERFORMANCE).unwrap();
        assert_eq!(read_setting(HIGH_PERFORMANCE, SUB_VIDEO, BRIGHTNESS).unwrap(), (90, 80));
        // A PC without a brightness to control.
        pretend::forget(&brightness(HIGH_PERFORMANCE));
        drop_copy(&copy);
        set_active(&copy).unwrap();
        assert_eq!((active().unwrap(), read_setting(&copy, SUB_VIDEO, BRIGHTNESS).unwrap()), (copy, (100, 100)));
    }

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
