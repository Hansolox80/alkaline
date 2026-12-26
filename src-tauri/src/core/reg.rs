//! Reads and writes typed values in the registry (always in the 64-bit view).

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

    /// As people write it.
    pub fn name(self) -> &'static str {
        match self {
            Hive::Hkcu => "HKCU",
            Hive::Hklm => "HKLM",
            Hive::Hkcr => "HKCR",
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
    /// Rare types (REG_NONE, REG_LINK...) kept byte for byte.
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
        let words =
            || -> Vec<u16> { data.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect() };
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

    /// What programs understand from a value that is kept byte for byte.
    pub fn meaning(&self) -> Self {
        match self {
            Self::Other(kind, data) => Self::decode(*kind, data),
            v => v.clone(),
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
/// What the tests write lives only in memory.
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
        e => Err(ApiError::from(windows::core::Error::from(e)).context(crate::i18n::Text::plain(path))),
    }
}

pub fn exists(hive: Hive, path: &str) -> bool {
    matches!(open(hive, path, KEY_READ), Ok(Some(_)))
}

/// The first part of `path` that doesn't exist: the key that writing in it would create, with the ones below.
pub fn missing(hive: Hive, path: &str) -> Option<String> {
    // Outside of `HKCU` the tests create nothing.
    #[cfg(test)]
    if hive != Hive::Hkcu {
        return None;
    }
    let ends = path.match_indices('\\').map(|(i, _)| i).chain([path.len()]);
    ends.map(|i| &path[..i]).find(|p| matches!(open(hive, p, KEY_READ), Ok(None))).map(Into::into)
}

/// Removes `path` and the keys above it, up to `top`, while there is nothing inside.
pub fn remove_empty(hive: Hive, path: &str, top: &str) {
    #[cfg(test)]
    if hive != Hive::Hkcu {
        return;
    }
    let mut p = path;
    while p.len() >= top.len() && is_empty(hive, p) {
        let key = wide(p);
        if unsafe { RegDeleteKeyExW(hive.root(), PCWSTR(key.as_ptr()), KEY_WOW64_64KEY.0, None) } != ERROR_SUCCESS {
            return;
        }
        let Some((above, _)) = p.rsplit_once('\\') else { return };
        p = above;
    }
}

fn is_empty(hive: Hive, path: &str) -> bool {
    let Ok(Some(key)) = open(hive, path, KEY_READ) else { return false };
    let (mut keys, mut values) = (0, 0);
    let r = unsafe {
        RegQueryInfoKeyW(
            key.0,
            None,
            None,
            None,
            Some(&mut keys),
            None,
            None,
            Some(&mut values),
            None,
            None,
            None,
            None,
        )
    };
    r == ERROR_SUCCESS && keys == 0 && values == 0
}

/// Outside of `HKCU`, which has a key of its own, what the tests write stays in memory.
#[cfg(test)]
fn pretended(hive: Hive, path: &str, name: &str) -> Option<String> {
    // The name of a value may be the path of a file, and must not look like a key inside of a key.
    (hive != Hive::Hkcu).then(|| format!(r"reg:{hive:?}\{path}\{}", name.replace('\\', "|")))
}

/// `Ok(None)` when the key or the value doesn't exist.
pub fn read(hive: Hive, path: &str, name: &str) -> Res<Option<RegValue>> {
    Ok(read_exact(hive, path, name)?.map(|v| v.meaning()))
}

/// To give back later: a value that `write` would leave different by some byte, such as a text without the zero at the
/// end, comes as `Other`.
pub fn read_exact(hive: Hive, path: &str, name: &str) -> Res<Option<RegValue>> {
    #[cfg(test)]
    if let Some(v) = pretended(hive, path, name).and_then(|k| super::pretend::get(&k)) {
        return Ok(v);
    }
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
            ERROR_SUCCESS => {
                let raw = &buf[..len as usize];
                let v = RegValue::decode(kind.0, raw);
                let same = v.encode() == (kind.0, raw.to_vec());
                return Ok(Some(if same { v } else { RegValue::Other(kind.0, raw.to_vec()) }));
            }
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
    #[cfg(test)]
    if pretended(hive, path, name).is_some_and(|k| super::pretend::put(&k, &Some(value))) {
        return Ok(());
    }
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

/// Removing a value that doesn't exist is not an error.
pub fn delete_value(hive: Hive, path: &str, name: &str) -> Res<()> {
    #[cfg(test)]
    if pretended(hive, path, name).is_some_and(|k| super::pretend::put(&k, &None::<RegValue>)) {
        return Ok(());
    }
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
    #[cfg(test)]
    {
        // A key that a test wrote has only what the test wrote. The names come in lower case.
        let all = pretended(hive, path, "").map(|k| super::pretend::under(&k)).unwrap_or_default();
        let mut made: Vec<String> = all.iter().filter_map(|k| k.split_once('\\')).map(|(k, _)| k.into()).collect();
        made.dedup();
        if !made.is_empty() {
            return made;
        }
    }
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
    #[cfg(test)]
    {
        let all = pretended(hive, path, "").map(|k| super::pretend::under(&k)).unwrap_or_default();
        let one = |n: &String| Some((n.replace('|', r"\"), read(hive, path, n).ok()??));
        let made: Vec<_> = all.iter().filter(|k| !k.contains('\\')).filter_map(one).collect();
        if !made.is_empty() {
            return made;
        }
    }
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

    /// The "HKCU" of the tests: a key of this process that Windows doesn't read and that disappears at sign-out.
    /// Interrupting the tests halfway leaves none of the person's settings changed.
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
            assert_eq!(r, ERROR_SUCCESS, "the key of the tests didn't open");
            k.0 as isize
        });
        HKEY(*k as _)
    }

    #[test]
    fn the_tests_never_touch_the_persons_settings() {
        const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
        write(Hive::Hkcu, RUN, "alkaline-isolated", &RegValue::Dword(1)).unwrap();
        assert_eq!(read_u32(Hive::Hkcu, RUN, "alkaline-isolated"), Some(1));
        let (p, n) = (wide(RUN), wide("alkaline-isolated"));
        let (path, name) = (PCWSTR(p.as_ptr()), PCWSTR(n.as_ptr()));
        let real = unsafe { RegGetValueW(HKEY_CURRENT_USER, path, name, RRF_RT_ANY, None, None, None) };
        assert_eq!(real, ERROR_FILE_NOT_FOUND);
        delete_value(Hive::Hkcu, RUN, "alkaline-isolated").unwrap();
    }

    #[test]
    fn the_tests_never_touch_the_settings_of_the_pc() {
        const KEY: &str = r"SOFTWARE\alkaline-isolated";
        write(Hive::Hklm, KEY, "x", &RegValue::Dword(1)).unwrap();
        assert_eq!(read_u32(Hive::Hklm, KEY, "x"), Some(1));
        assert!(!exists(Hive::Hklm, KEY), "the key was created for real");
        delete_value(Hive::Hklm, KEY, "x").unwrap();
        assert_eq!(read(Hive::Hklm, KEY, "x").unwrap(), None);
        // A value that Windows does have can be hidden, and comes back when the test forgets it.
        const CPU: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
        let real = read(Hive::Hklm, CPU, "VendorIdentifier").unwrap();
        assert!(real.is_some());
        delete_value(Hive::Hklm, CPU, "VendorIdentifier").unwrap();
        assert_eq!(read(Hive::Hklm, CPU, "VendorIdentifier").unwrap(), None);
        super::super::pretend::forget(&format!(r"reg:Hklm\{CPU}"));
        assert_eq!(read(Hive::Hklm, CPU, "VendorIdentifier").unwrap(), real);
    }

    #[test]
    fn writes_reads_lists_and_deletes() {
        let k = r"Software\alkaline-test\reg";
        let vals = [
            ("d", RegValue::Dword(7)),
            ("q", RegValue::Qword(1 << 40)),
            ("s", RegValue::Sz("café".into())),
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
        assert_eq!(read(Hive::Hkcu, r"Software\does-not-exist-alk", "x").unwrap(), None);
    }

    #[test]
    fn large_binary_data() {
        let k = r"Software\alkaline-test\big";
        let v = RegValue::Binary(vec![9; 5000]);
        write(Hive::Hkcu, k, "x", &v).unwrap();
        assert_eq!(read(Hive::Hkcu, k, "x").unwrap(), Some(v));
        delete_value(Hive::Hkcu, k, "x").unwrap();
    }
}
