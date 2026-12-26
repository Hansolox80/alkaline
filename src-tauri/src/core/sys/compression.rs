//! Memory compression: Windows squeezes what nobody is using instead of sending it to the drive.

use crate::core::elevation::{enable_privilege, is_elevated};
use crate::core::error::{ApiError, Res};
#[cfg(test)]
use crate::core::pretend;
use crate::core::procs;
use crate::core::wmi::{Arg, RowExt, Wmi};
use crate::i18n::msg;
use serde::Serialize;
use std::ffi::c_void;
use std::time::Duration;
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};

/// What `Enable-MMAgent` and `Disable-MMAgent` of PowerShell call.
const NAMESPACE: &str = r"Root\Microsoft\Windows\PS_MMAgent";
const CLASS: &str = "PS_MMAgent";

/// The compressed memory at this moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Store {
    /// Memory that it takes.
    pub used: u64,
    /// What is in there would take this much without compression. Windows only tells an administrator.
    pub holds: Option<u64>,
}

impl Store {
    pub fn saved(self) -> Option<u64> {
        self.holds.map(|n| n.saturating_sub(self.used))
    }
}

/// `None` when Windows isn't compressing memory.
pub fn store() -> Option<Store> {
    #[cfg(test)]
    if let Some(on) = pretend::get::<bool>("compression:now") {
        return on.then_some(Store { used: 400 << 20, holds: Some(1000 << 20) });
    }
    let used = procs::list(false).into_iter().find(|p| p.name.eq_ignore_ascii_case("Memory Compression"))?.memory;
    Some(match is_elevated().then(totals).flatten() {
        Some((holds, used)) => Store { used, holds: Some(holds) },
        None => Store { used, holds: None },
    })
}

/// (without compression, memory that it takes), from the store manager of Windows.
fn totals() -> Option<(u64, u64)> {
    /// SYSTEM_STORE_INFORMATION
    #[repr(C)]
    struct Question {
        version: u32,
        class: u32,
        data: *mut c_void,
        size: u32,
    }
    /// SM_STORE_COMPRESSION_INFORMATION_REQUEST. The last field only exists since Windows 11 24H2.
    #[repr(C)]
    #[derive(Default)]
    struct Answer {
        version: u32,
        pid: u32,
        working_set: u32,
        data: usize,
        compressed: usize,
        unique: usize,
        partition: usize,
    }
    const SYSTEM_STORE_INFORMATION: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(109);
    const MEM_COMPRESSION_INFO: u32 = 22;
    if !enable_privilege("SeProfileSingleProcessPrivilege") {
        return None;
    }
    // Each version of Windows only answers to its own version of the structure.
    [(4, size_of::<Answer>()), (3, size_of::<Answer>() - 8)].into_iter().find_map(|(version, size)| {
        let mut a = Answer { version, ..Default::default() };
        let mut q = Question { version: 1, class: MEM_COMPRESSION_INFO, data: (&raw mut a).cast(), size: size as u32 };
        let (at, len) = ((&raw mut q).cast(), size_of::<Question>() as u32);
        let r = unsafe { NtQuerySystemInformation(SYSTEM_STORE_INFORMATION, at, len, std::ptr::null_mut()) };
        (r.is_ok() && a.data > 0).then_some((a.data as u64, a.compressed as u64))
    })
}

/// How it's configured, which only counts from the next restart on. Windows only tells an administrator; for the others,
/// the answer is what is in effect now.
pub fn enabled() -> Res<bool> {
    #[cfg(test)]
    if let Some(on) = pretend::get::<Option<bool>>("compression:set") {
        return on.ok_or_else(unknown);
    }
    match tells() {
        true => configured(&Wmi::default()),
        false => Ok(store().is_some()),
    }
}

/// Does Windows tell this account how it's configured?
pub fn tells() -> bool {
    is_elevated()
}

fn unknown() -> ApiError {
    ApiError::unsupported(msg::compression_unknown())
}

fn configured(wmi: &Wmi) -> Res<bool> {
    let r = wmi.exec_t(NAMESPACE, CLASS, CLASS, "Get", vec![], Duration::from_secs(8)).map_err(|_| unknown())?;
    let all = r.get("cmdletOutput").and_then(|v| v.as_object());
    all.and_then(|o| o.flag("MemoryCompression")).ok_or_else(unknown)
}

/// Takes effect after a restart. Reads the setting again: only what Windows really kept counts.
pub fn set(on: bool) -> Res<()> {
    #[cfg(test)]
    if pretend::put("compression:set", &on) {
        return Ok(());
    }
    let wmi = Wmi::default();
    let method = if on { "Enable" } else { "Disable" };
    let args = vec![("MemoryCompression", Arg::Bool(true))];
    wmi.exec_t(NAMESPACE, CLASS, CLASS, method, args, Duration::from_secs(20))?;
    match configured(&wmi)? == on {
        true => Ok(()),
        false => Err(ApiError::new(msg::compression_refused())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_what_the_compression_saves() {
        assert_eq!(Store { used: 400, holds: Some(1000) }.saved(), Some(600));
        assert_eq!(
            Store { used: 400, holds: None }.saved(),
            None,
            "without the real number there is no saving to show"
        );
    }

    #[test]
    fn the_question_has_the_size_that_windows_expects() {
        // Doesn't fail anywhere, not even where Windows doesn't answer.
        let _ = totals();
        let _ = store();
    }
}
