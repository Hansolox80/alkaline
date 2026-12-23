//! Firmware do PC: tipo, Inicialização Segura, TPM e reinício direto na tela de configuração.

use crate::core::error::{ApiError, Res};
use crate::core::reg::{self, Hive};
use crate::core::win::run_hidden;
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

/// Reinicia o Windows abrindo a configuração da BIOS. Exige Admin e firmware UEFI.
pub fn restart_to_setup() -> Res<()> {
    if is_uefi() == Some(false) {
        return Err(ApiError::unsupported(
            "Este PC usa BIOS antiga (sem UEFI). Reinicie e aperte a tecla indicada para entrar nela.",
        ));
    }
    run_hidden("shutdown.exe", &["/r", "/fw", "/t", "3"], Duration::from_secs(10))
        .map(|_| ())
        .map_err(|e| e.context("O Windows não aceitou reiniciar direto na BIOS"))
}

/// Tecla que abre a BIOS ao ligar, pelo fabricante do PC ou da placa-mãe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct SetupKey {
    pub key: &'static str,
    pub how: Option<&'static str>,
}

/// O fabricante do PC decide em notebooks e PCs prontos; em PCs montados, o da placa-mãe.
pub fn setup_key(system: Option<&str>, board: Option<&str>, notebook: bool) -> Option<SetupKey> {
    let k = |key, how| Some(SetupKey { key, how });
    let find = |maker: &str| {
        let m = maker.to_lowercase();
        let is = |names: &[&str]| names.iter().any(|n| m.contains(n));
        if is(&["dell", "alienware", "samsung", "toshiba", "dynabook", "positivo"]) {
            k("F2", None)
        } else if is(&["hewlett", "hp"]) {
            k("F10", Some("Em alguns modelos, aperte Esc primeiro e depois F10."))
        } else if is(&["lenovo"]) && notebook {
            k("F2", Some("Em alguns modelos, Fn + F2. Em ThinkPad, aperte Enter e depois F1."))
        } else if is(&["lenovo"]) {
            k("F1", None)
        } else if is(&["microsoft"]) {
            k("Volume +", Some("Segure o botão de aumentar o volume enquanto liga o Surface."))
        } else if is(&["acer"]) {
            k("F2", Some("Em alguns modelos, Delete."))
        } else if is(&["asus"]) {
            k(if notebook { "F2" } else { "Delete" }, (!notebook).then_some("F2 também funciona."))
        } else if is(&["asrock"]) {
            k("Delete", Some("F2 também funciona."))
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
    fn tecla_por_fabricante() {
        let key = |s: &str, b: &str, n| setup_key(Some(s), Some(b), n).map(|k| k.key);
        assert_eq!(key("Alienware", "Alienware", true), Some("F2"));
        assert_eq!(key("HP", "HP", true), Some("F10"));
        // PC montado: o sistema vem como "System manufacturer".
        assert_eq!(key("System manufacturer", "ASUSTeK COMPUTER INC.", false), Some("Delete"));
        assert_eq!(key("To Be Filled By O.E.M.", "ASRock", false), Some("Delete"));
        assert_eq!(
            key("Micro-Star International Co., Ltd.", "Micro-Star International Co., Ltd.", false),
            Some("Delete")
        );
        assert_eq!(key("Lenovo", "Lenovo", true), Some("F2"));
        assert_eq!(key("Desconhecida", "Outra", false), None);
    }
}
