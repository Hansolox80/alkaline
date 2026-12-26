//! Memory in standby: files and programs that Windows keeps in the RAM that nobody asked for, in case they are needed again.

use crate::core::elevation::enable_privilege;
use crate::core::error::{ApiError, Res};
use crate::core::pdh;
#[cfg(test)]
use crate::core::pretend;
use crate::i18n::msg;
use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::NTSTATUS;

/// Parts of the standby memory. The counters are the ones of Task Manager, and any account can read them.
pub const STANDBY: [&str; 3] =
    ["Standby Cache Normal Priority Bytes", "Standby Cache Reserve Bytes", "Standby Cache Core Bytes"];
const FREE: [&str; 1] = ["Free & Zero Page List Bytes"];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lists {
    /// Given right away to whoever asks for memory.
    pub standby: u64,
    /// With nothing in it.
    pub free: u64,
}

/// `None` when Windows doesn't say.
pub fn now() -> Option<Lists> {
    #[cfg(test)]
    if let Some(l) = pretend::get("standby:now") {
        return Some(l);
    }
    let [standby, free] = pdh::sums("Memory", [&STANDBY, &FREE]);
    Some(Lists { standby: standby?, free: free.unwrap_or(0) })
}

/// Empties the standby memory. What was in there is read again from the drive when it's needed.
pub fn empty() -> Res<()> {
    #[cfg(test)]
    if let Some(l) = pretend::get::<Lists>("standby:now") {
        pretend::put("standby:now", &Lists { standby: 0, free: l.free + l.standby });
        return Ok(());
    }
    #[cfg(test)]
    pretend::stop("standby memory");
    windows::core::link!("ntdll.dll" "system" fn NtSetSystemInformation(class: u32, info: *const u32, len: u32) -> NTSTATUS);
    const SYSTEM_MEMORY_LIST_INFORMATION: u32 = 80;
    const PURGE_STANDBY_LIST: u32 = 4;
    if !enable_privilege("SeProfileSingleProcessPrivilege") {
        return Err(ApiError::admin(msg::standby_title()));
    }
    unsafe { NtSetSystemInformation(SYSTEM_MEMORY_LIST_INFORMATION, &PURGE_STANDBY_LIST, 4) }.ok()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_never_fails() {
        // Only where Windows answers there is something to check: Wine doesn't have these counters.
        if let Some(l) = now() {
            assert!(l.standby < 1 << 50 && l.free < 1 << 50, "{l:?}");
        }
    }
}
