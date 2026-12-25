use crate::i18n::{msg, Text};
use serde::Serialize;
use std::fmt;

/// Error returned to the interface. `code` is stable and allows specific reactions (`requires_admin`, for example,
/// shows the elevation banner).
#[derive(Clone, Debug, Serialize)]
pub struct ApiError {
    pub code: &'static str,
    pub message: Text,
}

pub type Res<T> = Result<T, ApiError>;

impl ApiError {
    pub fn new(message: impl Into<Text>) -> Self {
        Self { code: "error", message: message.into() }
    }
    pub fn admin(what: impl Into<Text>) -> Self {
        Self { code: "requires_admin", message: msg::error_admin(what.into()) }
    }
    /// Access denied by Windows or by the driver.
    pub fn denied(what: impl Into<Text>) -> Self {
        match denied_code() {
            "requires_admin" => Self::admin(what),
            code => Self { code, message: msg::error_denied(what.into()) },
        }
    }
    pub fn unsupported(message: impl Into<Text>) -> Self {
        Self { code: "unsupported", message: message.into() }
    }
    pub fn invalid(message: impl Into<Text>) -> Self {
        Self { code: "invalid", message: message.into() }
    }
    /// Adds context ("what we were doing") to the original message.
    pub fn context(self, what: impl Into<Text>) -> Self {
        Self { code: self.code, message: msg::error_context(what.into(), self.message) }
    }
}

/// Already in Full Mode, asking for Administrator again wouldn't help: it becomes an ordinary error.
pub fn denied_code() -> &'static str {
    if super::elevation::is_elevated() {
        "error"
    } else {
        "requires_admin"
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.message.fmt(f)
    }
}

impl std::error::Error for ApiError {}

impl From<windows::core::Error> for ApiError {
    fn from(e: windows::core::Error) -> Self {
        // E_ACCESSDENIED and ERROR_ACCESS_DENIED / ERROR_ELEVATION_REQUIRED
        let hr = e.code().0 as u32;
        let code = match hr {
            0x8007_0005 | 0x8007_02E4 | 0x8004_1003 => denied_code(),
            _ => "error",
        };
        let text = e.message();
        let text = text.trim().trim_end_matches('.');
        Self {
            code,
            message: if hr == 0 {
                // The API failed without setting an error code.
                msg::error_no_reason()
            } else if text.is_empty() {
                msg::error_windows(format!("{hr:08X}"))
            } else {
                Text::plain(format!("{text} (0x{hr:08X})"))
            },
        }
    }
}

/// ERROR_ACCESS_DENIED and ERROR_ELEVATION_REQUIRED. A network port that Windows reserved for itself also comes as
/// "permission denied", and Administrator doesn't change that.
fn elevation_helps(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5 | 740))
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        let code = if elevation_helps(&e) { denied_code() } else { "error" };
        Self { code, message: Text::plain(e.to_string()) }
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(e: serde_json::Error) -> Self {
        Self::invalid(msg::error_bad_data(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Error, ErrorKind};

    #[test]
    fn full_mode_is_only_offered_when_it_helps() {
        let reserved_port = Error::from_raw_os_error(10013);
        assert_eq!(reserved_port.kind(), ErrorKind::PermissionDenied);
        assert!(!elevation_helps(&reserved_port));
        assert_eq!(ApiError::from(reserved_port).code, "error");
        assert!(elevation_helps(&Error::from_raw_os_error(5)) && elevation_helps(&Error::from_raw_os_error(740)));
        assert!(!elevation_helps(&Error::from(ErrorKind::NotFound)));
    }
}
