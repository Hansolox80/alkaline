//! Power saving of the network cards. Each driver offers options of its own, the ones that Device Manager shows under
//! "Advanced". They live in the Registry key of the driver.

use crate::core::error::{ApiError, Res};
#[cfg(test)]
use crate::core::pretend;
use crate::core::providers::net::if_rows;
use crate::core::reg::{self, Hive, RegValue};
use crate::core::sys::power::fmt_guid;
use crate::core::win::from_wide;
use crate::i18n::{msg, Key, Text};
use serde::{Deserialize, Serialize};
use windows::Win32::System::Power::{GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES};

/// Drivers of network adapters, each one in a numbered key.
const CLASS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4D36E972-E325-11CE-BFC1-08002BE10318}";

/// "Allow the computer to turn off this device to save power", from the other tab of Device Manager.
pub const TURN_OFF: &str = "PnPCapabilities";
/// Bit of `PnPCapabilities` that forbids it. The one next to it goes along: a card that stays on doesn't have to wake the PC.
const FORBIDDEN: u32 = 0x8;
const KEEP_ON: u32 = 0x18;

struct Known {
    name: &'static str,
    /// The value that turns the saving off.
    off: &'static str,
    about: Key,
}

const fn known(name: &'static str, off: &'static str, about: Key) -> Known {
    Known { name, off, about }
}

/// Options that save power, whoever makes the card. The ones with an asterisk have the same name in every driver.
const KNOWN: [Known; 11] = [
    known("*EEE", "0", Key::nic_eee),
    known("AdvancedEEE", "0", Key::nic_eee),
    known("EEELinkAdvertisement", "0", Key::nic_eee),
    known("EnableGreenEthernet", "0", Key::nic_green),
    known("PowerSavingMode", "0", Key::nic_saving),
    known("ULPMode", "0", Key::nic_ulp),
    known("*SelectiveSuspend", "0", Key::nic_suspend),
    known("*DeviceSleepOnDisconnect", "0", Key::nic_unplugged),
    known("MIMOPowerSaveMode", "3", Key::nic_antennas),
    known("*PMARPOffload", "0", Key::nic_asleep),
    known("*PMNSOffload", "0", Key::nic_asleep),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Card {
    /// Identifier of the adapter, `{…}`.
    pub id: String,
    /// The name that Windows gives to the connection, such as "Wi-Fi".
    pub name: String,
    pub model: String,
    pub wifi: bool,
    pub connected: bool,
}

/// An option of a card, with what it has now.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Saving {
    pub id: &'static str,
    /// As the driver calls it.
    pub name: Text,
    pub about: Key,
    pub on: bool,
    /// Only counts while the PC sleeps: turning it off changes nothing with the PC in use.
    pub asleep: bool,
}

/// Network cards of this PC, without the virtual ones.
pub fn cards() -> Vec<Card> {
    #[cfg(test)]
    if let Some(all) = pretend::get("nic:cards") {
        return all;
    }
    let mut out: Vec<Card> = vec![];
    for r in if_rows() {
        // A physical card, and not one of the filters that Windows puts over it.
        let physical = r.InterfaceAndOperStatusFlags._bitfield & 0b11 == 1;
        let id = format!("{{{}}}", fmt_guid(&r.InterfaceGuid).to_uppercase());
        if !physical || !matches!(r.Type, 6 | 71) || out.iter().any(|c| c.id == id) {
            continue;
        }
        out.push(Card {
            id,
            name: from_wide(&r.Alias),
            model: from_wide(&r.Description),
            wifi: r.Type == 71,
            connected: r.OperStatus.0 == 1,
        });
    }
    out.sort_by_key(|c| !c.connected);
    out
}

/// The key of the driver. Its number may change when the driver is installed again, so it's looked for every time.
fn driver(card: &str) -> Option<String> {
    let keys = reg::subkeys(Hive::Hklm, CLASS).into_iter().map(|n| format!(r"{CLASS}\{n}"));
    keys.into_iter()
        .find(|k| reg::read_str(Hive::Hklm, k, "NetCfgInstanceId").is_some_and(|id| id.eq_ignore_ascii_case(card)))
}

pub fn exists(card: &str) -> bool {
    driver(card).is_some()
}

/// On PCs with Modern Standby, Windows hides the option of turning the card off and manages it by itself.
fn can_turn_off() -> bool {
    #[cfg(test)]
    if let Some(v) = pretend::get("nic:turns-off") {
        return v;
    }
    let mut c = SYSTEM_POWER_CAPABILITIES::default();
    let read = unsafe { GetPwrCapabilities(&mut c) };
    read && !c.AoAc
}

/// What this card offers. The ones that the driver doesn't have, or in which it can't be turned off, stay out.
pub fn savings(card: &str) -> Vec<Saving> {
    let Some(key) = driver(card) else { return vec![] };
    let of = |k: &Known| {
        let params = format!(r"{key}\Ndi\Params\{}", k.name);
        let text = |sub: &str, name: &str| reg::read_str(Hive::Hklm, &format!("{params}{sub}"), name);
        let title = text("", "ParamDesc")?;
        text(r"\Enum", k.off)?;
        // While nobody chooses, what counts is what the driver brings.
        let now = reg::read(Hive::Hklm, &key, k.name).ok().flatten().and_then(|v| plain(&v));
        Some(Saving {
            id: k.name,
            // Some drivers leave the name in the .inf, with the text after it: `@oem1.inf,%eee%;Energy Efficient Ethernet`.
            name: Text::plain(title.rsplit(';').next().unwrap_or(&title).trim()),
            about: k.about,
            on: now.or_else(|| text("", "default"))? != k.off,
            asleep: matches!(k.about, Key::nic_asleep),
        })
    };
    let mut all: Vec<Saving> = KNOWN.iter().filter_map(of).collect();
    if can_turn_off() {
        let now = reg::read_u32(Hive::Hklm, &key, TURN_OFF).unwrap_or(0);
        let name = msg::nic_turn_off();
        all.insert(0, Saving { id: TURN_OFF, name, about: Key::nic_power, on: now & FORBIDDEN == 0, asleep: false });
    }
    all
}

fn plain(v: &RegValue) -> Option<String> {
    v.as_str().map(|s| s.trim().to_string()).or_else(|| v.as_u32().map(|n| n.to_string()))
}

/// The value that turns an option on or off, in the type that the driver uses.
pub fn value(card: &str, option: &str, on: bool) -> Res<Option<RegValue>> {
    if option == TURN_OFF {
        return Ok((!on).then_some(RegValue::Dword(KEEP_ON)));
    }
    let k = KNOWN.iter().find(|k| k.name == option).ok_or_else(|| ApiError::invalid(msg::nic_no_option()))?;
    let key = driver(card).ok_or_else(gone)?;
    if !on {
        return Ok(Some(RegValue::Sz(k.off.into())));
    }
    // Back to what the driver brings. When that is off, to the first value that isn't.
    let params = format!(r"{key}\Ndi\Params\{option}");
    let default = reg::read_str(Hive::Hklm, &params, "default").filter(|v| v != k.off);
    let other = || reg::values(Hive::Hklm, &format!(r"{params}\Enum")).into_iter().map(|(n, _)| n).find(|n| n != k.off);
    default.or_else(other).map(|v| Some(RegValue::Sz(v))).ok_or_else(|| ApiError::invalid(msg::nic_no_option()))
}

/// Does this value let the card save power? `None`: it's the driver that decides.
pub fn saves(option: &str, v: &Option<RegValue>) -> Option<bool> {
    if option == TURN_OFF {
        return Some(v.as_ref().and_then(RegValue::as_u32).unwrap_or(0) & FORBIDDEN == 0);
    }
    let k = KNOWN.iter().find(|k| k.name == option)?;
    Some(plain(v.as_ref()?)? != k.off)
}

fn gone() -> ApiError {
    ApiError::unsupported(msg::nic_gone())
}

pub fn read(card: &str, option: &str) -> Res<Option<RegValue>> {
    reg::read(Hive::Hklm, &driver(card).ok_or_else(gone)?, option)
}

/// The driver only reads it again when the card or the PC restarts.
pub fn write(card: &str, option: &str, v: &Option<RegValue>) -> Res<()> {
    let key = driver(card).ok_or_else(gone)?;
    match v {
        Some(v) => reg::write(Hive::Hklm, &key, option, v),
        None => reg::delete_value(Hive::Hklm, &key, option),
    }
}

/// A PC with two network cards, one of them as the one of a Realtek and the other as an Intel Wi-Fi. Only for the tests, which
/// hold the lock of the optimizations while they use it.
#[cfg(test)]
pub mod example {
    use super::*;

    pub const WIRED: &str = "{AAAAAAAA-0000-0000-0000-000000000001}";
    pub const WIFI: &str = "{AAAAAAAA-0000-0000-0000-000000000002}";

    /// The keys have numbers that no PC gets to. What a test doesn't write is read from the real Registry, where the
    /// first ones belong to the cards of whoever runs it.
    pub fn plug() {
        let sz = |s: &str| RegValue::Sz(s.into());
        let write = |key: &str, name: &str, v: &RegValue| {
            reg::write(Hive::Hklm, &format!(r"{CLASS}\{key}"), name, v).unwrap();
        };
        pretend::forget(&format!(r"reg:hklm\{CLASS}"));
        pretend::put("nic:turns-off", &true);
        let card = |id: &str, name: &str, wifi| Card {
            id: id.into(),
            name: name.into(),
            model: format!("{name} card"),
            wifi,
            connected: wifi,
        };
        pretend::put("nic:cards", &[card(WIFI, "Wi-Fi", true), card(WIRED, "Ethernet", false)]);
        write("9001", "NetCfgInstanceId", &sz(&WIRED.to_lowercase()));
        write("9007", "NetCfgInstanceId", &sz(WIFI));
        let option = |key: &str, name: &str, desc: &str, default: &str, all: &[(&str, &str)]| {
            let params = format!(r"{key}\Ndi\Params\{name}");
            write(&params, "ParamDesc", &sz(desc));
            write(&params, "default", &sz(default));
            for (value, label) in all {
                write(&format!(r"{params}\Enum"), value, &sz(label));
            }
        };
        let both = [("0", "Disabled"), ("1", "Enabled")];
        option("9001", "*EEE", "Energy-Efficient Ethernet", "1", &both);
        write("9001", "*EEE", &sz("0"));
        option("9001", "EnableGreenEthernet", "@oem7.inf,%green%;Green Ethernet", "1", &both);
        option("9001", "*PMARPOffload", "ARP Offload", "1", &both);
        write("9001", "*PMARPOffload", &sz("1"));
        // It can't be turned off in this driver.
        option("9001", "PowerSavingMode", "Power Saving Mode", "1", &both[1..]);
        let modes = [("0", "Auto SMPS"), ("1", "Dynamic SMPS"), ("3", "No SMPS")];
        option("9007", "MIMOPowerSaveMode", "MIMO Power Save Mode", "0", &modes);
        write("9007", "MIMOPowerSaveMode", &sz("0"));
    }

    /// The driver was installed again: the key has another number.
    pub fn reinstall() {
        pretend::forget(&format!(r"reg:hklm\{CLASS}\9007"));
        let key = format!(r"{CLASS}\9012");
        reg::write(Hive::Hklm, &key, "NetCfgInstanceId", &RegValue::Sz(WIFI.into())).unwrap();
        reg::write(Hive::Hklm, &key, "MIMOPowerSaveMode", &RegValue::Sz("3".into())).unwrap();
    }

    pub fn unplug() {
        pretend::forget(&format!(r"reg:hklm\{CLASS}"));
    }
}

#[cfg(test)]
mod tests {
    use super::example::*;
    use super::*;
    use crate::core::rollback::Change;
    use crate::core::sys::tweaks::TEST;

    fn shown(card: &str) -> Vec<(String, bool)> {
        savings(card).into_iter().map(|s| (s.name.to_string(), s.on)).collect()
    }

    #[test]
    fn shows_only_what_the_driver_offers_and_can_turn_off() {
        let _one = TEST.lock();
        plug();
        let wired = shown(WIRED);
        let names: Vec<&str> = wired.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names[1..], ["Energy-Efficient Ethernet", "Green Ethernet", "ARP Offload"]);
        // Turned off by the person, on because the driver brings it like that, and on.
        assert_eq!(wired.iter().map(|(_, on)| *on).collect::<Vec<_>>(), [true, false, true, true]);
        assert!(savings(WIRED).iter().filter(|s| s.asleep).all(|s| s.id == "*PMARPOffload"));
        // For this one, 0 is a way of saving.
        assert_eq!(shown(WIFI)[1], ("MIMO Power Save Mode".into(), true));
        pretend::put("nic:turns-off", &false);
        assert_eq!(shown(WIFI).len(), 1, "a PC with Modern Standby doesn't have the first one");
        assert!(savings("{00000000-0000-0000-0000-00000000dead}").is_empty());
        unplug();
    }

    #[test]
    fn turns_off_and_gives_back_the_exact_value() {
        let _one = TEST.lock();
        plug();
        for (card, option) in [(WIRED, "EnableGreenEthernet"), (WIFI, "MIMOPowerSaveMode"), (WIFI, TURN_OFF)] {
            let before = read(card, option).unwrap();
            let on = |c| savings(c).into_iter().find(|s| s.id == option).unwrap().on;
            let c = Change::adapter(card, "Net", option, false).unwrap();
            c.apply_for_test().unwrap();
            assert!(!on(card), "{option}");
            c.revert_for_test().unwrap();
            assert_eq!(read(card, option).unwrap(), before, "{option}");
        }
        // Somebody else had turned it off: on is what the driver brings.
        assert_eq!(value(WIRED, "*EEE", true).unwrap(), Some(RegValue::Sz("1".into())));
        assert_eq!(value(WIRED, "GigaLite", false).unwrap_err().code, "invalid");
        unplug();
    }

    #[test]
    fn the_history_says_on_and_off_and_not_the_numbers_of_the_driver() {
        let _one = TEST.lock();
        plug();
        for card in [WIRED, WIFI] {
            for s in savings(card).into_iter().filter(|s| s.on) {
                let line = Change::adapter(card, "Net", s.id, false).unwrap().line();
                let chosen = s.id == TURN_OFF || read(card, s.id).unwrap().is_some();
                let before = if chosen { Key::state_on } else { Key::change_none };
                assert!(line.before.is(before) && line.after.is(Key::state_off), "{}: {line:?}", s.id);
            }
        }
        unplug();
    }

    #[test]
    fn undoing_finds_the_card_after_the_driver_changed_and_accepts_that_it_is_gone() {
        let _one = TEST.lock();
        plug();
        let c = Change::adapter(WIFI, "Wi-Fi", "MIMOPowerSaveMode", false).unwrap();
        c.apply_for_test().unwrap();
        reinstall();
        c.revert_for_test().unwrap();
        assert_eq!(read(WIFI, "MIMOPowerSaveMode").unwrap(), Some(RegValue::Sz("0".into())));
        unplug();
        assert!(c.revert_for_test().is_ok(), "there is nothing left to give back");
        assert_eq!(c.apply_for_test().unwrap_err().code, "unsupported");
    }
}
