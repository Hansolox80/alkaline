//! Dispositivos Plug and Play: enumeração (inclusive fantasmas), propriedades, remoção e restauração.

use crate::core::elevation::enable_privilege;
use crate::core::error::{ApiError, Res};
use crate::core::win::{from_wide, wide};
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
    /// Código de problema do Gerenciador de Dispositivos (0 = nenhum).
    pub problem: u32,
    pub driver_version: Option<String>,
    pub driver_date_ms: Option<u64>,
    /// Última vez em que foi conectado, em ms desde 1970.
    pub last_arrival_ms: Option<u64>,
}

/// Propriedades de `pciprop.h`, ausentes da crate `windows`.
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
    let mut size = 0u32;
    unsafe {
        let r = CM_Get_DevNode_PropertyW(dev, key, &mut ty, None, &mut size, 0);
        if r != CR_BUFFER_SMALL || size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let r = CM_Get_DevNode_PropertyW(dev, key, &mut ty, Some(buf.as_mut_ptr()), &mut size, 0);
        (r == CR_SUCCESS).then_some((ty, buf))
    }
}

fn utf16(buf: &[u8]) -> Vec<u16> {
    buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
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

/// `(status, problema)`; `None` para dispositivos fantasmas.
pub fn status(dev: u32) -> Option<(u32, u32)> {
    let mut st = CM_DEVNODE_STATUS_FLAGS(0);
    let mut pr = CM_PROB(0);
    (unsafe { CM_Get_DevNode_Status(&mut st, &mut pr, dev, 0) } == CR_SUCCESS).then_some((st.0, pr.0))
}

pub fn parent(dev: u32) -> Option<u32> {
    let mut p = 0;
    (unsafe { CM_Get_Parent(&mut p, dev, 0) } == CR_SUCCESS).then_some(p)
}

pub fn instance_id(dev: u32) -> Option<String> {
    let mut b = [0u16; 512];
    (unsafe { CM_Get_Device_IDW(dev, &mut b, 0) } == CR_SUCCESS).then(|| from_wide(&b))
}

/// Estado de energia atual (1 = D0, 4 = D3). Consultar isto não acorda o dispositivo.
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
            .unwrap_or_else(|| "Dispositivo sem nome".into()),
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

/// IDs de instância. `enumerator` filtra por barramento ("USB", "PCI") e inclui fantasmas quando `present` é falso.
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

/// Caminhos de interface (para abrir com CreateFile), junto do ID da instância.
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

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

/// Abre a chave `Enum` ignorando a ACL do SYSTEM, com os privilégios de backup/restauração do Administrador.
fn backup_key(instance_id: &str, for_restore: bool) -> Res<Key> {
    if !enable_privilege("SeBackupPrivilege") || !enable_privilege("SeRestorePrivilege") {
        return Err(ApiError::admin("Salvar e restaurar dispositivos"));
    }
    let path = wide(&format!(r"{ENUM}\{instance_id}"));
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
    Ok(Key(k))
}

/// Exporta o registro do dispositivo para um arquivo hive, usado depois por [`restore`].
pub fn backup(instance_id: &str, file: &Path) -> Res<()> {
    let k = backup_key(instance_id, false)?;
    let _ = std::fs::remove_file(file);
    let f = wide(&file.to_string_lossy());
    unsafe { RegSaveKeyExW(k.0, PCWSTR(f.as_ptr()), None, REG_LATEST_FORMAT).ok()? };
    Ok(())
}

pub fn restore(instance_id: &str, file: &Path) -> Res<()> {
    if !file.exists() {
        return Err(ApiError::new("A cópia de segurança deste dispositivo não existe mais."));
    }
    let k = backup_key(instance_id, true)?;
    let f = wide(&file.to_string_lossy());
    unsafe { RegRestoreKeyW(k.0, PCWSTR(f.as_ptr()), REG_FORCE_RESTORE).ok()? };
    drop(k);
    rescan();
    Ok(())
}

pub fn remove(instance_id: &str) -> Res<()> {
    unsafe {
        let set = InfoSet(SetupDiCreateDeviceInfoList(None, None)?);
        let id = wide(instance_id);
        let mut d = devinfo();
        SetupDiOpenDeviceInfoW(set.0, PCWSTR(id.as_ptr()), None, 0, Some(&mut d))?;
        SetupDiCallClassInstaller(DIF_REMOVE, set.0, Some(&d))?;
    }
    if locate(instance_id, true).is_some() {
        return Err(ApiError::new("O Windows não removeu o dispositivo."));
    }
    Ok(())
}

/// Equivale a "Verificar se há alterações de hardware" no Gerenciador de Dispositivos.
pub fn rescan() {
    unsafe {
        let mut root = 0;
        if CM_Locate_DevNodeW(&mut root, PCWSTR::null(), CM_LOCATE_DEVNODE_NORMAL) == CR_SUCCESS {
            let _ = CM_Reenumerate_DevNode(root, CM_REENUMERATE_NORMAL);
        }
    }
}

/// Texto dos códigos de problema mais comuns do Gerenciador de Dispositivos.
pub fn problem_text(code: u32) -> &'static str {
    match code {
        0 => "Funcionando",
        1 => "Não configurado corretamente: reinstale o driver",
        3 => "Driver corrompido ou memória insuficiente",
        10 => "O dispositivo não conseguiu iniciar",
        12 => "Conflito de recursos com outro dispositivo",
        14 => "Reinicie o PC para concluir a configuração",
        18 => "Reinstale os drivers deste dispositivo",
        19 => "Configuração corrompida no Registro",
        21 => "O Windows está removendo o dispositivo",
        22 => "Desativado pelo usuário",
        24 => "Ausente ou com defeito, ou driver incompleto",
        28 => "Sem driver instalado",
        29 => "Desativado pelo firmware (BIOS)",
        31 => "O Windows não carregou o driver necessário",
        32 => "O serviço do driver está desativado",
        37 => "O driver falhou ao inicializar",
        38 => "Uma versão antiga do driver ainda está na memória: reinicie",
        39 => "Driver corrompido ou ausente",
        41 => "O driver carregou, mas não encontrou o hardware",
        43 => "O dispositivo relatou um problema e foi interrompido",
        45 => "Não está conectado no momento",
        47 => "Preparado para remoção segura",
        48 => "Driver bloqueado por incompatibilidade conhecida",
        52 => "O Windows não conseguiu verificar a assinatura do driver",
        _ => "Problema informado pelo Windows",
    }
}

/// Abre um dispositivo só para consultas (sem acesso de leitura/gravação, dispensa Admin).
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
    fn filetime_para_unix() {
        // 2020-01-01T00:00:00Z
        let v: u64 = (1_577_836_800_000 + 11_644_473_600_000) * 10_000;
        let f = FILETIME { dwLowDateTime: v as u32, dwHighDateTime: (v >> 32) as u32 };
        assert_eq!(filetime_ms(f), Some(1_577_836_800_000));
        assert_eq!(filetime_ms(FILETIME::default()), None);
    }

    #[test]
    fn dispositivo_inexistente() {
        assert!(locate("USB\\VID_FFFF&PID_FFFF\\ALK", true).is_none());
        assert!(describe("USB\\VID_FFFF&PID_FFFF\\ALK").is_none());
    }
}
