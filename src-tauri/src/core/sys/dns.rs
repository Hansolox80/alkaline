//! DNS servers of a network adapter: the ones that the router gives, or the ones that the person chose.

use crate::core::error::{ApiError, Res};
#[cfg(test)]
use crate::core::pretend;
use crate::core::reg::{read_str, Hive};
use crate::core::sys::power::parse_guid;
use crate::core::win::{run_hidden, system_dll, system_exe, wide};
use crate::i18n::{msg, Key, Text};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use windows::core::{GUID, PWSTR};
use windows::Win32::NetworkManagement::IpHelper::DNS_INTERFACE_SETTINGS;

/// Addresses in order of use. Empty = automatic.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Servers {
    pub v4: Vec<String>,
    pub v6: Vec<String>,
}

impl Servers {
    pub fn is_automatic(&self) -> bool {
        self.v4.is_empty() && self.v6.is_empty()
    }

    pub fn text(&self) -> Text {
        match self.is_automatic() {
            true => Key::dns_automatic.into(),
            false => Text::plain([&self.v4[..], &self.v6[..]].concat().join(", ")),
        }
    }
}

/// What was chosen for the adapter, by its identifier (`{…}`). What the router gives doesn't show up here.
pub fn chosen(adapter: &str) -> Servers {
    let of = |family: &str| {
        let key = format!(r"SYSTEM\CurrentControlSet\Services\{family}\Parameters\Interfaces\{adapter}");
        split(&read_str(Hive::Hklm, &key, "NameServer").unwrap_or_default())
    };
    Servers { v4: of("Tcpip"), v6: of("Tcpip6") }
}

/// Windows separates the addresses with a comma or with a space.
fn split(list: &str) -> Vec<String> {
    list.split([',', ' ', ';']).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
}

pub fn set(adapter: &str, s: &Servers) -> Res<()> {
    #[cfg(test)]
    {
        use crate::core::reg::{write, RegValue};
        for (family, list) in [("Tcpip", &s.v4), ("Tcpip6", &s.v6)] {
            let key = format!(r"SYSTEM\CurrentControlSet\Services\{family}\Parameters\Interfaces\{adapter}");
            write(Hive::Hklm, &key, "NameServer", &RegValue::Sz(list.join(",")))?;
        }
        if pretend::put("dns:changed", &adapter) {
            return Ok(());
        }
    }
    // Windows 10 2004 or newer.
    type Set = unsafe extern "system" fn(GUID, *const DNS_INTERFACE_SETTINGS) -> u32;
    const IPV6: u64 = 0x1;
    const NAME_SERVER: u64 = 0x2;
    let guid = parse_guid(adapter)?;
    let lib = system_dll("iphlpapi.dll").ok_or_else(|| ApiError::unsupported(msg::dns_unsupported()))?;
    for (list, family) in [(&s.v4, 0), (&s.v6, IPV6)] {
        let mut text = wide(&list.join(","));
        let what = DNS_INTERFACE_SETTINGS {
            Version: 1,
            Flags: NAME_SERVER | family,
            // An empty list goes back to automatic.
            NameServer: PWSTR(text.as_mut_ptr()),
            ..Default::default()
        };
        let r = unsafe {
            let f: libloading::os::windows::Symbol<Set> =
                lib.get(b"SetInterfaceDnsSettings\0").map_err(|_| ApiError::unsupported(msg::dns_unsupported()))?;
            f(guid, &what)
        };
        // An adapter without IPv6 has nothing to set there.
        if r != 0 && !(family == IPV6 && list.is_empty()) {
            return Err(windows::core::Error::from_hresult(windows::core::HRESULT::from_win32(r)).into());
        }
    }
    let _ = flush();
    Ok(())
}

/// Forgets the names that Windows already looked up.
pub fn flush() -> Res<()> {
    #[cfg(test)]
    pretend::stop("the DNS cache");
    run_hidden(&system_exe("ipconfig.exe"), &["/flushdns"], Duration::from_secs(15)).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list_of_servers() {
        assert_eq!(split("1.1.1.1,1.0.0.1"), ["1.1.1.1", "1.0.0.1"]);
        assert_eq!(split("8.8.8.8 8.8.4.4"), ["8.8.8.8", "8.8.4.4"]);
        assert!(split("").is_empty() && split(" ").is_empty());
    }

    #[test]
    fn automatic_is_the_lack_of_a_choice() {
        let own = Servers { v4: vec!["9.9.9.9".into()], v6: vec!["2620:fe::fe".into()] };
        assert_eq!(own.text().to_string(), "9.9.9.9, 2620:fe::fe");
        assert!(!own.is_automatic() && Servers::default().is_automatic());
        assert_eq!(Servers::default().text(), Text::from(Key::dns_automatic));
    }

    #[test]
    fn what_was_chosen_comes_back_from_windows() {
        let adapter = "{00000000-0000-0000-0000-00000000d0d0}";
        assert!(chosen(adapter).is_automatic());
        let own = Servers { v4: vec!["1.1.1.1".into(), "1.0.0.1".into()], v6: vec![] };
        set(adapter, &own).unwrap();
        assert_eq!(chosen(adapter), own);
        set(adapter, &Servers::default()).unwrap();
        assert!(chosen(adapter).is_automatic());
    }
}
