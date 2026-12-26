//! PC firmware: type, Secure Boot, TPM and restarting straight into the setup screen.

use crate::core::error::{ApiError, Res};
use crate::core::reg::{self, Hive};
use crate::core::win::{run_hidden, system_exe};
use crate::i18n::{msg, Key};
use std::time::Duration;

pub fn is_uefi() -> Option<bool> {
    use windows::Win32::System::SystemInformation::*;
    let mut t = FirmwareTypeUnknown;
    unsafe { GetFirmwareType(&mut t).ok()? };
    #[allow(non_upper_case_globals)]
    match t {
        FirmwareTypeUefi => Some(true),
        FirmwareTypeBios => Some(false),
        _ => None,
    }
}

pub fn secure_boot() -> Option<bool> {
    reg::read_u32(Hive::Hklm, r"SYSTEM\CurrentControlSet\Control\SecureBoot\State", "UEFISecureBootEnabled")
        .map(|v| v == 1)
}

/// Restarts Windows and opens the BIOS setup. Requires Administrator and UEFI firmware.
pub fn restart_to_setup() -> Res<()> {
    if is_uefi() == Some(false) {
        return Err(ApiError::unsupported(msg::firmware_legacy()));
    }
    #[cfg(test)]
    crate::core::pretend::stop("it would restart");
    run_hidden(&system_exe("shutdown.exe"), &["/r", "/fw", "/t", "3"], Duration::from_secs(10))
        .map(|_| ())
        .map_err(|e| e.context(Key::firmware_refused))
}

/// Key that opens the BIOS at startup, by the manufacturer of the PC or of the motherboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct SetupKey {
    pub key: &'static str,
    pub how: Option<Key>,
}

/// The PC's manufacturer decides on laptops and prebuilt PCs; on custom PCs, the motherboard's.
pub fn setup_key(system: Option<&str>, board: Option<&str>, notebook: bool) -> Option<SetupKey> {
    let k = |key, how| Some(SetupKey { key, how });
    let find = |maker: &str| {
        let m = maker.to_lowercase();
        let is = |names: &[&str]| names.iter().any(|n| m.contains(n));
        if is(&["dell", "alienware", "samsung", "toshiba", "dynabook", "positivo"]) {
            k("F2", None)
        } else if is(&["hewlett", "hp"]) {
            k("F10", Some(Key::setup_key_hp))
        } else if is(&["lenovo"]) && notebook {
            k("F2", Some(Key::setup_key_lenovo))
        } else if is(&["lenovo"]) {
            k("F1", None)
        } else if is(&["microsoft"]) {
            k("Volume +", Some(Key::setup_key_surface))
        } else if is(&["acer"]) {
            k("F2", Some(Key::setup_key_or_delete))
        } else if is(&["asus"]) {
            k(if notebook { "F2" } else { "Delete" }, (!notebook).then_some(Key::setup_key_or_f2))
        } else if is(&["asrock"]) {
            k("Delete", Some(Key::setup_key_or_f2))
        } else if is(&["gigabyte", "aorus"]) {
            k(if notebook { "F2" } else { "Delete" }, None)
        } else if is(&["micro-star", "msi", "zotac", "ecs", "elitegroup", "biostar", "colorful"]) {
            k("Delete", None)
        } else {
            None
        }
    };
    system.and_then(find).or_else(|| board.and_then(find))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_by_manufacturer() {
        let key = |s: &str, b: &str, n| setup_key(Some(s), Some(b), n).map(|k| k.key);
        assert_eq!(key("Alienware", "Alienware", true), Some("F2"));
        assert_eq!(key("HP", "HP", true), Some("F10"));
        // Custom PC: the system comes as "System manufacturer".
        assert_eq!(key("System manufacturer", "ASUSTeK COMPUTER INC.", false), Some("Delete"));
        assert_eq!(key("To Be Filled By O.E.M.", "ASRock", false), Some("Delete"));
        assert_eq!(
            key("Micro-Star International Co., Ltd.", "Micro-Star International Co., Ltd.", false),
            Some("Delete")
        );
        assert_eq!(key("Lenovo", "Lenovo", true), Some("F2"));
        assert_eq!(key("Unknown", "Another", false), None);
    }
}
