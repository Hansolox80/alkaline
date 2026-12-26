use crate::core::error::{ApiError, Res};
use crate::core::win::{from_wide, wide};
use crate::i18n::msg;
use serde::{Deserialize, Serialize};
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    pub bpp: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Monitor {
    /// Such as `\\.\DISPLAY1`
    pub device: String,
    pub name: String,
    pub adapter: String,
    pub primary: bool,
    pub current: Mode,
    /// Highest refresh rate advertised at the current resolution.
    pub max_hz: u32,
    /// The rate that Windows rises to by itself when something moves ("Dynamic" in its settings). `current` then holds
    /// the lower one, which is the one that programs see.
    pub dynamic_hz: Option<u32>,
    pub native: Option<(u32, u32)>,
    pub rates: Vec<u32>,
    pub hdr: Option<HdrState>,
}

impl Monitor {
    /// Highest rate in use, which is the one that limits games.
    pub fn top_hz(&self) -> u32 {
        self.dynamic_hz.unwrap_or(0).max(self.current.hz)
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HdrState {
    Unsupported,
    Off,
    On,
}

fn devmode() -> DEVMODEW {
    DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() }
}

fn to_mode(d: &DEVMODEW) -> Mode {
    Mode { width: d.dmPelsWidth, height: d.dmPelsHeight, hz: d.dmDisplayFrequency, bpp: d.dmBitsPerPel }
}

pub fn current_mode(device: &str) -> Res<Mode> {
    let n = wide(device);
    let mut d = devmode();
    unsafe { EnumDisplaySettingsW(PCWSTR(n.as_ptr()), ENUM_CURRENT_SETTINGS, &mut d) }
        .ok()
        .map_err(|_| ApiError::new(msg::display_not_found(device)))?;
    Ok(to_mode(&d))
}

pub fn all_modes(device: &str) -> Vec<Mode> {
    let n = wide(device);
    let mut out: Vec<Mode> = vec![];
    let mut d = devmode();
    let mut i = 0;
    while unsafe { EnumDisplaySettingsW(PCWSTR(n.as_ptr()), ENUM_DISPLAY_SETTINGS_MODE(i), &mut d) }.as_bool() {
        let m = to_mode(&d);
        if !out.contains(&m) {
            out.push(m);
        }
        i += 1;
    }
    out
}

/// Refresh rates above 1 Hz available at the given resolution (0 and 1 mean "the hardware's default").
pub fn rates_for(modes: &[Mode], width: u32, height: u32) -> Vec<u32> {
    let mut r: Vec<u32> =
        modes.iter().filter(|m| m.width == width && m.height == height && m.hz > 1).map(|m| m.hz).collect();
    r.sort_unstable();
    r.dedup();
    r
}

pub fn monitors() -> Vec<Monitor> {
    let mut out = vec![];
    let paths = active_paths();
    let (names, hdr) = (friendly_names(&paths), hdr_states(&paths));
    unsafe {
        let mut i = 0;
        loop {
            let mut a = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
            if !EnumDisplayDevicesW(PCWSTR::null(), i, &mut a, 0).as_bool() {
                break;
            }
            i += 1;
            if !a.StateFlags.contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP) {
                continue;
            }
            let device = from_wide(&a.DeviceName);
            let mut m = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
            let name = if EnumDisplayDevicesW(PCWSTR(a.DeviceName.as_ptr()), 0, &mut m, EDD_GET_DEVICE_INTERFACE_NAME)
                .as_bool()
            {
                from_wide(&m.DeviceString)
            } else {
                String::new()
            };
            let Ok(current) = current_mode(&device) else {
                continue;
            };
            let modes = all_modes(&device);
            let rates = rates_for(&modes, current.width, current.height);
            out.push(Monitor {
                name: names.iter().find(|(d, n)| *d == device && !n.is_empty()).map(|(_, n)| n.clone()).unwrap_or(name),
                adapter: from_wide(&a.DeviceString),
                primary: a.StateFlags.contains(DISPLAY_DEVICE_PRIMARY_DEVICE),
                max_hz: rates.last().copied().unwrap_or(current.hz).max(current.hz),
                dynamic_hz: paths.iter().find(|p| p.source == device).and_then(|p| p.dynamic_hz),
                native: modes.iter().map(|m| (m.width, m.height)).max_by_key(|(w, h)| *w as u64 * *h as u64),
                rates,
                hdr: hdr.iter().find(|(d, _)| *d == device).map(|(_, h)| *h),
                current,
                device,
            });
        }
    }
    out
}

pub fn set_mode(device: &str, mode: Mode) -> Res<()> {
    #[cfg(test)]
    crate::core::pretend::stop("the screen");
    let n = wide(device);
    let mut d = devmode();
    unsafe {
        let _ = EnumDisplaySettingsW(PCWSTR(n.as_ptr()), ENUM_CURRENT_SETTINGS, &mut d);
        d.dmPelsWidth = mode.width;
        d.dmPelsHeight = mode.height;
        d.dmDisplayFrequency = mode.hz;
        d.dmBitsPerPel = mode.bpp;
        d.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY | DM_BITSPERPEL;
        let test = ChangeDisplaySettingsExW(PCWSTR(n.as_ptr()), Some(&d), None, CDS_TEST, None);
        if test != DISP_CHANGE_SUCCESSFUL {
            return Err(ApiError::new(msg::display_refused(mode.width, mode.height, mode.hz)));
        }
        let r = ChangeDisplaySettingsExW(PCWSTR(n.as_ptr()), Some(&d), None, CDS_UPDATEREGISTRY, None);
        if r != DISP_CHANGE_SUCCESSFUL {
            return Err(ApiError::new(msg::display_failed(r.0)));
        }
    }
    Ok(())
}

use windows::Win32::Devices::Display::*;

struct Path {
    source: String,
    info: DISPLAYCONFIG_PATH_INFO,
    dynamic_hz: Option<u32>,
}

/// Flag of a path whose rate rises and falls by itself. Only filled in for callers that say they know about it.
const PATH_BOOST_REFRESH_RATE: u32 = 0x10;

fn query_paths(
    flags: QUERY_DISPLAY_CONFIG_FLAGS,
) -> Option<(Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>)> {
    unsafe {
        let (mut np, mut nm) = (0, 0);
        GetDisplayConfigBufferSizes(flags, &mut np, &mut nm).ok().ok()?;
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        QueryDisplayConfig(flags, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None).ok().ok()?;
        paths.truncate(np as usize);
        modes.truncate(nm as usize);
        Some((paths, modes))
    }
}

/// Rate of the signal that leaves the graphics card, when Windows changes the rate of the programs by itself.
fn dynamic_hz(p: &DISPLAYCONFIG_PATH_INFO, modes: &[DISPLAYCONFIG_MODE_INFO]) -> Option<u32> {
    if p.flags & PATH_BOOST_REFRESH_RATE == 0 {
        return None;
    }
    let m = modes.get(unsafe { p.targetInfo.Anonymous.modeInfoIdx } as usize)?;
    if m.infoType != DISPLAYCONFIG_MODE_INFO_TYPE_TARGET {
        return None;
    }
    let f = unsafe { m.Anonymous.targetMode }.targetVideoSignalInfo.vSyncFreq;
    (f.Denominator > 0).then(|| (f64::from(f.Numerator) / f64::from(f.Denominator)).round() as u32)
}

fn active_paths() -> Vec<Path> {
    // Windows 10 refuses the flag of the dynamic rate, which only exists since Windows 11.
    let Some((paths, modes)) = query_paths(QDC_ONLY_ACTIVE_PATHS | QDC_VIRTUAL_REFRESH_RATE_AWARE)
        .or_else(|| query_paths(QDC_ONLY_ACTIVE_PATHS))
    else {
        return vec![];
    };
    unsafe {
        paths
            .into_iter()
            .filter_map(|p| {
                let mut s = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
                s.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: p.sourceInfo.adapterId,
                    id: p.sourceInfo.id,
                };
                (DisplayConfigGetDeviceInfo(&mut s.header) == 0).then(|| Path {
                    source: from_wide(&s.viewGdiDeviceName),
                    dynamic_hz: dynamic_hz(&p, &modes),
                    info: p,
                })
            })
            .collect()
    }
}

/// Commercial name of the monitor (EDID), by GDI device.
fn friendly_names(paths: &[Path]) -> Vec<(String, String)> {
    paths
        .iter()
        .filter_map(|p| unsafe {
            let mut t = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            t.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                adapterId: p.info.targetInfo.adapterId,
                id: p.info.targetInfo.id,
            };
            (DisplayConfigGetDeviceInfo(&mut t.header) == 0).then(|| {
                let mut name = from_wide(&t.monitorFriendlyDeviceName);
                if name.is_empty() && t.outputTechnology == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
                    || name.is_empty() && t.outputTechnology == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
                {
                    name = msg::display_built_in().to_string();
                }
                (p.source.clone(), name)
            })
        })
        .collect()
}

fn hdr_states(paths: &[Path]) -> Vec<(String, HdrState)> {
    paths
        .iter()
        .filter_map(|p| unsafe {
            let mut c = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
            c.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
                size: std::mem::size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32,
                adapterId: p.info.targetInfo.adapterId,
                id: p.info.targetInfo.id,
            };
            (DisplayConfigGetDeviceInfo(&mut c.header) == 0).then(|| {
                // bit 0: supported; bit 1: on
                let bits = c.Anonymous.value;
                let st = match (bits & 1 != 0, bits & 2 != 0) {
                    (_, true) => HdrState::On,
                    (true, false) => HdrState::Off,
                    _ => HdrState::Unsupported,
                };
                (p.source.clone(), st)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_rates_of_the_current_resolution() {
        let m = |width, height, hz| Mode { width, height, hz, bpp: 32 };
        let modes = [m(1920, 1080, 60), m(1920, 1080, 165), m(1920, 1080, 165), m(1280, 720, 240), m(1920, 1080, 1)];
        assert_eq!(rates_for(&modes, 1920, 1080), vec![60, 165]);
        assert!(rates_for(&modes, 800, 600).is_empty());
    }

    #[test]
    fn the_dynamic_rate_comes_from_the_signal() {
        let mut path = DISPLAYCONFIG_PATH_INFO::default();
        path.targetInfo.Anonymous.modeInfoIdx = 1;
        let mut target =
            DISPLAYCONFIG_MODE_INFO { infoType: DISPLAYCONFIG_MODE_INFO_TYPE_TARGET, ..Default::default() };
        target.Anonymous.targetMode.targetVideoSignalInfo.vSyncFreq =
            DISPLAYCONFIG_RATIONAL { Numerator: 119_982, Denominator: 1000 };
        let modes = [DISPLAYCONFIG_MODE_INFO::default(), target];
        // Without the flag, the rate is fixed.
        assert_eq!(dynamic_hz(&path, &modes), None);
        path.flags = PATH_BOOST_REFRESH_RATE | 1;
        assert_eq!(dynamic_hz(&path, &modes), Some(120));
        // An index that points to nothing or to a source.
        path.targetInfo.Anonymous.modeInfoIdx = 9;
        assert_eq!(dynamic_hz(&path, &modes), None);
        path.targetInfo.Anonymous.modeInfoIdx = 0;
        assert_eq!(dynamic_hz(&path, &modes), None);
    }
}
