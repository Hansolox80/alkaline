//! Windows tweaks related to games: reading the real state and the reversible change of each one.

use super::{mouse, power};
use crate::core::error::{ApiError, Res};
use crate::core::providers::d3dkmt;
use crate::core::reg::{self, Hive, RegValue};
use crate::core::rollback::{Change, Entry, Rollback};
use crate::i18n::{msg, Key, Text};
use serde::{Deserialize, Serialize};

const GAMEBAR: &str = r"Software\Microsoft\GameBar";
const GAME_STORE: &str = r"System\GameConfigStore";
const GAME_DVR: &str = r"Software\Microsoft\Windows\CurrentVersion\GameDVR";
const GFX: &str = r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers";
const DX_USER: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
const DX_GLOBAL: &str = "DirectXUserGlobalSettings";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tweak {
    HighPerformance,
    GameMode,
    DisableGameDvr,
    Hags,
    WindowedOptimizations,
    DisableMouseAccel,
}

pub const ALL: [Tweak; 6] = [
    Tweak::HighPerformance,
    Tweak::GameMode,
    Tweak::DisableGameDvr,
    Tweak::Hags,
    Tweak::WindowedOptimizations,
    Tweak::DisableMouseAccel,
];

impl Tweak {
    pub fn title(self) -> Key {
        match self {
            Self::HighPerformance => Key::tweak_high_performance,
            Self::GameMode => Key::tweak_game_mode,
            Self::DisableGameDvr => Key::tweak_game_dvr,
            Self::Hags => Key::tweak_hags,
            Self::WindowedOptimizations => Key::tweak_windowed,
            Self::DisableMouseAccel => Key::tweak_mouse,
        }
    }
    pub fn detail(self) -> Key {
        match self {
            Self::HighPerformance => Key::tweak_high_performance_about,
            Self::GameMode => Key::tweak_game_mode_about,
            Self::DisableGameDvr => Key::tweak_game_dvr_about,
            Self::Hags => Key::tweak_hags_about,
            Self::WindowedOptimizations => Key::tweak_windowed_about,
            Self::DisableMouseAccel => Key::tweak_mouse_about,
        }
    }
    pub fn needs_admin(self) -> bool {
        matches!(self, Self::Hags)
    }
    pub fn needs_reboot(self) -> bool {
        matches!(self, Self::Hags)
    }

    /// `Ok(true)` = the recommended setting is already in effect.
    pub fn is_on(self) -> Res<bool> {
        let u = |h, k, n| reg::read_u32(h, k, n);
        Ok(match self {
            Self::HighPerformance => {
                let a = power::active()?;
                a == power::HIGH_PERFORMANCE || a == power::ULTIMATE || is_performance_copy(&a)
            }
            // Missing means on: that is the default since Windows 10 1809.
            Self::GameMode => u(Hive::Hkcu, GAMEBAR, "AutoGameModeEnabled").unwrap_or(1) != 0,
            Self::DisableGameDvr => {
                u(Hive::Hkcu, GAME_STORE, "GameDVR_Enabled").unwrap_or(1) == 0
                    && u(Hive::Hkcu, GAME_DVR, "AppCaptureEnabled").unwrap_or(1) == 0
            }
            Self::Hags => {
                let now = d3dkmt::hw_sched_any();
                if !now.supported {
                    return Err(ApiError::unsupported(msg::tweak_no_hags()));
                }
                // The registry holds the choice, which only takes effect after a restart. Missing = the driver's
                // default.
                u(Hive::Hklm, GFX, "HwSchMode").map_or(now.enabled, |v| v == 2)
            }
            Self::WindowedOptimizations => {
                let s = reg::read_str(Hive::Hkcu, DX_USER, DX_GLOBAL).unwrap_or_default();
                get_pair(&s, "SwapEffectUpgradeEnable").as_deref() == Some("1")
            }
            Self::DisableMouseAccel => mouse::get()? == [0, 0, 0],
        })
    }

    /// Changes needed to turn the recommended setting on (`on`) or off.
    pub fn changes(self, on: bool) -> Res<Vec<Change>> {
        let dw = |v: u32| Some(RegValue::Dword(v));
        Ok(match self {
            Self::HighPerformance => {
                let g = if on { power::ensure_scheme(power::HIGH_PERFORMANCE)? } else { power::BALANCED.to_string() };
                vec![Change::power_scheme(&g)?]
            }
            Self::GameMode => vec![
                Change::registry(Hive::Hkcu, GAMEBAR, "AutoGameModeEnabled", dw(on as u32))?,
                Change::registry(Hive::Hkcu, GAMEBAR, "AllowAutoGameMode", dw(on as u32))?,
            ],
            Self::DisableGameDvr => vec![
                Change::registry(Hive::Hkcu, GAME_STORE, "GameDVR_Enabled", dw(!on as u32))?,
                Change::registry(Hive::Hkcu, GAME_DVR, "AppCaptureEnabled", dw(!on as u32))?,
            ],
            Self::Hags => vec![Change::registry(Hive::Hklm, GFX, "HwSchMode", dw(if on { 2 } else { 1 }))?],
            Self::WindowedOptimizations => {
                let s = reg::read_str(Hive::Hkcu, DX_USER, DX_GLOBAL).unwrap_or_default();
                let new = set_pair(&s, "SwapEffectUpgradeEnable", if on { "1" } else { "0" });
                vec![Change::registry(Hive::Hkcu, DX_USER, DX_GLOBAL, Some(RegValue::Sz(new)))?]
            }
            Self::DisableMouseAccel => {
                vec![Change::mouse(if on { [0, 0, 0] } else { [6, 10, 1] })?]
            }
        })
    }
}

impl Tweak {
    /// What alkaline changed in this setting and is still in effect. Temporary changes from the profiles don't count.
    pub fn active(self, rb: &Rollback) -> Vec<Entry> {
        let targets: Vec<Text> = self.changes(false).unwrap_or_default().iter().map(|c| c.target()).collect();
        rb.list()
            .into_iter()
            .filter(|e| e.is_active() && e.module != "profiles" && targets.contains(&e.target))
            .collect()
    }

    /// Goes back to what it was before alkaline. Returns how many changes were undone.
    pub fn undo(self, rb: &Rollback) -> Res<usize> {
        let ids: Vec<u64> = self.active(rb).iter().map(|e| e.id).collect();
        for id in &ids {
            rb.revert(*id)?;
        }
        Ok(ids.len())
    }

    /// Turns it on or off. When the requested state is the original one, undoes the change instead of stacking another.
    pub fn set(self, rb: &Rollback, module: &str, on: bool) -> Res<usize> {
        if self.is_on()? == on {
            return Ok(0);
        }
        let mut n = self.undo(rb)?;
        if self.is_on()? != on {
            for c in self.changes(on)? {
                n += rb.apply_with(module, self.title(), c, self.needs_reboot())?.is_some() as usize;
            }
        }
        Ok(n)
    }

    /// The choice was already made, but Windows only applies it after a restart.
    pub fn pending(self) -> bool {
        self == Self::Hags && self.is_on().is_ok_and(|on| on != d3dkmt::hw_sched_any().enabled)
    }
}

/// Continuous capture ("record what happened") is on. It comes off from the factory.
pub fn records_background() -> bool {
    reg::read_u32(Hive::Hkcu, GAME_DVR, "HistoricalCaptureEnabled").unwrap_or(0) != 0
        && Tweak::DisableGameDvr.is_on().is_ok_and(|off| !off)
}

/// Copies of High Performance made by `powercfg -duplicatescheme` have another GUID and the same name. The names are
/// the ones that Windows uses in each language.
fn is_performance_copy(guid: &str) -> bool {
    power::list().iter().any(|s| {
        s.guid == guid && {
            let n = s.name.to_lowercase();
            n.contains("alto desempenho")
                || n.contains("high performance")
                || n.contains("desempenho máximo")
                || n.contains("ultimate")
        }
    })
}

/// The value is a "Key=Value;" list shared with other graphics settings.
fn get_pair(s: &str, key: &str) -> Option<String> {
    s.split(';')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case(key))
        .map(|(_, v)| v.trim().to_string())
}

fn set_pair(s: &str, key: &str, value: &str) -> String {
    let mut out: String = s
        .split(';')
        .filter(|p| !p.trim().is_empty())
        .filter(|p| !p.split('=').next().unwrap_or("").trim().eq_ignore_ascii_case(key))
        .map(|p| format!("{};", p.trim()))
        .collect();
    out.push_str(&format!("{key}={value};"));
    out
}

/// The tests that touch the user's real settings can't run together.
#[cfg(test)]
pub static TEST: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};

    #[test]
    fn the_preference_list_keeps_the_others() {
        let s = "VRROptimizeEnable=1;SwapEffectUpgradeEnable=0;";
        assert_eq!(get_pair(s, "swapeffectupgradeenable").as_deref(), Some("0"));
        assert_eq!(set_pair(s, "SwapEffectUpgradeEnable", "1"), "VRROptimizeEnable=1;SwapEffectUpgradeEnable=1;");
        assert_eq!(set_pair("", "A", "1"), "A=1;");
    }

    #[test]
    fn turns_user_tweaks_on_and_undoes_them() {
        let _one = TEST.lock();
        let rb = Rollback::load(&Paths::at(temp_dir("tweaks")));
        for t in [Tweak::GameMode, Tweak::DisableGameDvr, Tweak::WindowedOptimizations] {
            let before = t.is_on().unwrap();
            for c in t.changes(!before).unwrap() {
                rb.apply("optimizer", t.title(), c).unwrap();
            }
            assert_eq!(t.is_on().unwrap(), !before, "{t:?}");
            let (_, errs) = rb.revert_all(None);
            assert!(errs.is_empty(), "{errs:?}");
            assert_eq!(t.is_on().unwrap(), before, "{t:?}");
        }
    }

    #[test]
    fn the_switch_returns_to_the_original_without_stacking() {
        let _one = TEST.lock();
        let rb = Rollback::load(&Paths::at(temp_dir("tweaks-set")));
        let t = Tweak::DisableGameDvr;
        let before = t.is_on().unwrap();
        assert_eq!(t.set(&rb, "optimizer", before).unwrap(), 0);
        assert!(t.set(&rb, "optimizer", !before).unwrap() > 0);
        assert_eq!((t.is_on().unwrap(), t.active(&rb).is_empty()), (!before, false));
        t.set(&rb, "optimizer", before).unwrap();
        assert_eq!((t.is_on().unwrap(), rb.active_count()), (before, 0));
    }
}
