//! Passwords kept in the settings, protected by Windows: only this account of this PC can read them again.

use super::{b64, Res};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 }
}

/// Copies what Windows returned and gives its memory back.
unsafe fn take(b: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    let out = std::slice::from_raw_parts(b.pbData, b.cbData as usize).to_vec();
    let _ = LocalFree(Some(HLOCAL(b.pbData as *mut _)));
    out
}

/// Text that can be written to a file. An empty one stays empty.
pub fn protect(text: &str) -> Res<String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let data = blob(text.as_bytes());
        CryptProtectData(&data, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)?;
        Ok(b64::encode(&take(out)))
    }
}

/// `None` = empty, damaged, or protected in another account or on another PC.
pub fn reveal(saved: &str) -> Option<String> {
    let data = b64::decode(saved).filter(|d| !d.is_empty())?;
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(&blob(&data), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        String::from_utf8(take(out)).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_goes_to_the_file_unreadable_and_comes_back() {
        let saved = protect("sk-local-ção").unwrap();
        assert!(!saved.contains("sk-local") && !b64::decode(&saved).unwrap().windows(8).any(|w| w == b"sk-local"));
        assert_eq!(reveal(&saved).as_deref(), Some("sk-local-ção"));
        assert_eq!((protect("").unwrap().as_str(), reveal("")), ("", None));
        // A file from another PC, or edited by hand.
        assert_eq!((reveal("Zm9vYmFy"), reveal("not base64!")), (None, None));
    }
}
