//! Plug and Play devices: listing (ghosts included), properties, removal and restoring.

use crate::core::elevation::enable_privilege;
use crate::core::error::{ApiError, Res};
use crate::core::providers::gpu::Adapter;
use crate::core::reg::{self, Hive};
use crate::core::win::{from_wide, wide};
use crate::i18n::{msg, Key};
use serde::Serialize;
use std::path::Path;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::*;
use windows::Win32::Foundation::{DEVPROPKEY, FILETIME, HANDLE};
use windows::Win32::System::Registry::*;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub instance_id: String,
    pub name: String,
    pub class: String,
    pub manufacturer: Option<String>,
    pub present: bool,
    /// Problem code from Device Manager (0 = none).
    pub problem: u32,
    pub driver_version: Option<String>,
    pub driver_date_ms: Option<u64>,
    /// Last time it was connected, in ms since 1970.
    pub last_arrival_ms: Option<u64>,
}

/// Properties from `pciprop.h`, missing from the `windows` crate.
pub mod pci {
    use windows::core::GUID;
    use windows::Win32::Foundation::DEVPROPKEY;
    const fn key(pid: u32) -> DEVPROPKEY {
        DEVPROPKEY { fmtid: GUID::from_u128(0x3ab22e31_8264_4b4e_9af5_a8d2d8e33e62), pid }
    }
    pub const DEVICE_TYPE: DEVPROPKEY = key(1);
    pub const BASE_CLASS: DEVPROPKEY = key(3);
    pub const LINK_SPEED: DEVPROPKEY = key(9);
    pub const LINK_WIDTH: DEVPROPKEY = key(10);
    pub const MAX_LINK_SPEED: DEVPROPKEY = key(11);
    pub const MAX_LINK_WIDTH: DEVPROPKEY = key(12);
}

pub struct InfoSet(pub HDEVINFO);
impl Drop for InfoSet {
    fn drop(&mut self) {
        unsafe {
            let _ = SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}

pub fn locate(instance_id: &str, phantom: bool) -> Option<u32> {
    let id = wide(instance_id);
    let mut dev = 0;
    let flags = if phantom { CM_LOCATE_DEVNODE_PHANTOM } else { CM_LOCATE_DEVNODE_NORMAL };
    (unsafe { CM_Locate_DevNodeW(&mut dev, PCWSTR(id.as_ptr()), flags) } == CR_SUCCESS).then_some(dev)
}

fn prop_raw(dev: u32, key: &DEVPROPKEY) -> Option<(DEVPROPTYPE, Vec<u8>)> {
    let mut ty = DEVPROPTYPE(0);
    // Almost everything fits, and is told at once instead of after asking for the size.
    let mut buf = vec![0u8; 256];
    let mut ask = |buf: &mut [u8]| {
        let mut size = buf.len() as u32;
        let r = unsafe { CM_Get_DevNode_PropertyW(dev, key, &mut ty, Some(buf.as_mut_ptr()), &mut size, 0) };
        (r, size as usize)
    };
    let (mut r, mut size) = ask(&mut buf);
    if r == CR_BUFFER_SMALL {
        buf.resize(size, 0);
        (r, size) = ask(&mut buf);
    }
    buf.truncate(size);
    (r == CR_SUCCESS && !buf.is_empty()).then_some((ty, buf))
}

fn utf16(buf: &[u8]) -> Vec<u16> {
    buf.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
}

pub fn prop_str(dev: u32, key: &DEVPROPKEY) -> Option<String> {
    let (ty, b) = prop_raw(dev, key)?;
    (ty == DEVPROP_TYPE_STRING).then(|| from_wide(&utf16(&b))).filter(|s| !s.is_empty())
}

pub fn prop_list(dev: u32, key: &DEVPROPKEY) -> Vec<String> {
    match prop_raw(dev, key) {
        Some((ty, b)) if ty == DEVPROP_TYPE_STRING_LIST => {
            utf16(&b).split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
        }
        _ => vec![],
    }
}

pub fn prop_u32(dev: u32, key: &DEVPROPKEY) -> Option<u32> {
    let (_, b) = prop_raw(dev, key)?;
    match b.len() {
        1 => Some(b[0] as u32),
        4 => Some(u32::from_le_bytes(b.try_into().ok()?)),
        _ => None,
    }
}

pub fn prop_time_ms(dev: u32, key: &DEVPROPKEY) -> Option<u64> {
    let (ty, b) = prop_raw(dev, key)?;
    if ty != DEVPROP_TYPE_FILETIME || b.len() != 8 {
        return None;
    }
    filetime_ms(FILETIME {
        dwLowDateTime: u32::from_le_bytes(b[..4].try_into().ok()?),
        dwHighDateTime: u32::from_le_bytes(b[4..].try_into().ok()?),
    })
}

pub fn filetime_ms(f: FILETIME) -> Option<u64> {
    let v = ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    (v / 10_000).checked_sub(11_644_473_600_000)
}

/// `(status, problem)`; `None` for ghost devices.
pub fn status(dev: u32) -> Option<(u32, u32)> {
    let mut st = CM_DEVNODE_STATUS_FLAGS(0);
    let mut pr = CM_PROB(0);
    (unsafe { CM_Get_DevNode_Status(&mut st, &mut pr, dev, 0) } == CR_SUCCESS).then_some((st.0, pr.0))
}

pub fn parent(dev: u32) -> Option<u32> {
    let mut p = 0;
    (unsafe { CM_Get_Parent(&mut p, dev, 0) } == CR_SUCCESS).then_some(p)
}

/// `DEVPKEY_Device_LastKnownParent`, which Device Manager shows but the Windows headers don't include.
const LAST_KNOWN_PARENT: DEVPROPKEY =
    DEVPROPKEY { fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29), pid: 10 };

/// Device that this one came from. It also works for the ones that are no longer connected.
pub fn parent_id(dev: u32) -> Option<String> {
    prop_str(dev, &DEVPKEY_Device_Parent).or_else(|| prop_str(dev, &LAST_KNOWN_PARENT))
}

/// Hexadecimal code that comes after `tag` in the ID: `code(r"USB\VID_046D&PID_C52B\1", "VID_")` = 0x046D.
pub fn code(id: &str, tag: &str) -> Option<u32> {
    let i = id.find(tag)? + tag.len();
    u32::from_str_radix(id.get(i..i + 4)?, 16).ok()
}

/// Manufacturer from the code that the device reports. The "manufacturer" field of Windows usually only holds the
/// author of the driver.
pub fn vendor(id: &str) -> Option<&'static str> {
    let v = code(id, "VID_").or_else(|| code(id, "VEN_").filter(|_| id.starts_with("PCI")))?;
    let known: &[(&[u32], &str)] = &[
        (&[0x8086, 0x8087], "Intel"),
        (&[0x10DE, 0x0955], "NVIDIA"),
        (&[0x1002, 0x1022, 0x0438], "AMD"),
        (&[0x10EC, 0x0BDA], "Realtek"),
        (&[0x14E4, 0x0A5C], "Broadcom"),
        (&[0x168C, 0x17CB, 0x0CF3], "Qualcomm"),
        (&[0x14C3, 0x0E8D], "MediaTek"),
        (&[0x1B21, 0x174C], "ASMedia"),
        (&[0x144D, 0x04E8], "Samsung"),
        (&[0x15B7, 0x0781], "SanDisk"),
        (&[0x1987], "Phison"),
        (&[0x0951, 0x2646], "Kingston"),
        (&[0x090C], "Silicon Motion"),
        (&[0x05E3], "Genesys Logic"),
        (&[0x058F], "Alcor Micro"),
        (&[0x045E], "Microsoft"),
        (&[0x046D], "Logitech"),
        (&[0x1532], "Razer"),
        (&[0x1B1C], "Corsair"),
        (&[0x1038], "SteelSeries"),
        (&[0x187C], "Alienware"),
        (&[0x413C, 0x1028], "Dell"),
        (&[0x0B05, 0x1043], "ASUS"),
        (&[0x1462, 0x0DB0], "MSI"),
        (&[0x1458, 0x0414], "Gigabyte"),
        (&[0x03F0, 0x103C], "HP"),
        (&[0x17EF, 0x17AA], "Lenovo"),
        (&[0x0D62], "Darfon"),
        (&[0x054C], "Sony"),
        (&[0x057E], "Nintendo"),
        (&[0x2DC8], "8BitDo"),
        (&[0x28DE], "Valve"),
        (&[0x05AC], "Apple"),
        (&[0x18D1], "Google"),
        (&[0x2717], "Xiaomi"),
        (&[0x22B8], "Motorola"),
        (&[0x0403], "FTDI"),
        (&[0x1A86], "WCH"),
        (&[0x10C4], "Silicon Labs"),
        (&[0x2341], "Arduino"),
        (&[0x303A], "Espressif"),
        (&[0x0483], "STMicroelectronics"),
        (&[0x0D8C], "C-Media"),
        (&[0x04F2], "Chicony"),
        (&[0x04CA], "Lite-On"),
    ];
    known.iter().find(|(codes, _)| codes.contains(&v)).map(|k| k.1)
}

/// Service that handles the device, such as `USBHUB3`.
pub fn service(dev: u32) -> Option<String> {
    prop_str(dev, &DEVPKEY_Device_Service)
}

pub fn instance_id(dev: u32) -> Option<String> {
    let mut b = [0u16; 512];
    (unsafe { CM_Get_Device_IDW(dev, &mut b, 0) } == CR_SUCCESS).then(|| from_wide(&b))
}

/// Current power state (1 = D0, 4 = D3). Asking doesn't wake up the device.
pub fn power_state(dev: u32) -> Option<u32> {
    let (_, b) = prop_raw(dev, &DEVPKEY_Device_PowerData)?;
    // CM_POWER_DATA { PD_Size, PD_MostRecentPowerState, ... }
    Some(u32::from_le_bytes(b.get(4..8)?.try_into().ok()?))
}

pub fn describe(instance_id: &str) -> Option<Device> {
    let live = locate(instance_id, false);
    let dev = live.or_else(|| locate(instance_id, true))?;
    let st = live.and_then(status);
    Some(Device {
        name: prop_str(dev, &DEVPKEY_Device_FriendlyName)
            .or_else(|| prop_str(dev, &DEVPKEY_Device_DeviceDesc))
            .or_else(|| prop_str(dev, &DEVPKEY_Device_BusReportedDeviceDesc))
            .unwrap_or_else(|| msg::device_unnamed().to_string()),
        class: prop_str(dev, &DEVPKEY_Device_Class).unwrap_or_default(),
        manufacturer: prop_str(dev, &DEVPKEY_Device_Manufacturer),
        present: st.is_some(),
        problem: st.map(|s| s.1).unwrap_or(0),
        driver_version: prop_str(dev, &DEVPKEY_Device_DriverVersion),
        driver_date_ms: prop_time_ms(dev, &DEVPKEY_Device_DriverDate),
        last_arrival_ms: prop_time_ms(dev, &DEVPKEY_Device_LastArrivalDate),
        instance_id: instance_id.to_string(),
    })
}

/// Instance IDs. `enumerator` filters by bus ("USB", "PCI"), and ghosts are included when `present` is false.
pub fn instance_ids(enumerator: Option<&str>, class: Option<&GUID>, present: bool) -> Vec<String> {
    let en = enumerator.map(wide);
    let mut flags = SETUP_DI_GET_CLASS_DEVS_FLAGS(0);
    if class.is_none() {
        flags |= DIGCF_ALLCLASSES;
    }
    if present {
        flags |= DIGCF_PRESENT;
    }
    let mut out = vec![];
    unsafe {
        let ptr = en.as_ref().map(|e| PCWSTR(e.as_ptr())).unwrap_or(PCWSTR::null());
        let Ok(set) = SetupDiGetClassDevsW(class.map(|c| c as *const GUID), ptr, None, flags) else {
            return out;
        };
        let set = InfoSet(set);
        for i in 0.. {
            let mut d = devinfo();
            if SetupDiEnumDeviceInfo(set.0, i, &mut d).is_err() {
                break;
            }
            let mut buf = [0u16; 512];
            if SetupDiGetDeviceInstanceIdW(set.0, &d, Some(&mut buf), None).is_ok() {
                out.push(from_wide(&buf));
            }
        }
    }
    out
}

fn devinfo() -> SP_DEVINFO_DATA {
    SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() }
}

/// Interface paths (to open with CreateFile), next to the instance ID.
pub fn interfaces(class: &GUID) -> Vec<(String, String)> {
    let mut out = vec![];
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(Some(class), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE)
        else {
            return out;
        };
        let set = InfoSet(set);
        for i in 0.. {
            let mut itf = SP_DEVICE_INTERFACE_DATA {
                cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInterfaces(set.0, None, class, i, &mut itf).is_err() {
                break;
            }
            let mut need = 0;
            let _ = SetupDiGetDeviceInterfaceDetailW(set.0, &itf, None, 0, Some(&mut need), None);
            if need < 8 {
                continue;
            }
            let mut buf = vec![0u64; (need as usize).div_ceil(8)];
            let det = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*det).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            let mut d = devinfo();
            if SetupDiGetDeviceInterfaceDetailW(set.0, &itf, Some(det), need, None, Some(&mut d)).is_err() {
                continue;
            }
            let path = std::ptr::addr_of!((*det).DevicePath) as *const u16;
            let path = PCWSTR(path).to_string().unwrap_or_default();
            let mut id = [0u16; 512];
            let _ = SetupDiGetDeviceInstanceIdW(set.0, &d, Some(&mut id), None);
            out.push((path, from_wide(&id)));
        }
    }
    out
}

const ENUM: &str = r"SYSTEM\CurrentControlSet\Enum";
const CLASS: &str = r"SYSTEM\CurrentControlSet\Control\Class";
/// Asks Windows to install the driver again on the next connection.
const CONFIGFLAG_REINSTALL: u32 = 0x20;

struct OpenKey(HKEY);
impl Drop for OpenKey {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

/// Opens a system key ignoring the ACL of SYSTEM, with the Administrator's backup/restore privileges.
fn backup_key(path: &str, for_restore: bool) -> Res<OpenKey> {
    if !enable_privilege("SeBackupPrivilege") || !enable_privilege("SeRestorePrivilege") {
        return Err(ApiError::admin(Key::device_backup));
    }
    #[cfg(test)]
    if for_restore {
        crate::core::pretend::stop("a device");
    }
    let path = wide(path);
    let mut k = HKEY::default();
    unsafe {
        let r = if for_restore {
            RegCreateKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(path.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_BACKUP_RESTORE,
                KEY_ALL_ACCESS,
                None,
                &mut k,
                None,
            )
        } else {
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(path.as_ptr()),
                Some(REG_OPTION_BACKUP_RESTORE.0),
                KEY_READ,
                &mut k,
            )
        };
        r.ok()?;
    }
    Ok(OpenKey(k))
}

fn save_key(path: &str, file: &Path) -> Res<()> {
    let k = backup_key(path, false)?;
    let _ = std::fs::remove_file(file);
    let f = wide(&file.to_string_lossy());
    unsafe { RegSaveKeyExW(k.0, PCWSTR(f.as_ptr()), None, REG_LATEST_FORMAT).ok()? };
    Ok(())
}

fn load_key(path: &str, file: &Path) -> Res<()> {
    #[cfg(test)]
    crate::core::pretend::stop("a device");
    let k = backup_key(path, true)?;
    let f = wide(&file.to_string_lossy());
    unsafe { RegRestoreKeyW(k.0, PCWSTR(f.as_ptr()), REG_FORCE_RESTORE).ok()? };
    Ok(())
}

/// Driver key of the device inside `Control\Class`: "{guid}\0007".
pub fn driver_key(instance_id: &str) -> Option<String> {
    let d = reg::read_str(Hive::Hklm, &format!(r"{ENUM}\{instance_id}"), "Driver")?;
    Some(format!(r"{CLASS}\{d}"))
}

fn driver_file(file: &Path) -> std::path::PathBuf {
    file.with_extension("driver")
}

/// Exports the device's registry data and the settings of its driver to files that [`restore`] uses later.
pub fn backup(instance_id: &str, file: &Path) -> Res<()> {
    save_key(&format!(r"{ENUM}\{instance_id}"), file)?;
    let extra = driver_file(file);
    let _ = std::fs::remove_file(&extra);
    if let Some(k) = driver_key(instance_id).filter(|k| reg::exists(Hive::Hklm, k)) {
        save_key(&k, &extra)?;
    }
    Ok(())
}

pub fn restore(instance_id: &str, file: &Path) -> Res<()> {
    if !file.exists() {
        return Err(ApiError::new(msg::device_no_backup()));
    }
    #[cfg(test)]
    crate::core::pretend::stop("a device");
    let path = format!(r"{ENUM}\{instance_id}");
    load_key(&path, file)?;
    let extra = driver_file(file);
    let driver = driver_key(instance_id);
    match driver.filter(|_| extra.exists()) {
        // The number may have gone to another device; in that case Windows reinstalls the driver by itself.
        Some(k) if !reg::exists(Hive::Hklm, &k) => load_key(&k, &extra)?,
        _ => {
            let k = backup_key(&path, true)?;
            let flags = reg::read_u32(Hive::Hklm, &path, "ConfigFlags").unwrap_or(0) | CONFIGFLAG_REINSTALL;
            let name = wide("ConfigFlags");
            unsafe { RegSetValueExW(k.0, PCWSTR(name.as_ptr()), None, REG_DWORD, Some(&flags.to_le_bytes())).ok()? };
        }
    }
    rescan();
    Ok(())
}

pub fn remove(instance_id: &str) -> Res<()> {
    #[cfg(test)]
    crate::core::pretend::stop("a device");
    unsafe {
        let set = InfoSet(SetupDiCreateDeviceInfoList(None, None)?);
        let id = wide(instance_id);
        let mut d = devinfo();
        SetupDiOpenDeviceInfoW(set.0, PCWSTR(id.as_ptr()), None, 0, Some(&mut d))?;
        SetupDiCallClassInstaller(DIF_REMOVE, set.0, Some(&d))?;
    }
    if locate(instance_id, true).is_some() {
        return Err(ApiError::new(msg::device_not_removed()));
    }
    Ok(())
}

/// Same as "Scan for hardware changes" in Device Manager.
pub fn rescan() {
    #[cfg(test)]
    crate::core::pretend::stop("the list of devices");
    unsafe {
        let mut root = 0;
        if CM_Locate_DevNodeW(&mut root, PCWSTR::null(), CM_LOCATE_DEVNODE_NORMAL) == CR_SUCCESS {
            let _ = CM_Reenumerate_DevNode(root, CM_REENUMERATE_ASYNCHRONOUS);
        }
    }
}

/// Physical device that the entry belongs to. The parts of a device share the same code. `None` for what belongs to the
/// PC itself.
pub fn container(dev: u32) -> Option<GUID> {
    const PC: GUID = GUID::from_u128(0x00000000_0000_0000_ffff_ffffffffffff);
    let (ty, b) = prop_raw(dev, &DEVPKEY_Device_ContainerId)?;
    if ty != DEVPROP_TYPE_GUID || b.len() != 16 {
        return None;
    }
    let n = |r: std::ops::Range<usize>| b[r].iter().rev().fold(0u32, |a, x| (a << 8) | *x as u32);
    let g = GUID::from_values(n(0..4), n(4..6) as u16, n(6..8) as u16, b[8..16].try_into().ok()?);
    (g != PC && g != GUID::zeroed()).then_some(g)
}

/// With Resizable BAR active, Windows reserves a range the size of the VRAM; without it, only 256 MB.
pub fn resizable_bar(a: &Adapter) -> Option<bool> {
    const CLASSIC: u64 = 256 << 20;
    if a.integrated || a.dedicated_bytes <= CLASSIC {
        return None;
    }
    largest_memory(locate(a.instance_id.as_deref()?, false)?).map(|range| range > CLASSIC)
}

/// Largest memory range that Windows reserved for the device, in bytes. It doesn't wake up the device.
pub fn largest_memory(dev: u32) -> Option<u64> {
    let mut best = None;
    unsafe {
        let mut conf = 0;
        if CM_Get_First_Log_Conf(Some(&mut conf), dev, ALLOC_LOG_CONF) != CR_SUCCESS {
            return None;
        }
        for kind in [ResType_Mem, ResType_MemLarge] {
            let mut cur = conf;
            loop {
                let mut next = 0;
                let found = CM_Get_Next_Res_Des(&mut next, cur, kind, None, 0) == CR_SUCCESS;
                if cur != conf {
                    CM_Free_Res_Des_Handle(cur);
                }
                if !found {
                    break;
                }
                cur = next;
                let mut size = 0;
                if CM_Get_Res_Des_Data_Size(&mut size, cur, 0) != CR_SUCCESS {
                    continue;
                }
                let mut buf = vec![0u8; size as usize];
                if CM_Get_Res_Des_Data(cur, buf.as_mut_ptr().cast(), size, 0) == CR_SUCCESS {
                    // MEM_DES and MEM_LARGE_DES start the same way: count, type, first and last address.
                    let at = |i: usize| buf.get(i..i + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap_or_default()));
                    if let (Some(first), Some(last)) = (at(8), at(16)) {
                        best = best.max(last.checked_sub(first).map(|n| n + 1));
                    }
                }
            }
        }
        CM_Free_Log_Conf_Handle(conf);
    }
    best
}

/// Name that the device reported when it was connected.
pub fn bus_name(dev: u32) -> Option<String> {
    prop_str(dev, &DEVPKEY_Device_BusReportedDeviceDesc)
}

/// Where it's connected: "Port_#0003.Hub_#0001" for a USB device. Windows remembers it after the device leaves.
pub fn location(instance_id: &str) -> Option<String> {
    let dev = locate(instance_id, false).or_else(|| locate(instance_id, true))?;
    prop_str(dev, &DEVPKEY_Device_LocationInfo)
}

/// Serial port of the entry: 3 for "COM3".
pub fn com_port(instance_id: &str) -> Option<u32> {
    let key = format!(r"{ENUM}\{instance_id}\Device Parameters");
    reg::read_str(Hive::Hklm, &key, "PortName")?.strip_prefix("COM")?.parse().ok()
}

/// Text of Device Manager's most common problem codes.
pub fn problem_text(code: u32) -> Key {
    match code {
        0 => Key::device_ok,
        1 => Key::device_code_1,
        3 => Key::device_code_3,
        10 => Key::device_code_10,
        12 => Key::device_code_12,
        14 => Key::device_code_14,
        18 => Key::device_code_18,
        19 => Key::device_code_19,
        21 => Key::device_code_21,
        22 => Key::device_code_22,
        24 => Key::device_code_24,
        28 => Key::device_code_28,
        29 => Key::device_code_29,
        31 => Key::device_code_31,
        32 => Key::device_code_32,
        37 => Key::device_code_37,
        38 => Key::device_code_38,
        39 => Key::device_code_39,
        41 => Key::device_code_41,
        43 => Key::device_code_43,
        45 => Key::device_code_45,
        47 => Key::device_code_47,
        48 => Key::device_code_48,
        52 => Key::device_code_52,
        _ => Key::device_code_other,
    }
}

/// Opens a device only for queries (without read/write access, Administrator isn't needed).
pub fn open_query(path: &str) -> Res<crate::core::win::Handle> {
    open(path, 0)
}

pub fn open(path: &str, access: u32) -> Res<crate::core::win::Handle> {
    use windows::Win32::Storage::FileSystem::*;
    let p = wide(path);
    let h: HANDLE = unsafe {
        CreateFileW(
            PCWSTR(p.as_ptr()),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )?
    };
    Ok(crate::core::win::Handle(h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filetime_to_unix() {
        // 2020-01-01T00:00:00Z
        let v: u64 = (1_577_836_800_000 + 11_644_473_600_000) * 10_000;
        let f = FILETIME { dwLowDateTime: v as u32, dwHighDateTime: (v >> 32) as u32 };
        assert_eq!(filetime_ms(f), Some(1_577_836_800_000));
        assert_eq!(filetime_ms(FILETIME::default()), None);
    }

    #[test]
    fn a_device_that_does_not_exist() {
        assert!(locate("USB\\VID_FFFF&PID_FFFF\\ALK", true).is_none());
        assert!(describe("USB\\VID_FFFF&PID_FFFF\\ALK").is_none());
    }
}
