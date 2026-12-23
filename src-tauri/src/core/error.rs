use serde::Serialize;
use std::fmt;

/// Erro devolvido à interface. `code` é estável e permite reações específicas
/// (por exemplo, `requires_admin` exibe o banner de elevação).
#[derive(Clone, Debug, Serialize)]
pub struct ApiError {
    pub code: &'static str,
    pub message: String,
}

pub type Res<T> = Result<T, ApiError>;

impl ApiError {
    pub fn new(message: impl Into<String>) -> Self {
        Self { code: "error", message: message.into() }
    }
    pub fn admin(what: &str) -> Self {
        Self { code: "requires_admin", message: format!("{what} exige o modo completo (Administrador).") }
    }
    pub fn unsupported(message: impl Into<String>) -> Self {
        Self { code: "unsupported", message: message.into() }
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self { code: "invalid", message: message.into() }
    }
    /// Acrescenta contexto ("o que estávamos fazendo") à mensagem original.
    pub fn context(self, what: &str) -> Self {
        Self { code: self.code, message: format!("{what}: {}", self.message) }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ApiError {}

impl From<windows::core::Error> for ApiError {
    fn from(e: windows::core::Error) -> Self {
        // E_ACCESSDENIED e ERROR_ACCESS_DENIED / ERROR_ELEVATION_REQUIRED
        let hr = e.code().0 as u32;
        let code = match hr {
            0x8007_0005 | 0x8007_02E4 | 0x8004_1003 => "requires_admin",
            _ => "error",
        };
        let text = e.message();
        let text = text.trim().trim_end_matches('.');
        Self {
            code,
            message: if hr == 0 {
                // A API falhou sem registrar um código de erro.
                "O Windows não informou o motivo".into()
            } else if text.is_empty() {
                format!("Erro do Windows 0x{hr:08X}")
            } else {
                format!("{text} (0x{hr:08X})")
            },
        }
    }
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        let code = if e.kind() == std::io::ErrorKind::PermissionDenied { "requires_admin" } else { "error" };
        Self { code, message: e.to_string() }
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(e: serde_json::Error) -> Self {
        Self::invalid(format!("dados inválidos: {e}"))
    }
}
