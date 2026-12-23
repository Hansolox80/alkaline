//! Drivers loaded in the kernel, to translate an address into the .sys file responsible for it.

use super::elevation;
use super::win::from_wide;
use std::ffi::c_void;
use windows::Win32::System::ProcessStatus::{EnumDeviceDrivers, GetDeviceDriverBaseNameW, GetDeviceDriverFileNameW};

#[derive(Clone, Debug)]
pub struct Module {
    pub base: u64,
    pub name: String,
    pub path: String,
}

/// List sorted by address. Empty without Administrator: since Windows 11 24H2 the addresses require SeDebugPrivilege.
pub struct Modules(Vec<Module>);

impl Modules {
    pub fn load() -> Self {
        elevation::enable_privilege("SeDebugPrivilege");
        let mut bases = vec![std::ptr::null_mut::<c_void>(); 1024];
        let mut need = 0u32;
        unsafe {
            let size = |v: &Vec<*mut c_void>| (v.len() * std::mem::size_of::<*mut c_void>()) as u32;
            if EnumDeviceDrivers(bases.as_mut_ptr(), size(&bases), &mut need).is_err() {
                return Self(vec![]);
            }
            let n = need as usize / std::mem::size_of::<*mut c_void>();
            if n > bases.len() {
                bases.resize(n + 16, std::ptr::null_mut());
                if EnumDeviceDrivers(bases.as_mut_ptr(), size(&bases), &mut need).is_err() {
                    return Self(vec![]);
                }
            }
            bases.truncate(n);
        }
        let list = bases
            .into_iter()
            .filter(|b| !b.is_null())
            .map(|b| {
                let mut buf = [0u16; 260];
                let name = unsafe { GetDeviceDriverBaseNameW(b, &mut buf) };
                let name = from_wide(&buf[..name as usize]);
                let path = unsafe { GetDeviceDriverFileNameW(b, &mut buf) };
                Module { base: b as u64, name, path: native_path(&from_wide(&buf[..path as usize])) }
            })
            .collect();
        Self::from_list(list)
    }

    pub fn from_list(mut list: Vec<Module>) -> Self {
        list.sort_by_key(|m| m.base);
        Self(list)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Module that contains the address: the one with the highest base that doesn't go past it, up to 256 MB away.
    pub fn find(&self, addr: u64) -> Option<&Module> {
        let i = self.0.partition_point(|m| m.base <= addr).checked_sub(1)?;
        self.0.get(i).filter(|m| addr - m.base < 256 << 20)
    }
}

/// `\SystemRoot\System32\drivers\x.sys` → `C:\Windows\System32\drivers\x.sys`
fn native_path(p: &str) -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let rest =
        p.strip_prefix(r"\SystemRoot").or_else(|| p.strip_prefix(r"\WINDOWS")).or_else(|| p.strip_prefix(r"\Windows"));
    match rest {
        Some(r) => format!("{root}{r}"),
        None => p.strip_prefix(r"\??\").unwrap_or(p).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_by_address() {
        let m = |base, name: &str| Module { base, name: name.into(), path: String::new() };
        let l = Modules::from_list(vec![m(0x9000_0000, "b.sys"), m(0x1000_0000, "a.sys")]);
        assert_eq!(l.find(0x1000_0010).unwrap().name, "a.sys");
        assert_eq!(l.find(0x9000_0000).unwrap().name, "b.sys");
        assert!(l.find(0x5000_0000).is_none());
        assert!(l.find(0x10).is_none());
    }

    #[test]
    fn native_path_becomes_a_normal_one() {
        assert!(native_path(r"\SystemRoot\System32\drivers\x.sys").ends_with(r"\System32\drivers\x.sys"));
        assert_eq!(native_path(r"\??\C:\d\y.sys"), r"C:\d\y.sys");
    }
}
