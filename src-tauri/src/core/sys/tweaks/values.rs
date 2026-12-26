//! Tweaks that are nothing but values of the Registry: what each choice writes, and how to read it back.

use super::{Choice, Reading, Tweak};
use crate::core::error::{ApiError, Res};
use crate::core::ip;
use crate::core::reg::{self, Hive, RegValue};
use crate::core::rollback::Change;
use crate::i18n::{msg, Arg, Key, Text};
use std::borrow::Cow;

const GAMEBAR: &str = r"Software\Microsoft\GameBar";
const GAME_STORE: &str = r"System\GameConfigStore";
pub const GAME_DVR: &str = r"Software\Microsoft\Windows\CurrentVersion\GameDVR";
pub const GFX: &str = r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers";
const DWM: &str = r"SOFTWARE\Microsoft\Windows\Dwm";
const MULTIMEDIA: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile";
const GAMES: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games";
const PRIORITY: &str = r"SYSTEM\CurrentControlSet\Control\PriorityControl";
const THROTTLING: &str = r"SYSTEM\CurrentControlSet\Control\Power\PowerThrottling";
const SESSION_POWER: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Power";
const FILE_SYSTEM: &str = r"SYSTEM\CurrentControlSet\Control\FileSystem";
const TCPIP: &str = r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces";
const DELIVERY: &str = r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization";
const AUDIO: &str = r"Software\Microsoft\Multimedia\Audio";
const STORE_APPS: &str = r"Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications";
const SEARCH: &str = r"Software\Microsoft\Windows\CurrentVersion\Search";
const EXPLORER_POLICY: &str = r"Software\Policies\Microsoft\Windows\Explorer";
const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const CONTENT: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const ENGAGEMENT: &str = r"Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement";
const ADVERTISING: &str = r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo";
const PRIVACY: &str = r"Software\Microsoft\Windows\CurrentVersion\Privacy";
const TELEMETRY_POLICY: &str = r"SOFTWARE\Policies\Microsoft\Windows\DataCollection";
/// Where the Settings app keeps what the person chose there.
const TELEMETRY_CHOICE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Is {
    Missing,
    Number(u32),
    Word(&'static str),
}
use Is::*;

impl Is {
    fn value(self) -> Option<RegValue> {
        match self {
            Missing => None,
            Number(n) => Some(RegValue::Dword(n)),
            Word(w) => Some(RegValue::Sz(w.into())),
        }
    }
    fn same(self, now: Option<&RegValue>) -> bool {
        match (self, now) {
            (Word(w), Some(RegValue::Sz(s) | RegValue::ExpandSz(s))) => w.eq_ignore_ascii_case(s),
            (Number(n), Some(v)) => v.as_u32() == Some(n),
            (Missing, None) => true,
            _ => false,
        }
    }
}

struct Value {
    hive: Hive,
    key: Cow<'static, str>,
    name: &'static str,
    /// What each choice writes.
    to: Vec<(Choice, Is)>,
    /// Other numbers that mean the same as a choice. `None` = the value doesn't exist.
    also: fn(Choice, Option<u32>) -> bool,
    /// Written along with the others, but what Windows has there says nothing.
    ignored: bool,
}

impl Value {
    fn new(hive: Hive, key: impl Into<Cow<'static, str>>, name: &'static str, to: &[(Choice, Is)]) -> Self {
        Self { hive, key: key.into(), name, to: to.to_vec(), also: |_, _| false, ignored: false }
    }
    fn also(self, also: fn(Choice, Option<u32>) -> bool) -> Self {
        Self { also, ..self }
    }
    /// What Windows has there, in words.
    fn now(&self) -> Text {
        Change::registry(self.hive, &self.key, self.name, None).map(|c| c.line().before).unwrap_or_default()
    }
    fn is(&self, choice: Choice) -> bool {
        self.means(choice, reg::read(self.hive, &self.key, self.name).ok().flatten().as_ref())
    }
    fn means(&self, choice: Choice, value: Option<&RegValue>) -> bool {
        let exact = self.to.iter().any(|(c, is)| *c == choice && is.same(value));
        exact || (self.also)(choice, value.and_then(RegValue::as_u32))
    }
}

/// A value of the person, with what it has with the tweak on and with Windows as it comes.
fn user(key: &'static str, name: &'static str, on: Is, off: Is) -> Value {
    Value::new(Hive::Hkcu, key, name, &[(Choice::On, on), (Choice::Off, off)])
}

/// The same, for the whole PC.
fn pc(key: impl Into<Cow<'static, str>>, name: &'static str, on: Is, off: Is) -> Value {
    Value::new(Hive::Hklm, key, name, &[(Choice::On, on), (Choice::Off, off)])
}

fn values(t: Tweak) -> Vec<Value> {
    use Choice::{Default, Even, Off, Short, Stable};
    match t {
        Tweak::GameMode => vec![
            // Missing means on: that is the default since Windows 10 1809.
            user(GAMEBAR, "AutoGameModeEnabled", Number(1), Number(0)).also(|c, n| c == Choice::On && n != Some(0)),
            // The name that it had before.
            Value { ignored: true, ..user(GAMEBAR, "AllowAutoGameMode", Number(1), Number(0)) },
        ],
        Tweak::DisableGameDvr => vec![
            user(GAME_STORE, "GameDVR_Enabled", Number(0), Number(1)),
            user(GAME_DVR, "AppCaptureEnabled", Number(0), Number(1)),
        ],
        Tweak::Hags => vec![pc(GFX, "HwSchMode", Number(2), Number(1))],
        Tweak::Mpo => vec![
            Value::new(Hive::Hklm, DWM, "OverlayMinFPS", &[(Default, Missing), (Stable, Number(0)), (Off, Missing)]),
            Value::new(Hive::Hklm, DWM, "OverlayTestMode", &[(Default, Missing), (Stable, Missing), (Off, Number(5))]),
        ],
        Tweak::GamesPriority => vec![
            // 10% of the CPU stays for the other programs, the least that Windows accepts.
            pc(MULTIMEDIA, "SystemResponsiveness", Number(10), Number(20)),
            pc(GAMES, "GPU Priority", Number(8), Number(8)),
            pc(GAMES, "Priority", Number(6), Number(2)),
            pc(GAMES, "Scheduling Category", Word("High"), Word("Medium")),
            pc(GAMES, "SFIO Priority", Word("High"), Word("Normal")),
        ],
        Tweak::Foreground => vec![Value::new(
            Hive::Hklm,
            PRIORITY,
            "Win32PrioritySeparation",
            &[(Default, Number(2)), (Short, Number(0x26)), (Even, Number(0x18))],
        )
        // Windows works the same way without the value.
        .also(|c, n| c == Default && n.is_none())],
        Tweak::FullscreenOptimizations => vec![
            user(GAME_STORE, "GameDVR_FSEBehaviorMode", Number(2), Number(0)),
            user(GAME_STORE, "GameDVR_DXGIHonorFSEWindowsCompatible", Number(1), Number(0)),
        ],
        Tweak::PowerThrottling => vec![pc(THROTTLING, "PowerThrottlingOff", Number(1), Missing)],
        Tweak::FastStartup => vec![pc(SESSION_POWER, "HiberbootEnabled", Number(0), Number(1))],
        Tweak::NtfsMetadata => vec![
            // The high bit says who chose: Windows or the person. The low one says that the dates are off.
            pc(FILE_SYSTEM, "NtfsDisableLastAccessUpdate", Number(0x8000_0001), Number(0x8000_0002))
                .also(|c, n| c == Choice::On && n.is_some_and(|n| n & 1 == 1)),
            pc(FILE_SYSTEM, "NtfsDisable8dot3NameCreation", Number(1), Number(2)),
        ],
        Tweak::Nagle => networks()
            .iter()
            .flat_map(|(guid, _)| {
                let key = format!(r"{TCPIP}\{guid}");
                ["TcpAckFrequency", "TCPNoDelay"].map(|name| pc(key.clone(), name, Number(1), Missing))
            })
            .collect(),
        Tweak::NetworkThrottling => vec![pc(MULTIMEDIA, "NetworkThrottlingIndex", Number(u32::MAX), Number(10))],
        // 99 and 100 also only talk to Microsoft.
        Tweak::DeliveryOptimization => {
            vec![pc(DELIVERY, "DODownloadMode", Number(0), Missing)
                .also(|c, n| c == Choice::On && matches!(n, Some(99 | 100)))]
        }
        Tweak::AudioDucking => vec![user(AUDIO, "UserDuckingPreference", Number(3), Missing)],
        Tweak::BackgroundApps => vec![
            user(STORE_APPS, "GlobalUserDisabled", Number(1), Missing),
            user(SEARCH, "BackgroundAppGlobalToggle", Number(0), Missing),
        ],
        Tweak::Suggestions => {
            let off = |key, name| user(key, name, Number(0), Number(1));
            let content = [
                "SystemPaneSuggestionsEnabled",
                "SilentInstalledAppsEnabled",
                "SoftLandingEnabled",
                "RotatingLockScreenOverlayEnabled",
                "SubscribedContent-310093Enabled",
                "SubscribedContent-338387Enabled",
                "SubscribedContent-338389Enabled",
                "SubscribedContent-338393Enabled",
                "SubscribedContent-353694Enabled",
                "SubscribedContent-353696Enabled",
            ];
            let mut all = vec![
                off(EXPLORER, "Start_IrisRecommendations"),
                off(EXPLORER, "Start_AccountNotifications"),
                off(EXPLORER, "ShowSyncProviderNotifications"),
            ];
            all.extend(content.map(|name| off(CONTENT, name)));
            all.push(off(ENGAGEMENT, "ScoobeSystemSettingEnabled"));
            all.push(off(ADVERTISING, "Enabled"));
            all.push(off(PRIVACY, "TailoredExperiencesWithDiagnosticDataEnabled"));
            all
        }
        Tweak::Telemetry => vec![pc(TELEMETRY_POLICY, "AllowTelemetry", Number(least_telemetry()), Missing)
            .also(|c, n| c == Choice::On && n.is_some_and(|n| n <= least_telemetry()))],
        Tweak::WebSearch => vec![
            user(SEARCH, "BingSearchEnabled", Number(0), Missing),
            user(EXPLORER_POLICY, "DisableSearchBoxSuggestions", Number(1), Missing),
        ],
        _ => vec![],
    }
}

/// The least that this edition sends to Microsoft: only the ones for companies and schools accept nothing at all.
fn least_telemetry() -> u32 {
    let edition =
        reg::read_str(Hive::Hklm, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "EditionID").unwrap_or_default();
    if ["Enterprise", "Education", "IoTEnterprise", "Server"].iter().any(|e| edition.starts_with(e)) {
        0
    } else {
        1
    }
}

/// Adapters connected to a router at this moment: (identifier, name).
fn networks() -> Vec<(String, String)> {
    #[cfg(test)]
    if let Some(all) = crate::core::pretend::get("tweaks:networks") {
        return all;
    }
    let all = ip::adapters().into_iter().filter(|a| a.gateway.is_some() && !a.guid.is_empty());
    all.map(|a| (a.guid, a.name)).collect()
}

pub fn read(t: Tweak) -> Res<Reading> {
    let all = values(t);
    if all.is_empty() {
        return Err(ApiError::unsupported(msg::tweak_no_network()));
    }
    let count: Vec<&Value> = all.iter().filter(|v| !v.ignored).collect();
    if t.choices().len() > 2 {
        let is = |c: Choice| count.iter().all(|v| v.is(c));
        return Ok(match t.choices().iter().find(|c| is(**c)) {
            Some(c) => Reading::of(*c),
            None => {
                let own = count.iter().filter(|v| !v.is(t.choices()[0])).map(|v| v.now()).collect();
                Reading::default().note(msg::tweak_other(Arg::List(own)))
            }
        });
    }
    let on = count.iter().filter(|v| v.is(Choice::On)).count();
    // Either of the two is enough.
    let enough = if t == Tweak::WebSearch { 1 } else { count.len() };
    let r = Reading::toggle(on >= enough);
    Ok(match t {
        Tweak::Nagle => {
            let names = networks().iter().map(|(_, name)| Text::plain(name)).collect();
            r.note(msg::tweak_adapters(Arg::List(names)))
        }
        // Without the policy, it's what the person chose in Settings that counts.
        Tweak::Telemetry if on == 0 && chosen_telemetry().is_some_and(|n| n <= least_telemetry()) => {
            Reading::toggle(true).fixed(Key::tweak_telemetry_chosen)
        }
        Tweak::DeliveryOptimization if on == 0 => r.note(Key::tweak_delivery_unknown),
        _ if on > 0 && on < enough => r.note(msg::tweak_some(on, count.len())),
        _ => r,
    })
}

/// Does the value that undoing `c` brings back mean `to`?
pub fn brings(t: Tweak, to: Choice, c: &Change) -> bool {
    let Change::Registry { path, name, before, .. } = c else { return false };
    values(t).iter().any(|v| v.name == name && v.key == *path && v.means(to, before.as_ref()))
}

fn chosen_telemetry() -> Option<u32> {
    reg::read_u32(Hive::Hklm, TELEMETRY_CHOICE, "AllowTelemetry")
}

pub fn changes(t: Tweak, to: Choice) -> Res<Vec<Change>> {
    let all = values(t);
    if all.is_empty() {
        return Err(ApiError::unsupported(msg::tweak_no_network()));
    }
    let write = |v: &Value| {
        let is = v.to.iter().find(|(c, _)| *c == to).map(|(_, is)| *is);
        is.map(|is| Change::registry(v.hive, &v.key, v.name, is.value()))
    };
    all.iter().filter_map(write).collect()
}

/// Every value as Windows brings it. Only for the tests.
#[cfg(test)]
pub fn factory() {
    let edition = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    reg::write(Hive::Hklm, edition, "EditionID", &RegValue::Sz("Core".into())).unwrap();
    reg::delete_value(Hive::Hklm, TELEMETRY_CHOICE, "AllowTelemetry").unwrap();
    for v in super::ALL.into_iter().flat_map(values) {
        // Windows leaves these out; the others come written, with the value of the first choice.
        let user = v.hive == Hive::Hkcu;
        match v.to.iter().find(|(c, _)| matches!(c, Choice::Off | Choice::Default)).and_then(|(_, is)| is.value()) {
            Some(value) if !user => reg::write(v.hive, &v.key, v.name, &value).unwrap(),
            _ => reg::delete_value(v.hive, &v.key, v.name).unwrap(),
        }
    }
}
