//! Windows tweaks: reading the real state and the reversible change of each one.
//!
//! The state always comes from Windows, never from what alkaline remembers having done. Turning one off gives back what was
//! there before alkaline; when it was somebody else who changed it, it goes to the value that Windows has from the factory.

mod cpu;
mod values;

use super::{compression, hibernation, hotkeys, mouse};
use crate::core::error::{ApiError, Res};
use crate::core::fmt::Size;
use crate::core::providers::d3dkmt;
use crate::core::reg::{self, Hive, RegValue};
use crate::core::rollback::{Change, Entry, Line, Rollback, Shown, DX_LIST};
use crate::core::win::{boot_time_ms, memory};
use crate::i18n::{msg, Arg, Key, Text};
use serde::{Deserialize, Serialize};

const DX_USER: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tweak {
    GameMode,
    DisableGameDvr,
    Hags,
    WindowedOptimizations,
    Mpo,
    GamesPriority,
    Foreground,
    FullscreenOptimizations,

    /// Until 1.0.1 it was only the High Performance plan.
    #[serde(alias = "high_performance")]
    PowerPlan,
    CoreParking,
    Turbo,
    PowerThrottling,
    UsbSuspend,
    PcieSavings,

    FastStartup,
    Hibernation,
    NtfsMetadata,
    MemoryCompression,

    Nagle,
    NetworkThrottling,
    DeliveryOptimization,

    DisableMouseAccel,
    AccessibilityShortcuts,
    AudioDucking,

    BackgroundApps,
    Suggestions,
    Telemetry,
    WebSearch,
}

/// In the order of the screen.
pub const ALL: [Tweak; 28] = {
    use Tweak::*;
    [
        GameMode,
        DisableGameDvr,
        Hags,
        WindowedOptimizations,
        Mpo,
        GamesPriority,
        Foreground,
        FullscreenOptimizations,
        PowerPlan,
        CoreParking,
        Turbo,
        PowerThrottling,
        UsbSuspend,
        PcieSavings,
        FastStartup,
        Hibernation,
        NtfsMetadata,
        MemoryCompression,
        Nagle,
        NetworkThrottling,
        DeliveryOptimization,
        DisableMouseAccel,
        AccessibilityShortcuts,
        AudioDucking,
        BackgroundApps,
        Suggestions,
        Telemetry,
        WebSearch,
    ]
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Graphics,
    Processor,
    Memory,
    Network,
    Input,
    Privacy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Nothing that somebody who doesn't know it would miss.
    Safe,
    /// Costs something, or Microsoft doesn't document it: worth reading before.
    Advanced,
}

/// When Windows starts using it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Starts {
    Now,
    SignIn,
    Restart,
}

/// What a tweak can be set to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Off,
    On,
    /// As Windows comes.
    Default,
    Stable,
    Short,
    Even,
    Balanced,
    High,
    Ultimate,
    Efficient,
}

impl Choice {
    pub fn name(self) -> Key {
        match self {
            Self::Off => Key::state_off,
            Self::On => Key::state_on,
            Self::Default => Key::choice_default,
            Self::Stable => Key::choice_stable,
            Self::Short => Key::choice_short,
            Self::Even => Key::choice_even,
            Self::Balanced => Key::choice_balanced,
            Self::High => Key::plan_high,
            Self::Ultimate => Key::choice_ultimate,
            Self::Efficient => Key::choice_efficient,
        }
    }
}

/// What Windows has now.
#[derive(Clone, Debug, Default)]
pub struct Reading {
    /// `None`: something that isn't any of the choices, set by the person or by another program.
    pub choice: Option<Choice>,
    /// What is worth knowing about this PC before choosing.
    pub note: Option<Text>,
    /// There is nothing to choose here, and `note` says why.
    pub fixed: bool,
}

impl Reading {
    fn of(choice: Choice) -> Self {
        Self { choice: Some(choice), ..Self::default() }
    }
    fn toggle(on: bool) -> Self {
        Self::of(if on { Choice::On } else { Choice::Off })
    }
    fn note(self, note: impl Into<Text>) -> Self {
        Self { note: Some(note.into()), ..self }
    }
    fn fixed(self, why: impl Into<Text>) -> Self {
        Self { fixed: true, ..self.note(why) }
    }
}

/// The state of a tweak, with what alkaline did to it.
#[derive(Clone, Debug)]
pub struct State {
    pub reading: Reading,
    /// Already chosen, waiting for Windows to restart.
    pub pending: bool,
    /// When alkaline changed it, while that can still be undone.
    pub changed: Option<u64>,
}

impl Tweak {
    pub fn group(self) -> Group {
        use Tweak::*;
        match self {
            GameMode
            | DisableGameDvr
            | Hags
            | WindowedOptimizations
            | Mpo
            | GamesPriority
            | Foreground
            | FullscreenOptimizations => Group::Graphics,
            PowerPlan | CoreParking | Turbo | PowerThrottling | UsbSuspend | PcieSavings => Group::Processor,
            FastStartup | Hibernation | NtfsMetadata | MemoryCompression => Group::Memory,
            Nagle | NetworkThrottling | DeliveryOptimization => Group::Network,
            DisableMouseAccel | AccessibilityShortcuts | AudioDucking => Group::Input,
            BackgroundApps | Suggestions | Telemetry | WebSearch => Group::Privacy,
        }
    }

    pub fn level(self) -> Level {
        use Tweak::*;
        match self {
            Mpo
            | Foreground
            | FullscreenOptimizations
            | Turbo
            | Hibernation
            | NtfsMetadata
            | MemoryCompression
            | Nagle
            | NetworkThrottling
            | BackgroundApps => Level::Advanced,
            _ => Level::Safe,
        }
    }

    pub fn needs_admin(self) -> bool {
        use Tweak::*;
        matches!(
            self,
            Hags | Mpo
                | GamesPriority
                | Foreground
                | PowerThrottling
                | FastStartup
                | Hibernation
                | NtfsMetadata
                | MemoryCompression
                | Nagle
                | NetworkThrottling
                | DeliveryOptimization
                | Telemetry
                | WebSearch
        )
    }

    pub fn starts(self) -> Starts {
        use Tweak::*;
        match self {
            Hags | Mpo | GamesPriority | Foreground | PowerThrottling | NtfsMetadata | MemoryCompression | Nagle
            | NetworkThrottling => Starts::Restart,
            AudioDucking | BackgroundApps | Suggestions | WebSearch => Starts::SignIn,
            _ => Starts::Now,
        }
    }

    pub fn needs_reboot(self) -> bool {
        self.starts() == Starts::Restart
    }

    pub fn choices(self) -> &'static [Choice] {
        use Choice::*;
        match self {
            Self::Mpo => &[Default, Stable, Off],
            Self::Foreground => &[Default, Short, Even],
            Self::PowerPlan => &[Balanced, High, Ultimate],
            Self::Turbo => &[Default, Efficient, Off],
            _ => &[Off, On],
        }
    }

    pub fn title(self) -> Key {
        self.texts()[0]
    }

    /// One line for the screen.
    pub fn detail(self) -> Key {
        self.texts()[1]
    }

    /// When it helps and what it costs.
    pub fn more(self) -> Key {
        self.texts()[2]
    }

    fn texts(self) -> [Key; 3] {
        use Key as K;
        match self {
            Self::GameMode => [K::tweak_game_mode, K::tweak_game_mode_about, K::tweak_game_mode_more],
            Self::DisableGameDvr => [K::tweak_game_dvr, K::tweak_game_dvr_about, K::tweak_game_dvr_more],
            Self::Hags => [K::tweak_hags, K::tweak_hags_about, K::tweak_hags_more],
            Self::WindowedOptimizations => [K::tweak_windowed, K::tweak_windowed_about, K::tweak_windowed_more],
            Self::Mpo => [K::tweak_mpo, K::tweak_mpo_about, K::tweak_mpo_more],
            Self::GamesPriority => [K::tweak_mmcss, K::tweak_mmcss_about, K::tweak_mmcss_more],
            Self::Foreground => [K::tweak_foreground, K::tweak_foreground_about, K::tweak_foreground_more],
            Self::FullscreenOptimizations => [K::tweak_fso, K::tweak_fso_about, K::tweak_fso_more],
            Self::PowerPlan => [K::tweak_plan, K::tweak_plan_about, K::tweak_plan_more],
            Self::CoreParking => [K::tweak_parking, K::tweak_parking_about, K::tweak_parking_more],
            Self::Turbo => [K::tweak_turbo, K::tweak_turbo_about, K::tweak_turbo_more],
            Self::PowerThrottling => [K::tweak_throttling, K::tweak_throttling_about, K::tweak_throttling_more],
            Self::UsbSuspend => [K::tweak_usb, K::tweak_usb_about, K::tweak_usb_more],
            Self::PcieSavings => [K::tweak_pcie, K::tweak_pcie_about, K::tweak_pcie_more],
            Self::FastStartup => [K::tweak_fast_startup, K::tweak_fast_startup_about, K::tweak_fast_startup_more],
            Self::Hibernation => [K::tweak_hibernation, K::tweak_hibernation_about, K::tweak_hibernation_more],
            Self::NtfsMetadata => [K::tweak_ntfs, K::tweak_ntfs_about, K::tweak_ntfs_more],
            Self::MemoryCompression => [K::tweak_compression, K::tweak_compression_about, K::tweak_compression_more],
            Self::Nagle => [K::tweak_nagle, K::tweak_nagle_about, K::tweak_nagle_more],
            Self::NetworkThrottling => [K::tweak_net_limit, K::tweak_net_limit_about, K::tweak_net_limit_more],
            Self::DeliveryOptimization => [K::tweak_delivery, K::tweak_delivery_about, K::tweak_delivery_more],
            Self::DisableMouseAccel => [K::tweak_mouse, K::tweak_mouse_about, K::tweak_mouse_more],
            Self::AccessibilityShortcuts => [K::tweak_hotkeys, K::tweak_hotkeys_about, K::tweak_hotkeys_more],
            Self::AudioDucking => [K::tweak_ducking, K::tweak_ducking_about, K::tweak_ducking_more],
            Self::BackgroundApps => [K::tweak_store_apps, K::tweak_store_apps_about, K::tweak_store_apps_more],
            Self::Suggestions => [K::tweak_tips, K::tweak_tips_about, K::tweak_tips_more],
            Self::Telemetry => [K::tweak_telemetry, K::tweak_telemetry_about, K::tweak_telemetry_more],
            Self::WebSearch => [K::tweak_web_search, K::tweak_web_search_about, K::tweak_web_search_more],
        }
    }

    /// What Windows has now. An error means that this PC doesn't have the setting, and says why.
    pub fn read(self) -> Res<Reading> {
        Ok(match self {
            Self::Hags => {
                let now = d3dkmt::hw_sched_any();
                if !now.supported {
                    return Err(ApiError::unsupported(msg::tweak_no_hags()));
                }
                // The registry holds the choice, which only takes effect after a restart. Missing = the driver's default.
                let chosen = reg::read_u32(Hive::Hklm, values::GFX, "HwSchMode");
                Reading::toggle(chosen.map_or(now.enabled, |v| v == 2))
            }
            Self::WindowedOptimizations => {
                let list = reg::read_str(Hive::Hkcu, DX_USER, DX_LIST).unwrap_or_default();
                match get_pair(&list, "SwapEffectUpgradeEnable") {
                    Some(v) => Reading::toggle(v == "1"),
                    None => Reading::toggle(false).note(Key::tweak_windowed_unset),
                }
            }
            Self::PowerPlan => cpu::plan()?,
            Self::CoreParking => cpu::parking()?,
            Self::Turbo => cpu::turbo()?,
            Self::UsbSuspend | Self::PcieSavings => cpu::plugged(self)?,
            Self::FastStartup if !hibernation::state().on => Reading::toggle(true).fixed(Key::tweak_fast_startup_gone),
            Self::Hibernation => {
                let on = hibernation::state().on;
                if !on && !hibernation::supported() {
                    return Err(ApiError::unsupported(msg::tweak_no_hibernation()));
                }
                let size = hibernation::file_size().filter(|_| on);
                let r = Reading::toggle(!on);
                match size {
                    Some(n) => r.note(msg::tweak_hibernation_frees(Size(n))),
                    None => r,
                }
            }
            Self::MemoryCompression => {
                let now = compression::store();
                // What was chosen only takes effect when Windows restarts.
                let on = compression::enabled()?;
                let r = Reading::toggle(!on);
                let (Some(now), true) = (now, on) else { return Ok(r) };
                let ram = ram();
                if ram < ENOUGH_RAM {
                    return Ok(r.fixed(msg::tweak_compression_little(Size(ram))));
                }
                r.note(match now.saved() {
                    Some(n) => msg::tweak_compression_saves(Size(n)),
                    None => msg::tweak_compression_admin(Size(now.used)),
                })
            }
            Self::DisableMouseAccel => Reading::toggle(mouse::get()? == [0, 0, 0]),
            Self::AccessibilityShortcuts => Reading::toggle(!hotkeys::any_on(hotkeys::get()?)),
            _ => values::read(self)?,
        })
    }

    /// The recommended setting, or anything beyond how Windows comes, is in effect.
    pub fn is_on(self) -> Res<bool> {
        Ok(self.read()?.choice.is_some_and(|c| c == Choice::On || (self.choices().len() > 2 && c != self.choices()[0])))
    }

    /// What has to change to get to `to`. The settings of the power plan go to `plan`.
    fn changes(self, to: Choice, plan: &str) -> Res<Vec<Change>> {
        if !self.choices().contains(&to) {
            return Err(ApiError::invalid(msg::tweak_no_choice()));
        }
        let on = to == Choice::On;
        Ok(match self {
            Self::WindowedOptimizations => {
                let list = reg::read_str(Hive::Hkcu, DX_USER, DX_LIST).unwrap_or_default();
                let new = set_pair(&list, "SwapEffectUpgradeEnable", if on { "1" } else { "0" });
                vec![Change::registry(Hive::Hkcu, DX_USER, DX_LIST, Some(RegValue::Sz(new)))?]
            }
            Self::PowerPlan => vec![Change::power_scheme(&cpu::plan_for(to)?)?],
            Self::CoreParking => cpu::parking_changes(plan, on)?,
            Self::Turbo => cpu::turbo_changes(plan, to)?,
            Self::UsbSuspend | Self::PcieSavings => vec![cpu::plugged_change(self, plan, on)?],
            Self::Hibernation => vec![Change::hibernation(!on)],
            Self::MemoryCompression => vec![Change::memory_compression(!on)?],
            Self::DisableMouseAccel => vec![Change::mouse(if on { [0, 0, 0] } else { [6, 10, 1] })?],
            Self::AccessibilityShortcuts => vec![Change::hotkeys(!on)?],
            _ => values::changes(self, to)?,
        })
    }

    /// The names of what it writes, for whoever wants to look for them.
    pub fn writes(self) -> Vec<Text> {
        let mut out: Vec<Text> = vec![];
        if self == Self::MemoryCompression {
            // Finding out what would change asks WMI, which takes long for a name.
            return vec![Key::rollback_compression.into()];
        }
        // The other choices of a tweak write to the same places.
        for c in self.changes(self.choices()[1], &cpu::active_plan()).unwrap_or_default() {
            let what = c.line().what;
            if !out.contains(&what) {
                out.push(what);
            }
        }
        out
    }

    /// How it shows up in the history.
    fn record(self, to: Choice) -> Text {
        // These have the name of a part of Windows, and not of a change. Off isn't how Windows comes.
        let part = matches!(self, Self::GameMode | Self::Hags | Self::WindowedOptimizations);
        match to {
            Choice::On if !part => self.title().into(),
            Choice::Off if !part && self.choices().len() == 2 => msg::tweak_back(self.title()),
            _ => msg::tweak_chosen(self.title(), to.name()),
        }
    }

    /// Was this written by this tweak? The changes of the profiles, of Eco Mode and of the mode for AI have titles of their
    /// own.
    pub fn wrote(self, e: &Entry) -> bool {
        let ours = |t: &Text| t.is(self.title()) || (self == Self::PowerPlan && t.is(Key::tweak_high_performance));
        ours(&e.title)
            || matches!(&e.title, Text::Message(Key::tweak_back | Key::tweak_chosen, args)
                if matches!(args.first(), Some(Arg::Text(t)) if ours(t)))
    }

    /// What alkaline changed in this setting and is still in effect, from the newest to the oldest.
    pub fn active(self, rb: &Rollback) -> Vec<Entry> {
        rb.list().into_iter().filter(|e| e.is_active() && self.wrote(e)).collect()
    }

    pub fn state(self, rb: &Rollback) -> Res<State> {
        let mut reading = self.read()?;
        let all: Vec<Entry> = rb.list().into_iter().filter(|e| self.wrote(e)).collect();
        let ours: Vec<&Entry> = all.iter().filter(|e| e.is_active()).collect();
        let boot = boot_time_ms();
        // Without Administrator, Windows only shows how the compression was when it started.
        if let Some(Entry { ts, change: Change::MemoryCompression { after, .. }, .. }) = ours.first() {
            if *ts > boot && !compression::tells() {
                reading.choice = Some(if *after { Choice::Off } else { Choice::On });
            }
        }
        // Changed after Windows started, or undone after having started with it.
        let since = |e: &Entry| match e.reverted_ts {
            None => e.ts > boot,
            Some(t) => e.ts < boot && t > boot,
        };
        let waits = self == Self::Hags && (reading.choice == Some(Choice::On)) != d3dkmt::hw_sched_any().enabled;
        // What alkaline changed can always be undone.
        reading.fixed &= ours.is_empty();
        Ok(State {
            reading,
            pending: self.needs_reboot() && (waits || all.iter().any(since)),
            changed: ours.iter().map(|e| e.ts).min(),
        })
    }

    /// Goes back to what it was before alkaline. Returns how many changes were undone.
    pub fn undo(self, rb: &Rollback) -> Res<usize> {
        let ids: Vec<u64> = self.active(rb).iter().map(|e| e.id).collect();
        for id in &ids {
            rb.revert(*id)?;
        }
        Ok(ids.len())
    }

    /// When the requested state is the original one, undoes the change instead of stacking another.
    pub fn choose(self, rb: &Rollback, module: &str, to: Choice) -> Res<usize> {
        let now = self.state(rb)?;
        if now.reading.choice == Some(to) {
            return Ok(0);
        }
        if now.reading.fixed {
            return Err(ApiError::unsupported(now.reading.note.unwrap_or_default()));
        }
        let enough = self.undoing_is_enough(&self.active(rb), to, &self.changes(to, &cpu::active_plan())?);
        let n = self.undo(rb)?;
        if enough {
            return Ok(n);
        }
        let changes = self.changes(to, &cpu::active_plan())?;
        Ok(n + rb.apply_many(module, self.record(to), changes, self.needs_reboot())?.len())
    }

    /// Turns the recommended setting on, or goes back to how Windows comes.
    pub fn set(self, rb: &Rollback, module: &str, on: bool) -> Res<usize> {
        self.choose(rb, module, self.choices()[on as usize])
    }

    /// What `choose` would change, without changing it. `plan` is the power plan that will be in use.
    pub fn preview(self, rb: &Rollback, to: Choice, plan: &str) -> Res<Vec<Line>> {
        let now = self.state(rb)?.reading;
        if now.choice == Some(to) {
            return Ok(vec![]);
        }
        if now.fixed {
            return Err(ApiError::unsupported(now.note.unwrap_or_default()));
        }
        let back = self.active(rb);
        // The oldest change of each thing holds the value that comes back, and Windows may have another one by now.
        let mut undone: Vec<Change> = vec![];
        for c in back.iter().rev().filter_map(|e| e.change.undoing()) {
            if !undone.iter().any(|u| u.target() == c.target()) {
                undone.push(c);
            }
        }
        let new = self.changes(to, plan)?;
        let all = match self.undoing_is_enough(&back, to, &new) {
            true => undone,
            false => {
                undone.retain(|u| new.iter().all(|c| c.target() != u.target()));
                undone.into_iter().chain(new).collect()
            }
        };
        let mut shown = vec![];
        all.iter().filter(|c| !c.is_noop()).for_each(|c| Shown::add(&mut shown, c, false));
        Ok(shown.into_iter().map(|s| s.line).collect())
    }

    /// Does `to` come back just by undoing what alkaline did (`back`), or was there something else before it? `new` is
    /// what `to` writes.
    fn undoing_is_enough(self, back: &[Entry], to: Choice, new: &[Change]) -> bool {
        let Some(last) = back.first() else { return false };
        if self.choices().len() == 2 {
            // Something only gets into the history when it was the other way around before.
            let turned_off = match &last.title {
                Text::Message(Key::tweak_back, _) => true,
                Text::Message(Key::tweak_chosen, args) => {
                    matches!(args.get(1), Some(Arg::Text(t)) if t.is(Key::state_off))
                }
                _ => false,
            };
            return turned_off == (to == Choice::On);
        }
        new.iter().all(|c| match back.iter().rfind(|e| e.target == c.target()) {
            Some(e) => e.change.gives_back(c) || values::brings(self, to, &e.change),
            None => c.is_noop(),
        })
    }
}

/// The plan in which a set of choices will write the settings of the CPU: the one that the set itself turns on, or the
/// one in use.
pub fn plan_after(items: &[(Tweak, Choice)]) -> String {
    let chosen = items.iter().find(|(t, _)| *t == Tweak::PowerPlan).and_then(|(_, c)| cpu::plan_for(*c).ok());
    chosen.unwrap_or_else(cpu::active_plan)
}

/// From this much on, a PC does well without memory compression. Windows doesn't count what the devices reserve, so a PC
/// with 32 GB shows a little less.
const ENOUGH_RAM: u64 = 30 << 30;

fn ram() -> u64 {
    #[cfg(test)]
    if let Some(n) = crate::core::pretend::get("tweaks:ram") {
        return n;
    }
    memory().0
}

/// Continuous capture ("record what happened") is on. It comes off from the factory.
pub fn records_background() -> bool {
    reg::read_u32(Hive::Hkcu, values::GAME_DVR, "HistoricalCaptureEnabled").unwrap_or(0) != 0
        && Tweak::DisableGameDvr.is_on().is_ok_and(|off| !off)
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

/// The tests that touch the same settings can't run together.
#[cfg(test)]
pub static TEST: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

/// A Windows 11 as it comes, on a laptop with 64 GB of RAM, an Intel CPU and one network. Only for the tests, which hold the
/// lock while they use it.
#[cfg(test)]
pub fn factory_windows() -> parking_lot::MutexGuard<'static, ()> {
    let lock = TEST.lock();
    reset_windows();
    lock
}

#[cfg(test)]
fn reset_windows() {
    use crate::core::pretend::put;
    use crate::core::sys::power::*;
    put("tweaks:ram", &(64u64 << 30));
    put("tweaks:networks", &[("{11111111-1111-1111-1111-111111111111}", "Ethernet")]);
    put("turbo:exists", &true);
    put("turbo:efficient", &3400);
    put("power:active", &BALANCED);
    put("power:plans", &[BALANCED]);
    let factory = [
        (PROC_BOOST, (2, 2)),
        (PROC_MAX_CLOCKS[0], (0, 0)),
        (PROC_MAX_CLOCKS[1], (0, 0)),
        (PROC_MIN_CORES[0], (10, 10)),
        (PROC_MIN_CORES[1], (10, 10)),
        (PROC_MAX_STATES[0], (100, 100)),
        (PROC_MAX_STATES[1], (100, 100)),
        (PROC_MAX_STATES[2], (100, 100)),
        (USB_SUSPEND, (1, 1)),
        (PCIE_ASPM, (1, 2)),
    ];
    for (setting, value) in factory {
        put(&format!("power:default:{setting}"), &Some(value));
        // Windows hides the other two and still reads them. Their copies only exist when they are turned on.
        for plan in [BALANCED, HIGH_PERFORMANCE, ULTIMATE] {
            put(&format!("power:{plan}:{setting}"), &value);
        }
    }
    put("hibernation:supported", &true);
    put("hibernation:state", &hibernation::State { on: true, kind: None, percent: None });
    put("hibernation:file", &(6u64 << 30));
    put("compression:now", &true);
    put("compression:set", &true);
    put("hotkeys", &[510, 126, 62]);
    put("mouse", &[6, 10, 1]);
    values::factory();
    let _ = reg::delete_value(Hive::Hkcu, DX_USER, DX_LIST);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::pretend;
    use crate::core::sys::power::*;
    use serde_json::Value;
    use std::collections::{BTreeMap, HashSet};

    /// HAGS depends on the graphics driver, which the tests don't have.
    fn testable() -> impl Iterator<Item = Tweak> {
        ALL.into_iter().filter(|t| *t != Tweak::Hags)
    }

    fn engine(tag: &str) -> Rollback {
        Rollback::load(&Paths::at(temp_dir(tag)))
    }

    fn now(t: Tweak, rb: &Rollback) -> Option<Choice> {
        t.state(rb).unwrap().reading.choice
    }

    /// Everything that the tweak touches, as Windows has it.
    fn everything(t: Tweak) -> Vec<(Text, Text)> {
        let all = t.choices().iter().flat_map(|c| t.changes(*c, &cpu::active_plan()).unwrap());
        all.map(|c| (c.target(), c.line().before)).collect()
    }

    #[test]
    fn the_preference_list_keeps_the_others() {
        let s = "VRROptimizeEnable=1;SwapEffectUpgradeEnable=0;";
        assert_eq!(get_pair(s, "swapeffectupgradeenable").as_deref(), Some("0"));
        assert_eq!(set_pair(s, "SwapEffectUpgradeEnable", "1"), "VRROptimizeEnable=1;SwapEffectUpgradeEnable=1;");
        assert_eq!(set_pair("", "A", "1"), "A=1;");
    }

    #[test]
    fn the_priority_of_the_window_in_use_comes_without_a_value() {
        let _windows = factory_windows();
        let key = r"SYSTEM\CurrentControlSet\Control\PriorityControl";
        reg::delete_value(Hive::Hklm, key, "Win32PrioritySeparation").unwrap();
        let rb = engine("tw-foreground");
        assert_eq!(now(Tweak::Foreground, &rb), Some(Choice::Default));
        Tweak::Foreground.choose(&rb, "optimizer", Choice::Short).unwrap();
        Tweak::Foreground.choose(&rb, "optimizer", Choice::Default).unwrap();
        assert_eq!(reg::read(Hive::Hklm, key, "Win32PrioritySeparation").unwrap(), None);
    }

    #[test]
    fn without_a_power_plan_nothing_is_read_or_written_in_another_one() {
        let _windows = factory_windows();
        pretend::put("power:active", &"");
        assert_eq!(cpu::active_plan(), "");
        for t in [Tweak::PowerPlan, Tweak::CoreParking, Tweak::Turbo, Tweak::UsbSuspend, Tweak::PcieSavings] {
            assert!(t.state(&engine("tw-no-plan")).is_err(), "{t:?}");
            assert!(t == Tweak::PowerPlan || t.writes().is_empty(), "{t:?}: {:?}", t.writes());
        }
    }

    #[test]
    fn every_choice_says_what_it_writes() {
        let _windows = factory_windows();
        for t in testable() {
            let (named, all) = (t.writes(), t.changes(t.choices()[1], &cpu::active_plan()).unwrap());
            assert!(!named.is_empty() && named.len() <= all.len(), "{t:?}: {named:?}");
        }
    }

    #[test]
    fn windows_as_it_comes_has_only_game_mode_on() {
        let _windows = factory_windows();
        let rb = engine("tw-factory");
        for t in testable() {
            let expected = if t == Tweak::GameMode { Choice::On } else { t.choices()[0] };
            let s = t.state(&rb).unwrap();
            assert_eq!(s.reading.choice, Some(expected), "{t:?}");
            assert!(!s.reading.fixed && !s.pending && s.changed.is_none(), "{t:?}: {s:?}");
            assert_eq!(t.is_on().unwrap(), expected == Choice::On, "{t:?}");
        }
    }

    #[test]
    fn every_choice_goes_in_shows_what_it_changed_and_comes_out() {
        let _windows = factory_windows();
        for t in testable() {
            let rb = engine(&format!("tw-{t:?}"));
            let (first, before) = (now(t, &rb), everything(t));
            for to in t.choices().iter().filter(|c| Some(**c) != first) {
                let what = format!("{t:?} to {to:?}");
                let promised = t.preview(&rb, *to, &plan_after(&[(t, *to)])).unwrap();
                assert_eq!(everything(t), before, "{what}: looking changes nothing");
                assert!(t.choose(&rb, "optimizer", *to).unwrap() > 0, "{what}");
                assert_eq!(now(t, &rb), Some(*to), "{what}");
                let s = t.state(&rb).unwrap();
                assert!(s.changed.is_some() && s.pending == t.needs_reboot(), "{what}: {s:?}");
                // One line in the history, with exactly what was promised.
                let all = rb.compared();
                assert_eq!((rb.active_count(None), all[0].needs_reboot), (1, t.needs_reboot()), "{what}");
                let done: Vec<Line> = all[0].lines.iter().map(|l| l.line.clone()).collect();
                assert_eq!(done, promised, "{what}");
                assert!(done.iter().all(|l| l.before != l.after), "{what}: {done:?}");
                assert!((1..done.len()).all(|i| !done[..i].contains(&done[i])), "{what} says it twice: {done:?}");
                assert!(!all[0].drifted, "{what}");
                assert!(t.undo(&rb).unwrap() > 0, "{what}");
                assert_eq!((now(t, &rb), everything(t)), (first, before.clone()), "{what}");
            }
            assert_eq!(rb.active_count(None), 0);
        }
    }

    #[test]
    fn the_history_says_windows_default_only_about_the_windows_default() {
        let _windows = factory_windows();
        for t in testable().filter(|t| t.choices().len() == 2) {
            let factory = t.read().unwrap();
            // For this one, Windows decides while nobody chooses: off is a choice too.
            let usual = factory.choice.filter(|_| t != Tweak::WindowedOptimizations);
            for to in [Choice::On, Choice::Off, Choice::On, Choice::Off] {
                let rb = engine("tw-titles");
                if t.choose(&rb, "optimizer", to).unwrap() > 0 {
                    let title = &t.active(&rb)[0].title;
                    let default = matches!(title, Text::Message(Key::tweak_back, _));
                    assert!(!default || Some(to) == usual, "{t:?} to {to:?}: {title}");
                }
            }
        }
    }

    /// Each thing that the tweak touches, as a change that starts from what Windows has now.
    fn touched(t: Tweak) -> BTreeMap<String, Value> {
        let all = t.choices().iter().flat_map(|c| t.changes(*c, &cpu::active_plan()).unwrap());
        all.map(|c| (c.target().to_string(), serde_json::to_value(&c).unwrap())).collect()
    }

    /// What happened between two moments, in the words of the preview.
    fn between(before: &BTreeMap<String, Value>, after: &BTreeMap<String, Value>) -> Vec<[String; 3]> {
        let changed = before.iter().filter(|(k, v)| v["before"] != after[*k]["before"]);
        let line = |(k, v): (&String, &Value)| {
            let mut v = v.clone();
            v["after"] = after[k]["before"].clone();
            words(serde_json::from_value::<Change>(v).unwrap().line())
        };
        let mut all: Vec<[String; 3]> = changed.map(line).collect();
        all.sort();
        // A setting that each type of core has reads as one.
        all.dedup();
        all
    }

    fn words(l: Line) -> [String; 3] {
        let place = l.place.map(|p| p.to_string()).unwrap_or_default();
        [format!(r"{place}\{}", l.what), l.before.to_string(), l.after.to_string()]
    }

    #[test]
    fn the_preview_is_what_happens_from_any_state_to_any_other() {
        let _windows = factory_windows();
        for t in testable() {
            let first = now(t, &engine("tw-any")).unwrap();
            // Another program chose something before alkaline, and maybe changed it again afterwards.
            let later = || std::iter::once(None).chain(t.choices().iter().map(Some));
            for (theirs, mine) in t.choices().iter().flat_map(|a| t.choices().iter().map(move |b| (a, b))) {
                for (later, to) in later().flat_map(|a| t.choices().iter().map(move |b| (a, b))) {
                    let rb = engine("tw-any");
                    let other = |c| t.choose(&engine("tw-any-other"), "x", c).unwrap();
                    if *theirs != first {
                        other(*theirs);
                    }
                    t.choose(&rb, "optimizer", *mine).unwrap();
                    if let Some(c) = later {
                        other(*c);
                    }
                    let what = format!("{t:?}: {theirs:?}, {mine:?}, {later:?}, {to:?}");
                    let before = touched(t);
                    let promised = t.preview(&rb, *to, &plan_after(&[(t, *to)])).unwrap();
                    let mut promised: Vec<_> = promised.into_iter().map(words).collect();
                    promised.sort();
                    t.choose(&rb, "optimizer", *to).unwrap();
                    assert_eq!(promised, between(&before, &touched(t)), "{what}");
                    assert_eq!(now(t, &rb), Some(*to), "{what}");
                    reset_windows();
                }
            }
        }
    }

    #[test]
    fn going_back_to_the_default_when_the_person_had_a_value_of_their_own() {
        let _windows = factory_windows();
        let rb = engine("tw-own");
        let key = r"SYSTEM\CurrentControlSet\Control\PriorityControl";
        let value = || reg::read_u32(Hive::Hklm, key, "Win32PrioritySeparation").unwrap();
        reg::write(Hive::Hklm, key, "Win32PrioritySeparation", &RegValue::Dword(42)).unwrap();
        let t = Tweak::Foreground;
        t.choose(&rb, "optimizer", Choice::Short).unwrap();
        let line = t.preview(&rb, Choice::Default, BALANCED).unwrap().remove(0);
        assert_eq!((line.before.to_string(), line.after.to_string()), ("38".into(), "2".into()));
        t.choose(&rb, "optimizer", Choice::Default).unwrap();
        assert_eq!(value(), 2);
        t.undo(&rb).unwrap();
        assert_eq!(value(), 42);
    }

    #[test]
    fn the_battery_and_the_mode_of_the_turbo_stay_as_they_are() {
        let _windows = factory_windows();
        let rb = engine("tw-battery");
        for (t, sub, setting) in [
            (Tweak::UsbSuspend, SUB_USB, USB_SUSPEND),
            (Tweak::PcieSavings, SUB_PCIE, PCIE_ASPM),
            (Tweak::CoreParking, SUB_PROCESSOR, PROC_MIN_CORES[0]),
        ] {
            let battery = read_setting(BALANCED, sub, setting).unwrap().1;
            t.choose(&rb, "optimizer", Choice::On).unwrap();
            assert_eq!(read_setting(BALANCED, sub, setting).unwrap().1, battery, "{t:?}");
        }
        // 1 = on, but not the aggressive one that Windows brings.
        write_setting(BALANCED, SUB_PROCESSOR, PROC_BOOST, 1, 1).unwrap();
        Tweak::Turbo.choose(&rb, "optimizer", Choice::Efficient).unwrap();
        assert_eq!(read_setting(BALANCED, SUB_PROCESSOR, PROC_BOOST).unwrap(), (1, 1));
    }

    #[test]
    fn what_another_program_turned_off_goes_back_to_what_the_plan_brings() {
        let _windows = factory_windows();
        let rb = engine("tw-others");
        for (t, sub, settings, off) in [
            (Tweak::CoreParking, SUB_PROCESSOR, &PROC_MIN_CORES[..], 100),
            (Tweak::UsbSuspend, SUB_USB, &[USB_SUSPEND], 0),
            (Tweak::PcieSavings, SUB_PCIE, &[PCIE_ASPM], 0),
        ] {
            for s in settings {
                write_setting(BALANCED, sub, s, off, 7).unwrap();
            }
            assert_eq!(now(t, &rb), Some(Choice::On), "{t:?}");
            t.choose(&rb, "optimizer", Choice::Off).unwrap();
            for s in settings {
                let brought = default_setting(BALANCED, sub, s).unwrap().0;
                assert_eq!(read_setting(BALANCED, sub, s).unwrap(), (brought, 7), "{t:?}");
            }
        }
    }

    #[test]
    fn going_back_to_the_first_choice_undoes_instead_of_stacking() {
        let _windows = factory_windows();
        let rb = engine("tw-turbo");
        let t = Tweak::Turbo;
        let before = everything(t);
        t.choose(&rb, "optimizer", Choice::Efficient).unwrap();
        t.choose(&rb, "optimizer", Choice::Off).unwrap();
        assert_eq!((now(t, &rb), rb.active_count(None)), (Some(Choice::Off), 1));
        assert_eq!(read_setting(BALANCED, SUB_PROCESSOR, PROC_MAX_CLOCKS[0]).unwrap(), (0, 0), "without the old limit");
        t.choose(&rb, "optimizer", Choice::Default).unwrap();
        assert_eq!((everything(t), rb.active_count(None)), (before, 0));
    }

    /// What each choice leaves in Windows. The sources are in PROGRESS.md.
    #[test]
    fn each_choice_writes_the_documented_values() {
        use Choice::*;
        let _windows = factory_windows();
        let rb = engine("tw-values");
        let expected = [
            (Tweak::GameMode, Off, "AutoGameModeEnabled 0, AllowAutoGameMode 0"),
            (Tweak::DisableGameDvr, On, "GameDVR_Enabled 0, AppCaptureEnabled 0"),
            (Tweak::WindowedOptimizations, On, "SwapEffectUpgradeEnable 1"),
            (Tweak::Mpo, Stable, "OverlayMinFPS 0"),
            (Tweak::Mpo, Off, "OverlayTestMode 5"),
            // `GPU Priority` already comes as 8.
            (
                Tweak::GamesPriority,
                On,
                "SystemResponsiveness 10, Priority 6, Scheduling Category High, SFIO Priority High",
            ),
            (Tweak::Foreground, Short, "Win32PrioritySeparation 38"),
            (Tweak::Foreground, Even, "Win32PrioritySeparation 24"),
            (Tweak::FullscreenOptimizations, On, "GameDVR_FSEBehaviorMode 2, GameDVR_DXGIHonorFSEWindowsCompatible 1"),
            (Tweak::CoreParking, On, "100%"),
            (Tweak::Turbo, Efficient, "3,400 MHz"),
            (Tweak::Turbo, Off, "Off"),
            (Tweak::PowerThrottling, On, "PowerThrottlingOff 1"),
            (Tweak::UsbSuspend, On, "Off"),
            (Tweak::PcieSavings, On, "Off"),
            (Tweak::FastStartup, On, "HiberbootEnabled 0"),
            (Tweak::Hibernation, On, "Hibernation Off"),
            (Tweak::NtfsMetadata, On, "NtfsDisableLastAccessUpdate 0x80000001, NtfsDisable8dot3NameCreation 1"),
            (Tweak::MemoryCompression, On, "Memory compression Off"),
            (Tweak::Nagle, On, "TcpAckFrequency 1, TCPNoDelay 1"),
            (Tweak::NetworkThrottling, On, "NetworkThrottlingIndex 0xFFFFFFFF"),
            (Tweak::DeliveryOptimization, On, "DODownloadMode 0"),
            (Tweak::AudioDucking, On, "UserDuckingPreference 3"),
            (Tweak::BackgroundApps, On, "GlobalUserDisabled 1, BackgroundAppGlobalToggle 0"),
            (Tweak::Telemetry, On, "AllowTelemetry 1"),
            (Tweak::WebSearch, On, "BingSearchEnabled 0, DisableSearchBoxSuggestions 1"),
        ];
        for (t, to, wanted) in expected {
            let one = |l: Line| {
                let (what, after) = (l.what.to_string(), l.after.to_string());
                // The settings of the plan say whether they count plugged in or on battery.
                let after = after.split(" (").next().unwrap().to_string();
                match l.place {
                    None if t.group() == Group::Processor => after,
                    _ => format!("{what} {after}"),
                }
            };
            let lines: Vec<String> = t.preview(&rb, to, BALANCED).unwrap().into_iter().map(one).collect();
            assert_eq!(lines.join(", "), wanted, "{t:?}");
        }
        // One line, and one setting for each type of core.
        for (t, to) in [(Tweak::CoreParking, On), (Tweak::Turbo, Efficient)] {
            let written = t.changes(to, BALANCED).unwrap().into_iter().filter(|c| !c.is_noop());
            assert_eq!(written.count(), 2, "{t:?}");
        }
        // Everything that this one writes is a switch of an advertisement, and goes to 0.
        let tips = Tweak::Suggestions.preview(&rb, On, BALANCED).unwrap();
        assert!(tips.len() == 16 && tips.iter().all(|l| l.after == "0"), "{tips:?}");
    }

    #[test]
    fn from_one_choice_to_another_it_shows_the_way_from_here() {
        let _windows = factory_windows();
        let rb = engine("tw-between");
        let ways = |t: Tweak, to| -> Vec<String> {
            let lines = t.preview(&rb, to, BALANCED).unwrap();
            lines.iter().map(|l| format!("{} > {}", l.before, l.after)).collect()
        };
        Tweak::Turbo.choose(&rb, "optimizer", Choice::Efficient).unwrap();
        assert_eq!(ways(Tweak::Turbo, Choice::Off), ["Aggressive > Off", "3,400 MHz > No limit"]);
        assert_eq!(ways(Tweak::Turbo, Choice::Default), ["3,400 MHz > No limit"]);
        Tweak::Mpo.choose(&rb, "optimizer", Choice::Stable).unwrap();
        assert_eq!(ways(Tweak::Mpo, Choice::Off), ["0 > not set", "not set > 5"]);
        Tweak::Mpo.choose(&rb, "optimizer", Choice::Off).unwrap();
        assert_eq!(ways(Tweak::Mpo, Choice::Default), ["5 > not set"]);
    }

    #[test]
    fn what_alkaline_changed_can_be_undone_even_when_there_is_nothing_left_to_choose() {
        let _windows = factory_windows();
        let rb = engine("tw-gone");
        let t = Tweak::FastStartup;
        t.choose(&rb, "optimizer", Choice::On).unwrap();
        Tweak::Hibernation.choose(&rb, "optimizer", Choice::On).unwrap();
        assert!(!t.state(&rb).unwrap().reading.fixed);
        assert_eq!(t.undo(&rb).unwrap(), 1);
        assert!(t.state(&rb).unwrap().reading.fixed, "without hibernation, it stays off anyway");
    }

    #[test]
    fn what_another_program_changed_goes_to_the_factory_value_and_can_come_back() {
        let _windows = factory_windows();
        let rb = engine("tw-others");
        for t in testable().filter(|t| t.choices().len() == 2 && *t != Tweak::GameMode) {
            // Another program turned it on: alkaline has no record of that.
            t.choose(&engine("tw-other-program"), "x", Choice::On).unwrap();
            let theirs = everything(t);
            assert_eq!(now(t, &rb), Some(Choice::On), "{t:?}");
            t.choose(&rb, "optimizer", Choice::Off).unwrap();
            assert_eq!((now(t, &rb), t.is_on().unwrap()), (Some(Choice::Off), false), "{t:?}");
            t.undo(&rb).unwrap();
            assert_eq!(everything(t), theirs, "{t:?}");
        }
    }

    #[test]
    fn a_choice_that_makes_no_sense_here_is_refused_with_the_reason() {
        let _windows = factory_windows();
        let rb = engine("tw-fixed");
        let refused = |t: Tweak, c| {
            let e = t.choose(&rb, "optimizer", c).unwrap_err();
            let shown = t.state(&rb).unwrap().reading;
            assert!(shown.fixed && shown.note.unwrap() == e.message && e.code == "unsupported", "{t:?}");
            assert!(t.preview(&rb, c, BALANCED).is_err(), "{t:?}");
        };
        pretend::put("tweaks:ram", &(16u64 << 30));
        refused(Tweak::MemoryCompression, Choice::On);
        Tweak::Hibernation.choose(&rb, "optimizer", Choice::On).unwrap();
        refused(Tweak::FastStartup, Choice::Off);
        for (setting, value) in [(PROC_MIN_CORES[0], (100, 100)), (PROC_MIN_CORES[1], (100, 100)), (PCIE_ASPM, (0, 0))]
        {
            pretend::put(&format!("power:default:{setting}"), &Some(value));
            pretend::put(&format!("power:{BALANCED}:{setting}"), &value);
        }
        refused(Tweak::CoreParking, Choice::Off);
        refused(Tweak::PcieSavings, Choice::Off);
        assert_eq!(Tweak::GameMode.choose(&rb, "optimizer", Choice::Ultimate).unwrap_err().code, "invalid");
    }

    #[test]
    fn a_compression_that_windows_does_not_describe_is_not_offered() {
        let _windows = factory_windows();
        pretend::put("compression:set", &None::<bool>);
        let e = Tweak::MemoryCompression.state(&engine("tw-unknown")).err().unwrap();
        assert_eq!((e.code, e.message), ("unsupported", msg::compression_unknown()));
    }

    #[test]
    fn the_hidden_plan_is_copied_and_the_copy_goes_away() {
        let _windows = factory_windows();
        let rb = engine("tw-plan");
        let t = Tweak::PowerPlan;
        t.choose(&rb, "optimizer", Choice::Ultimate).unwrap();
        assert_eq!(list().len(), 2);
        // A plan of the PC, that isn't any of the three.
        pretend::put("power:active", &POWER_SAVER);
        assert_eq!(now(t, &rb), None);
        pretend::put("power:active", &copy_of(ULTIMATE).unwrap());
        t.choose(&rb, "optimizer", Choice::Balanced).unwrap();
        assert_eq!((list().len(), active().unwrap().as_str(), rb.active_count(None)), (1, BALANCED, 0));
        // The settings of the CPU go to the plan that the same set turns on.
        let set = [(Tweak::UsbSuspend, Choice::On), (t, Choice::High)];
        assert_eq!(plan_after(&set), copy_of(HIGH_PERFORMANCE).unwrap());
        assert_eq!(plan_after(&set[..1]), BALANCED);
    }

    #[test]
    fn telemetry_follows_the_edition_and_the_choice_in_settings() {
        let _windows = factory_windows();
        let rb = engine("tw-telemetry");
        let t = Tweak::Telemetry;
        let policy =
            || reg::read_u32(Hive::Hklm, r"SOFTWARE\Policies\Microsoft\Windows\DataCollection", "AllowTelemetry");
        t.choose(&rb, "optimizer", Choice::On).unwrap();
        assert_eq!(policy(), Some(1), "Home can't go below the required data");
        t.undo(&rb).unwrap();
        let version = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        reg::write(Hive::Hklm, version, "EditionID", &RegValue::Sz("Enterprise".into())).unwrap();
        t.choose(&rb, "optimizer", Choice::On).unwrap();
        assert_eq!(policy(), Some(0));
        t.undo(&rb).unwrap();
        // Settings already sends only the required data: there is nothing left to do.
        reg::write(Hive::Hklm, version, "EditionID", &RegValue::Sz("Core".into())).unwrap();
        let settings = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection";
        reg::write(Hive::Hklm, settings, "AllowTelemetry", &RegValue::Dword(1)).unwrap();
        let s = t.state(&rb).unwrap().reading;
        assert!(s.fixed && s.choice == Some(Choice::On));
    }

    #[test]
    fn each_change_in_the_history_belongs_to_one_tweak() {
        let _windows = factory_windows();
        let rb = engine("tw-titles");
        let titles: HashSet<Key> = ALL.iter().flat_map(|t| t.texts()).collect();
        assert_eq!(titles.len(), ALL.len() * 3, "no text is used twice");
        for t in testable() {
            for to in t.choices() {
                t.choose(&rb, "optimizer", *to).unwrap();
            }
        }
        for e in rb.list() {
            assert_eq!(ALL.iter().filter(|t| t.wrote(&e)).count(), 1, "{:?}", e.title);
        }
        rb.revert_all(None);
        // The modes and the profiles change the same plan, under another name.
        pretend::put("power:plans", &[BALANCED, POWER_SAVER]);
        let theirs = rb.apply("profiles", msg::profile_plan_title("Game"), Change::power_scheme(POWER_SAVER).unwrap());
        assert!(theirs.unwrap().is_some() && Tweak::PowerPlan.active(&rb).is_empty());
        rb.revert_all(None);
        // 1.0 called it by the name of the only plan that it knew.
        let old = Change::power_scheme(&plan_of(HIGH_PERFORMANCE).unwrap()).unwrap();
        rb.apply("optimizer", Key::tweak_high_performance, old).unwrap();
        assert_eq!(Tweak::PowerPlan.active(&rb).len(), 1);
        assert_eq!(serde_json::from_str::<Tweak>("\"high_performance\"").unwrap(), Tweak::PowerPlan);
    }

    #[test]
    fn a_value_that_is_none_of_the_choices_is_shown_as_it_is() {
        let _windows = factory_windows();
        let rb = engine("tw-custom");
        let key = r"SYSTEM\CurrentControlSet\Control\PriorityControl";
        reg::write(Hive::Hklm, key, "Win32PrioritySeparation", &RegValue::Dword(0x2A)).unwrap();
        let s = Tweak::Foreground.state(&rb).unwrap().reading;
        assert_eq!((s.choice, s.note.unwrap().to_string().as_str()), (None, "Another value is in use: 42"));
        Tweak::Foreground.choose(&rb, "optimizer", Choice::Default).unwrap();
        assert_eq!(now(Tweak::Foreground, &rb), Some(Choice::Default));
        rb.revert_all(None);
        assert_eq!(reg::read_u32(Hive::Hklm, key, "Win32PrioritySeparation"), Some(0x2A));
        // Part of a group counts what is missing.
        let games = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile";
        reg::write(Hive::Hklm, games, "SystemResponsiveness", &RegValue::Dword(10)).unwrap();
        let s = Tweak::GamesPriority.state(&rb).unwrap().reading;
        assert_eq!(s.choice, Some(Choice::Off));
        assert_eq!(s.note.unwrap().to_string(), "2 of 5 values are already like this.");
    }
}
