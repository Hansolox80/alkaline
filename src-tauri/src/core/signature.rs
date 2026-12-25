//! Is a downloaded file the one its author published? Digital signature, SHA-256, and a lock that keeps the file the
//! same between the check and the run.

use super::{ApiError, Res};
use std::ffi::c_void;
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Security::Cryptography::{
    BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash, BCryptHashData, CertGetNameStringW, BCRYPT_HASH_HANDLE,
    BCRYPT_SHA256_ALG_HANDLE, CERT_NAME_SIMPLE_DISPLAY_TYPE,
};
use windows::Win32::Security::WinTrust::*;
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;

/// With the file open like this, nobody swaps it between the check and the execution.
pub fn hold(file: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(file)
}

/// Name of whoever signed the file, only if the signature is valid and trusted on this PC.
pub fn signer(file: &Path) -> Option<String> {
    let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let ptr = &mut data as *mut _ as *mut c_void;
    unsafe {
        let ok = WinVerifyTrust(HWND::default(), &mut action, ptr) == 0;
        let name = ok.then(|| signer_name(&*(ptr as *const WINTRUST_DATA))).flatten();
        (*(ptr as *mut WINTRUST_DATA)).dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(HWND::default(), &mut action, ptr);
        name
    }
}

unsafe fn signer_name(data: &WINTRUST_DATA) -> Option<String> {
    let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
    let chain = WTHelperGetProvSignerFromChain(provider.as_mut()?, 0, false, 0).as_ref()?;
    let cert = WTHelperGetProvCertFromChain(chain as *const _ as *mut _, 0).as_ref()?.pCert;
    let mut name = [0u16; 256];
    let n = CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut name)) as usize;
    Some(String::from_utf16_lossy(&name[..n.saturating_sub(1)]))
}

/// SHA-256 calculated by Windows itself, in pieces.
pub struct Sha256(BCRYPT_HASH_HANDLE);

// SAFETY: the handle isn't tied to a thread, and `&mut self` keeps it with one at a time.
unsafe impl Send for Sha256 {}

impl Sha256 {
    pub fn new() -> Res<Self> {
        let mut h = BCRYPT_HASH_HANDLE::default();
        unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut h, None, None, 0) }.ok()?;
        Ok(Self(h))
    }

    pub fn add(&mut self, data: &[u8]) -> Res<()> {
        Ok(unsafe { BCryptHashData(self.0, data, 0) }.ok()?)
    }

    /// In hexadecimal, as the download pages publish it.
    pub fn finish(self) -> Res<String> {
        let mut out = [0u8; 32];
        unsafe { BCryptFinishHash(self.0, &mut out, 0) }.ok()?;
        Ok(out.iter().map(|b| format!("{b:02x}")).collect())
    }
}

impl Drop for Sha256 {
    fn drop(&mut self) {
        let _ = unsafe { BCryptDestroyHash(self.0) };
    }
}

/// SHA-256 of everything that is left to read. `on` receives how many bytes were read so far and cancels with `false`.
pub fn sha256(mut from: impl Read, mut on: impl FnMut(u64) -> bool) -> Res<Option<String>> {
    let mut hash = Sha256::new()?;
    let (mut buf, mut done) = (vec![0u8; 1 << 20], 0u64);
    loop {
        let n = from.read(&mut buf).map_err(ApiError::from)?;
        if n == 0 {
            return hash.finish().map(Some);
        }
        hash.add(&buf[..n])?;
        done += n as u64;
        if !on(done) {
            return Ok(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unsigned_file_has_no_signer() {
        assert_eq!(signer(&std::env::current_exe().unwrap()), None);
        assert_eq!(signer(Path::new(r"C:\does-not-exist.exe")), None);
    }

    #[test]
    fn a_held_file_still_runs() {
        let file = crate::core::folders::windows().unwrap().join(r"System32\hostname.exe");
        let _hold = hold(&file).unwrap();
        assert!(std::fs::OpenOptions::new().write(true).open(&file).is_err());
        assert!(std::process::Command::new(&file).output().unwrap().status.success());
    }

    #[test]
    fn hashes_as_the_download_pages_do() {
        let of = |b: &[u8]| sha256(b, |_| true).unwrap().unwrap();
        assert_eq!(of(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(of(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        // More than one block, and it can stop halfway.
        let long = vec![b'a'; 3 << 20];
        let mut steps = 0;
        let whole = sha256(&long[..], |_| (steps += 1, true).1).unwrap().unwrap();
        assert_eq!((whole.len(), steps), (64, 3));
        assert_eq!(sha256(&long[..], |_| false).unwrap(), None);
    }
}
