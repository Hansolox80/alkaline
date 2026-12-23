//! Drivers that Windows Update offers for this PC. The search goes online: only by an action of the person.

use super::with_com;
use crate::core::error::{ApiError, Res};
use crate::i18n::{msg, Text};
use serde::{Deserialize, Serialize};
use windows::core::{Interface, BSTR, HRESULT};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::UpdateAgent::{IUpdateSession, IWindowsDriverUpdate, UpdateSession};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub name: String,
    pub provider: Option<String>,
    /// Device class as Windows reports it: "Firmware", "net", "MEDIA".
    pub kind: Text,
    pub version: Option<String>,
    pub date_ms: Option<u64>,
    /// Maximum size of the download in bytes.
    pub bytes: Option<u64>,
}

/// Takes from a few seconds to more than a minute. It doesn't need Administrator and installs nothing.
pub fn driver_offers() -> Res<Vec<Offer>> {
    with_com(|| unsafe {
        let session: IUpdateSession = CoCreateInstance(&UpdateSession, None, CLSCTX_INPROC_SERVER)?;
        let searcher = session.CreateUpdateSearcher()?;
        let found = searcher
            .Search(&BSTR::from("IsInstalled=0 and IsHidden=0 and Type='Driver'"))
            .map_err(|e| explain(e.code()))?
            .Updates()?;
        Ok((0..found.Count()?)
            .filter_map(|i| {
                let u: IWindowsDriverUpdate = found.get_Item(i).ok()?.cast().ok()?;
                let text =
                    |r: windows::core::Result<BSTR>| r.ok().map(|b| b.to_string()).filter(|s| !s.trim().is_empty());
                let title = text(u.Title()).unwrap_or_default();
                Some(Offer {
                    name: text(u.DriverModel()).unwrap_or_else(|| title.clone()),
                    provider: text(u.DriverProvider()).or_else(|| text(u.DriverManufacturer())),
                    kind: Text::Plain(text(u.DriverClass()).unwrap_or_default()),
                    version: version_of(&title),
                    date_ms: u.DriverVerDate().ok().and_then(ole_ms),
                    bytes: u.MaxDownloadSize().ok().map(|d| d.Anonymous2.Lo64).filter(|b| *b > 0),
                })
            })
            .collect())
    })
}

fn explain(code: HRESULT) -> ApiError {
    match code.0 as u32 {
        // WU_E_PT_* from the network and 0x8024402C (name not found)
        0x8024_4000..=0x8024_4FFF | 0x8024_001E | 0x8007_2EE0..=0x8007_2EFF => ApiError::new(msg::wua_offline()),
        0x8024_002E | 0x8024_500C => ApiError::new(msg::wua_policy()),
        0x8007_0422 => ApiError::new(msg::wua_disabled()),
        c => ApiError::new(msg::wua_failed(format!("{:08X}", c))),
    }
}

/// The title ends with the version: "Intel - net - 23.150.0.3" or "Logitech … Driver Update (2.0.1020.0)".
fn version_of(title: &str) -> Option<String> {
    let last = title.trim_end_matches(')').rsplit([' ', '-', '(']).next()?;
    (last.contains('.') && last.chars().all(|c| c.is_ascii_digit() || c == '.')).then(|| last.to_string())
}

/// OLE date (days since 1899-12-30) in ms since 1970.
fn ole_ms(d: f64) -> Option<u64> {
    let ms = (d - 25_569.0) * 86_400_000.0;
    (ms > 0.0).then_some(ms as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_at_the_end_of_the_title() {
        assert_eq!(version_of("Intel - net - 23.150.0.3").as_deref(), Some("23.150.0.3"));
        assert_eq!(version_of("Dell, Inc. - Firmware - 1.39.0").as_deref(), Some("1.39.0"));
        let new = "Logitech SoftwareComponent Driver Update (2.0.1020.0)";
        assert_eq!(version_of(new).as_deref(), Some("2.0.1020.0"));
        assert_eq!(version_of("Realtek High Definition Audio"), None);
    }

    #[test]
    fn ole_dates() {
        assert_eq!(ole_ms(25_570.0), Some(86_400_000));
        assert_eq!(ole_ms(0.0), None);
    }

    #[test]
    fn network_errors_are_explained() {
        assert!(explain(HRESULT(0x8024_402Cu32 as i32)).message.contains("internet"));
        assert!(explain(HRESULT(0x8007_0422u32 as i32)).message.contains("desativado"));
    }
}
