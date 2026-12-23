//! Leitura e escrita no Registro com valores tipados (sempre na visão de 64 bits).

use super::error::{ApiError, Res};
use super::win::{from_wide, wide};
use serde::{Deserialize, Serialize};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::Registry::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Hive {
    Hkcu,
    Hklm,
    Hkcr,
}

impl Hive {
    fn root(self) -> HKEY {
        match self {
            #[cfg(test)]
            Hive::Hkcu => tests::user_root(),
            #[cfg(not(test))]
            Hive::Hkcu => HKEY_CURRENT_USER,
            Hive::Hklm => HKEY_LOCAL_MACHINE,
            Hive::Hkcr => HKEY_CLASSES_ROOT,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum RegValue {
    Dword(u32),
    Qword(u64),
    Sz(String),
    ExpandSz(String),
    MultiSz(Vec<String>),
    Binary(Vec<u8>),
    /// Tipos raros (REG_NONE, REG_LINK...) preservados byte a byte.
    Other(u32, Vec<u8>),
}

impl RegValue {
    pub fn as_u32(&self) -> Option<u32> {
        match self {
            Self::Dword(v) => Some(*v),
            Self::Qword(v) => u32::try_from(*v).ok(),
            Self::Sz(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Sz(s) | Self::ExpandSz(s) => Some(s),
            _ => None,
        }
    }

    fn decode(kind: u32, data: &[u8]) -> Self {
        let words = || -> Vec<u16> { data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect() };
        match (REG_VALUE_TYPE(kind), data.len()) {
            (REG_DWORD, 4) => Self::Dword(u32::from_le_bytes(data.try_into().unwrap())),
            (REG_QWORD, 8) => Self::Qword(u64::from_le_bytes(data.try_into().unwrap())),
            (REG_SZ, _) => Self::Sz(from_wide(&words())),
            (REG_EXPAND_SZ, _) => Self::ExpandSz(from_wide(&words())),
            (REG_MULTI_SZ, _) => Self::MultiSz(
                words().split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect(),
            ),
            (REG_BINARY, _) => Self::Binary(data.to_vec()),
            _ => Self::Other(kind, data.to_vec()),
        }
    }

    fn encode(&self) -> (u32, Vec<u8>) {
        let w = |s: &str| wide(s).iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>();
        match self {
            Self::Dword(v) => (REG_DWORD.0, v.to_le_bytes().to_vec()),
            Self::Qword(v) => (REG_QWORD.0, v.to_le_bytes().to_vec()),
            Self::Sz(s) => (REG_SZ.0, w(s)),
            Self::ExpandSz(s) => (REG_EXPAND_SZ.0, w(s)),
            Self::MultiSz(v) => {
                let mut d: Vec<u8> = v.iter().flat_map(|s| w(s)).collect();
                d.extend([0, 0]);
                (REG_MULTI_SZ.0, d)
            }
            Self::Binary(b) => (REG_BINARY.0, b.clone()),
            Self::Other(k, b) => (*k, b.clone()),
        }
    }
}

#[cfg(not(test))]
const KEEP: REG_OPEN_CREATE_OPTIONS = REG_OPTION_NON_VOLATILE;
/// O que os testes gravam vive só na memória.
#[cfg(test)]
const KEEP: REG_OPEN_CREATE_OPTIONS = REG_OPTION_VOLATILE;

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn open(hive: Hive, path: &str, access: REG_SAM_FLAGS) -> Res<Option<Key>> {
    let p = wide(path);
    let mut k = HKEY::default();
    let r = unsafe { RegOpenKeyExW(hive.root(), PCWSTR(p.as_ptr()), None, access | KEY_WOW64_64KEY, &mut k) };
    match r {
        ERROR_SUCCESS => Ok(Some(Key(k))),
        ERROR_FILE_NOT_FOUND => Ok(None),
        e => Err(ApiError::from(windows::core::Error::from(e)).context(path)),
    }
}

pub fn exists(hive: Hive, path: &str) -> bool {
    matches!(open(hive, path, KEY_READ), Ok(Some(_)))
}

/// `Ok(None)` quando a chave ou o valor não existem.
pub fn read(hive: Hive, path: &str, name: &str) -> Res<Option<RegValue>> {
    let Some(key) = open(hive, path, KEY_QUERY_VALUE)? else {
        return Ok(None);
    };
    let n = wide(name);
    let mut buf = vec![0u8; 512];
    loop {
        let mut kind = REG_VALUE_TYPE(0);
        let mut len = buf.len() as u32;
        let r = unsafe {
            RegQueryValueExW(key.0, PCWSTR(n.as_ptr()), None, Some(&mut kind), Some(buf.as_mut_ptr()), Some(&mut len))
        };
        match r {
            ERROR_SUCCESS => return Ok(Some(RegValue::decode(kind.0, &buf[..len as usize]))),
            ERROR_MORE_DATA => buf.resize((len as usize).max(buf.len() * 2), 0),
            ERROR_FILE_NOT_FOUND => return Ok(None),
            e => return Err(windows::core::Error::from(e).into()),
        }
    }
}

pub fn read_u32(hive: Hive, path: &str, name: &str) -> Option<u32> {
    read(hive, path, name).ok().flatten()?.as_u32()
}

pub fn read_str(hive: Hive, path: &str, name: &str) -> Option<String> {
    read(hive, path, name).ok().flatten()?.as_str().map(|s| s.trim().to_string())
}

pub fn write(hive: Hive, path: &str, name: &str, value: &RegValue) -> Res<()> {
    let p = wide(path);
    let n = wide(name);
    let (kind, data) = value.encode();
    unsafe {
        let mut k = HKEY::default();
        RegCreateKeyExW(
            hive.root(),
            PCWSTR(p.as_ptr()),
            None,
            PCWSTR::null(),
            KEEP,
            KEY_SET_VALUE | KEY_WOW64_64KEY,
            None,
            &mut k,
            None,
        )
        .ok()?;
        let k = Key(k);
        RegSetValueExW(k.0, PCWSTR(n.as_ptr()), None, REG_VALUE_TYPE(kind), Some(&data)).ok()?;
    }
    Ok(())
}

/// Remover um valor inexistente não é erro.
pub fn delete_value(hive: Hive, path: &str, name: &str) -> Res<()> {
    let Some(key) = open(hive, path, KEY_SET_VALUE)? else {
        return Ok(());
    };
    let n = wide(name);
    match unsafe { RegDeleteValueW(key.0, PCWSTR(n.as_ptr())) } {
        ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
        e => Err(windows::core::Error::from(e).into()),
    }
}

pub fn subkeys(hive: Hive, path: &str) -> Vec<String> {
    let Ok(Some(key)) = open(hive, path, KEY_ENUMERATE_SUB_KEYS) else {
        return vec![];
    };
    let mut out = vec![];
    for i in 0.. {
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        let r = unsafe { RegEnumKeyExW(key.0, i, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None) };
        match r {
            ERROR_SUCCESS => out.push(String::from_utf16_lossy(&buf[..len as usize])),
            ERROR_MORE_DATA => continue,
            _ => break,
        }
    }
    out
}

pub fn values(hive: Hive, path: &str) -> Vec<(String, RegValue)> {
    let Ok(Some(key)) = open(hive, path, KEY_QUERY_VALUE) else {
        return vec![];
    };
    let mut out = vec![];
    let mut data = vec![0u8; 4096];
    let mut i = 0;
    loop {
        let mut name = vec![0u16; 16_384];
        let mut nlen = name.len() as u32;
        let mut dlen = data.len() as u32;
        let mut kind = 0u32;
        let r = unsafe {
            RegEnumValueW(
                key.0,
                i,
                Some(PWSTR(name.as_mut_ptr())),
                &mut nlen,
                None,
                Some(&mut kind),
                Some(data.as_mut_ptr()),
                Some(&mut dlen),
            )
        };
        match r {
            ERROR_SUCCESS => {
                out.push((
                    String::from_utf16_lossy(&name[..nlen as usize]),
                    RegValue::decode(kind, &data[..dlen as usize]),
                ));
                i += 1;
            }
            ERROR_MORE_DATA => data.resize((dlen as usize).max(data.len() * 2), 0),
            ERROR_NO_MORE_ITEMS => break,
            _ => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// O "HKCU" dos testes: uma chave deste processo que o Windows não lê e que some ao sair da conta. Interromper os
    /// testes no meio não deixa nenhum ajuste da pessoa trocado.
    pub fn user_root() -> HKEY {
        static ROOT: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
        let k = ROOT.get_or_init(|| {
            let path = wide(&format!(r"Software\alkaline-testes\{}", std::process::id()));
            let mut k = HKEY::default();
            let r = unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(path.as_ptr()),
                    None,
                    PCWSTR::null(),
                    KEEP,
                    KEY_ALL_ACCESS | KEY_WOW64_64KEY,
                    None,
                    &mut k,
                    None,
                )
            };
            assert_eq!(r, ERROR_SUCCESS, "a chave dos testes não abriu");
            k.0 as isize
        });
        HKEY(*k as _)
    }

    #[test]
    fn os_testes_nao_mexem_nos_ajustes_da_pessoa() {
        const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
        write(Hive::Hkcu, RUN, "alkaline-isolado", &RegValue::Dword(1)).unwrap();
        assert_eq!(read_u32(Hive::Hkcu, RUN, "alkaline-isolado"), Some(1));
        let (p, n) = (wide(RUN), wide("alkaline-isolado"));
        let (path, name) = (PCWSTR(p.as_ptr()), PCWSTR(n.as_ptr()));
        let real = unsafe { RegGetValueW(HKEY_CURRENT_USER, path, name, RRF_RT_ANY, None, None, None) };
        assert_eq!(real, ERROR_FILE_NOT_FOUND);
        delete_value(Hive::Hkcu, RUN, "alkaline-isolado").unwrap();
    }

    #[test]
    fn grava_le_lista_e_apaga() {
        let k = r"Software\alkaline-test\reg";
        let vals = [
            ("d", RegValue::Dword(7)),
            ("q", RegValue::Qword(1 << 40)),
            ("s", RegValue::Sz("ação".into())),
            ("m", RegValue::MultiSz(vec!["a".into(), "b".into()])),
            ("b", RegValue::Binary(vec![1, 2, 3])),
        ];
        for (n, v) in &vals {
            write(Hive::Hkcu, k, n, v).unwrap();
            assert_eq!(read(Hive::Hkcu, k, n).unwrap().as_ref(), Some(v));
        }
        assert_eq!(values(Hive::Hkcu, k).len(), vals.len());
        assert!(subkeys(Hive::Hkcu, r"Software\alkaline-test").contains(&"reg".to_string()));
        for (n, _) in &vals {
            delete_value(Hive::Hkcu, k, n).unwrap();
        }
        delete_value(Hive::Hkcu, k, "d").unwrap();
        assert_eq!(read(Hive::Hkcu, k, "d").unwrap(), None);
        assert_eq!(read(Hive::Hkcu, r"Software\nao-existe-alk", "x").unwrap(), None);
    }

    #[test]
    fn dado_binario_grande() {
        let k = r"Software\alkaline-test\big";
        let v = RegValue::Binary(vec![9; 5000]);
        write(Hive::Hkcu, k, "x", &v).unwrap();
        assert_eq!(read(Hive::Hkcu, k, "x").unwrap(), Some(v));
        delete_value(Hive::Hkcu, k, "x").unwrap();
    }
}
