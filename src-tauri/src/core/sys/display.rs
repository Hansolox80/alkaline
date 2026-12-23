use crate::core::error::{ApiError, Res};
use crate::core::win::{from_wide, wide};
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
    /// Ex.: `\\.\DISPLAY1`
    pub device: String,
    pub name: String,
    pub adapter: String,
    pub primary: bool,
    pub current: Mode,
    /// Maior frequência anunciada na resolução atual.
    pub max_hz: u32,
    pub native: Option<(u32, u32)>,
    pub rates: Vec<u32>,
    pub hdr: Option<HdrState>,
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
        .map_err(|_| ApiError::new(format!("Monitor {device} não encontrado")))?;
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

/// Frequências acima de 1 Hz disponíveis na resolução dada (0 e 1 significam "padrão do hardware").
pub fn rates_for(modes: &[Mode], width: u32, height: u32) -> Vec<u32> {
    let mut r: Vec<u32> =
        modes.iter().filter(|m| m.width == width && m.height == height && m.hz > 1).map(|m| m.hz).collect();
    r.sort_unstable();
    r.dedup();
    r
}

pub fn monitors() -> Vec<Monitor> {
    let mut out = vec![];
    let hdr = hdr_states();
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
                name: friendly_names()
                    .into_iter()
                    .find(|(d, _)| *d == device)
                    .map(|(_, n)| n)
                    .filter(|n| !n.is_empty())
                    .unwrap_or(name),
                adapter: from_wide(&a.DeviceString),
                primary: a.StateFlags.contains(DISPLAY_DEVICE_PRIMARY_DEVICE),
                max_hz: rates.last().copied().unwrap_or(current.hz).max(current.hz),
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
            return Err(ApiError::new(format!("O monitor recusou {}×{} a {} Hz", mode.width, mode.height, mode.hz)));
        }
        let r = ChangeDisplaySettingsExW(PCWSTR(n.as_ptr()), Some(&d), None, CDS_UPDATEREGISTRY, None);
        if r != DISP_CHANGE_SUCCESSFUL {
            return Err(ApiError::new(format!("O Windows não aplicou o modo de vídeo (código {})", r.0)));
        }
    }
    Ok(())
}

use windows::Win32::Devices::Display::*;

struct Path {
    source: String,
    info: DISPLAYCONFIG_PATH_INFO,
}

fn active_paths() -> Vec<Path> {
    unsafe {
        let (mut np, mut nm) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).is_err() {
            return vec![];
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None)
            .is_err()
        {
            return vec![];
        }
        paths.truncate(np as usize);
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
                (DisplayConfigGetDeviceInfo(&mut s.header) == 0)
                    .then(|| Path { source: from_wide(&s.viewGdiDeviceName), info: p })
            })
            .collect()
    }
}

/// Nome comercial do monitor (EDID), por dispositivo GDI.
fn friendly_names() -> Vec<(String, String)> {
    active_paths()
        .into_iter()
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
                    name = "Tela integrada".into();
                }
                (p.source, name)
            })
        })
        .collect()
}

fn hdr_states() -> Vec<(String, HdrState)> {
    active_paths()
        .into_iter()
        .filter_map(|p| unsafe {
            let mut c = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
            c.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
                size: std::mem::size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32,
                adapterId: p.info.targetInfo.adapterId,
                id: p.info.targetInfo.id,
            };
            (DisplayConfigGetDeviceInfo(&mut c.header) == 0).then(|| {
                // bit 0: suportado; bit 1: ligado
                let bits = c.Anonymous.value;
                let st = match (bits & 1 != 0, bits & 2 != 0) {
                    (_, true) => HdrState::On,
                    (true, false) => HdrState::Off,
                    _ => HdrState::Unsupported,
                };
                (p.source, st)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequencias_da_resolucao_atual() {
        let m = |width, height, hz| Mode { width, height, hz, bpp: 32 };
        let modes = [m(1920, 1080, 60), m(1920, 1080, 165), m(1920, 1080, 165), m(1280, 720, 240), m(1920, 1080, 1)];
        assert_eq!(rates_for(&modes, 1920, 1080), vec![60, 165]);
        assert!(rates_for(&modes, 800, 600).is_empty());
    }
}
