//! Transactional engine of reversible changes.
//!
//! Order of each change: read the current value → write the record (`pending`) to disk → apply → mark as `applied`. If
//! the app crashes halfway, the original value is already saved and can be restored.

use super::error::{ApiError, Res};
use super::gpuctl;
use super::paths::{insist, write_json, Paths};
use super::reg::{self, Hive, RegValue};
use super::sys::{devices, display, firewall, mouse, power, tasks};
use super::win::{boot_id, boot_time_ms, now_ms};
use crate::i18n::{msg, Key, Text};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A reversible change: keeps the target, the exact previous value and the new one.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Registry {
        hive: Hive,
        path: String,
        name: String,
        before: Option<RegValue>,
        after: Option<RegValue>,
    },
    PowerScheme {
        before: String,
        after: String,
    },
    PowerSetting {
        scheme: String,
        subgroup: String,
        setting: String,
        before: (u32, u32),
        after: (u32, u32),
    },
    Mouse {
        before: [i32; 3],
        after: [i32; 3],
    },
    DisplayMode {
        device: String,
        before: display::Mode,
        after: display::Mode,
    },
    ScheduledTask {
        path: String,
        before: bool,
        after: bool,
    },
    /// Scheduled task created by alkaline itself; keeps the whole definition.
    TaskDefinition {
        path: String,
        before: Option<String>,
        after: Option<String>,
    },
    /// Ghost device that was removed; `backup` is the copy of its registry data.
    Device {
        instance_id: String,
        name: String,
        backup: PathBuf,
    },
    /// Power or clock limit of the GPU. Missing = the card's default. The driver forgets it when the PC restarts.
    GpuLimit {
        gpu: String,
        name: String,
        before: Option<f64>,
        after: Option<f64>,
        #[serde(default)]
        unit: gpuctl::Unit,
    },
    /// Local network access allowed for a program in Windows Firewall.
    Firewall {
        app: String,
        /// There were enabled rules blocking it.
        blocked: bool,
    },
}

impl Change {
    pub fn registry(hive: Hive, path: &str, name: &str, after: Option<RegValue>) -> Res<Self> {
        Ok(Self::Registry { hive, path: path.into(), name: name.into(), before: reg::read(hive, path, name)?, after })
    }

    pub fn power_scheme(after: &str) -> Res<Self> {
        Ok(Self::PowerScheme { before: power::active()?, after: after.into() })
    }

    pub fn power_setting(scheme: &str, subgroup: &str, setting: &str, after: (u32, u32)) -> Res<Self> {
        Ok(Self::PowerSetting {
            scheme: scheme.into(),
            subgroup: subgroup.into(),
            setting: setting.into(),
            before: power::read_setting(scheme, subgroup, setting)?,
            after,
        })
    }

    pub fn mouse(after: [i32; 3]) -> Res<Self> {
        Ok(Self::Mouse { before: mouse::get()?, after })
    }

    pub fn display(device: &str, after: display::Mode) -> Res<Self> {
        Ok(Self::DisplayMode { device: device.into(), before: display::current_mode(device)?, after })
    }

    pub fn task(path: &str, after: bool) -> Res<Self> {
        Ok(Self::ScheduledTask { path: path.into(), before: tasks::is_enabled(path)?, after })
    }

    pub fn task_definition(path: &str, after: Option<String>) -> Self {
        Self::TaskDefinition { path: path.into(), before: tasks::definition(path), after }
    }

    pub fn gpu_limit(gpu: &str, after: Option<f64>) -> Res<Self> {
        let g = gpuctl::find(gpu)?;
        let unit = g.limit.as_ref().map(|l| l.unit).unwrap_or_default();
        Ok(Self::GpuLimit { gpu: gpu.into(), before: g.applied(), name: g.name, after, unit })
    }

    /// One change for each card with an adjustable limit. `f` returns the new value; `None` = the card's default.
    pub fn gpu_limits(f: impl Fn(&gpuctl::Limit) -> Option<f64>) -> Res<Vec<Self>> {
        Ok(gpuctl::list()?
            .into_iter()
            .filter_map(|g| {
                let l = g.limit.as_ref()?;
                let (after, unit) = (f(l), l.unit);
                Some(Self::GpuLimit { before: g.applied(), gpu: g.key, name: g.name, after, unit })
            })
            .collect())
    }

    pub fn firewall(app: &str) -> Res<Self> {
        Ok(Self::Firewall { app: app.into(), blocked: firewall::has_blocks(app)? })
    }

    /// Goes away by itself when the PC restarts.
    fn is_volatile(&self) -> bool {
        matches!(self, Self::GpuLimit { .. })
    }

    fn is_noop(&self) -> bool {
        match self {
            Self::Registry { before, after, .. } => before == after,
            Self::PowerScheme { before, after } => before == after,
            Self::PowerSetting { before, after, .. } => before == after,
            Self::Mouse { before, after } => before == after,
            Self::DisplayMode { before, after, .. } => before == after,
            Self::ScheduledTask { before, after, .. } => before == after,
            Self::TaskDefinition { before, after, .. } => before == after,
            Self::Device { .. } => false,
            Self::GpuLimit { before, after, .. } => before == after,
            Self::Firewall { .. } => false,
        }
    }

    /// Is the value that alkaline wrote still there? `None` when checking would wake up a sleeping graphics card or
    /// there is nothing to compare.
    fn holds(&self) -> Option<bool> {
        match self {
            Self::Registry { hive, path, name, after, .. } => Some(reg::read(*hive, path, name).ok()? == *after),
            Self::PowerScheme { after, .. } => Some(power::active().ok()? == *after),
            Self::PowerSetting { scheme, subgroup, setting, after, .. } => {
                Some(power::read_setting(scheme, subgroup, setting).ok()? == *after)
            }
            Self::Mouse { after, .. } => Some(mouse::get().ok()? == *after),
            Self::DisplayMode { device, after, .. } => Some(display::current_mode(device).ok()? == *after),
            Self::ScheduledTask { path, after, .. } => Some(tasks::is_enabled(path).ok()? == *after),
            // Windows rewrites the XML in its own way: only whether the task exists can be compared.
            Self::TaskDefinition { path, after, .. } => Some(tasks::definition(path).is_some() == after.is_some()),
            Self::Device { .. } | Self::GpuLimit { .. } | Self::Firewall { .. } => None,
        }
    }

    /// A test only writes to the Registry of its own process: anything else would reach the Windows of whoever runs it.
    #[cfg(test)]
    fn only_in_memory(&self) -> Res<()> {
        match self {
            Self::Registry { hive: Hive::Hkcu, .. } => Ok(()),
            _ => Err(ApiError::new(Text::plain(format!("a test tried to change Windows: {self:?}")))),
        }
    }

    fn apply(&self) -> Res<()> {
        #[cfg(test)]
        self.only_in_memory()?;
        match self {
            Self::Registry { hive, path, name, after, .. } => set_reg(*hive, path, name, after),
            Self::PowerScheme { after, .. } => power::set_active(after),
            Self::PowerSetting { scheme, subgroup, setting, after, .. } => {
                power::write_setting(scheme, subgroup, setting, after.0, after.1)
            }
            Self::Mouse { after, .. } => mouse::set(*after),
            Self::DisplayMode { device, after, .. } => display::set_mode(device, *after),
            Self::ScheduledTask { path, after, .. } => tasks::set_enabled(path, *after),
            Self::TaskDefinition { path, after, .. } => tasks::define(path, after.as_deref()),
            Self::Device { instance_id, backup, .. } => {
                devices::backup(instance_id, backup)?;
                devices::remove(instance_id)
            }
            Self::GpuLimit { gpu, after, unit, .. } => gpuctl::set_limit(gpu, *after, *unit),
            Self::Firewall { app, .. } => firewall::allow(app),
        }
    }

    fn revert(&self) -> Res<()> {
        #[cfg(test)]
        self.only_in_memory()?;
        match self {
            Self::Registry { hive, path, name, before, .. } => set_reg(*hive, path, name, before),
            Self::PowerScheme { before, after } => {
                power::set_active(before)?;
                power::drop_copy(after);
                Ok(())
            }
            Self::PowerSetting { scheme, subgroup, setting, before, .. } => {
                power::write_setting(scheme, subgroup, setting, before.0, before.1)
            }
            Self::Mouse { before, .. } => mouse::set(*before),
            Self::DisplayMode { device, before, .. } => display::set_mode(device, *before),
            Self::ScheduledTask { path, before, .. } => tasks::set_enabled(path, *before),
            Self::TaskDefinition { path, before, .. } => tasks::define(path, before.as_deref()),
            Self::Device { instance_id, backup, .. } => devices::restore(instance_id, backup),
            Self::GpuLimit { gpu, before, unit, .. } => gpuctl::set_limit(gpu, *before, *unit),
            Self::Firewall { app, blocked } => firewall::disallow(app, *blocked),
        }
    }

    /// Readable description of the target, shown in the history.
    pub fn target(&self) -> Text {
        match self {
            Self::Registry { hive, path, name, .. } => {
                let h = match hive {
                    Hive::Hkcu => "HKCU",
                    Hive::Hklm => "HKLM",
                    Hive::Hkcr => "HKCR",
                };
                Text::plain(format!(r"{h}\{path}\{name}"))
            }
            Self::PowerScheme { .. } => msg::rollback_power_plan(),
            Self::PowerSetting { scheme, setting, .. } => msg::rollback_power_setting(scheme, setting),
            Self::Mouse { .. } => msg::rollback_mouse(),
            Self::DisplayMode { device, .. } => msg::rollback_display(device),
            Self::ScheduledTask { path, .. } | Self::TaskDefinition { path, .. } => msg::rollback_task(path),
            Self::Device { instance_id, .. } => Text::plain(instance_id),
            Self::GpuLimit { name, .. } => msg::rollback_gpu(name),
            Self::Firewall { app, .. } => msg::rollback_firewall(app),
        }
    }
}

fn set_reg(hive: Hive, path: &str, name: &str, v: &Option<RegValue>) -> Res<()> {
    match v {
        Some(v) => reg::write(hive, path, name, v)?,
        None => reg::delete_value(hive, path, name)?,
    }
    if hive == Hive::Hkcu && path.eq_ignore_ascii_case("Environment") {
        tell_environment();
    }
    Ok(())
}

/// Programs opened from now on get the new variables, because Explorer reads them again.
fn tell_environment() {
    if cfg!(test) {
        return;
    }
    // A window that doesn't answer would hold everyone back.
    let _ = std::thread::Builder::new().name("environment".into()).spawn(|| unsafe {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::*;
        let what = super::win::wide("Environment");
        let text = LPARAM(what.as_ptr() as isize);
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), text, SMTO_ABORTIFHUNG, 1000, None);
    });
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pending,
    Applied,
    Reverted,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: u64,
    pub ts: u64,
    pub module: String,
    pub title: Text,
    pub target: Text,
    pub status: Status,
    pub reverted_ts: Option<u64>,
    /// The effect only shows after the PC restarts.
    #[serde(default)]
    pub needs_reboot: bool,
    /// Windows startup in which it was in effect; only on changes that go away on restart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boot: Option<u64>,
    pub change: Change,
}

impl Entry {
    pub fn is_active(&self) -> bool {
        self.status != Status::Reverted
    }
}

/// An entry as the Restore screen shows it.
#[derive(Clone, Debug, Serialize)]
pub struct Listed {
    #[serde(flatten)]
    pub entry: Entry,
    /// Still not undone, but Windows has another value now: the person or another program changed it afterwards.
    pub drifted: bool,
}

/// Titles of the changes. Versions before the English one saved the words instead of the message.
const TITLES: &[Key] = &[
    Key::tweak_high_performance,
    Key::tweak_game_mode,
    Key::tweak_game_dvr,
    Key::tweak_hags,
    Key::tweak_windowed,
    Key::tweak_mouse,
    Key::autostart_off,
    Key::autostart_on,
    Key::restore_allow,
    Key::remote_firewall,
    // The ones with values come last, and "doesn't start" before "starts": in Portuguese one text contains the other.
    Key::startup_off,
    Key::startup_on,
    Key::eco_cpu,
    Key::eco_gpu,
    Key::profile_plan_title,
    Key::profile_gpu_title,
    Key::tuning_factory,
    Key::tuning_limited,
    Key::usb_removed,
    Key::usb_freed,
    Key::display_rate,
];

#[derive(Default, Serialize, Deserialize)]
struct History {
    version: u32,
    entries: Vec<Entry>,
}

pub struct Rollback {
    file: PathBuf,
    data: Mutex<History>,
    /// The file exists but didn't open. Writing over it would lose the original values inside.
    blocked: bool,
    /// Copy of a history that couldn't be read this time.
    lost: Option<PathBuf>,
}

const MAX_REVERTED: usize = 200;

impl Rollback {
    pub fn load(paths: &Paths) -> Self {
        let file = paths.undo.join("rollback_history.json");
        let (mut data, mut blocked, mut lost) = (History::default(), false, None);
        match insist(|| std::fs::read(&file)) {
            Ok(b) => match serde_json::from_slice(&b) {
                Ok(h) => {
                    data = h;
                    // Written in the language of the time; two changes to the same target have to match.
                    for e in &mut data.entries {
                        e.target = e.change.target();
                        e.title = std::mem::take(&mut e.title).recognize(TITLES);
                    }
                }
                // An unreadable history may still hold original values: keeps a copy instead of overwriting it.
                Err(_) => {
                    let copy = file.with_extension(format!("unreadable-{}.json", now_ms()));
                    blocked = std::fs::rename(&file, &copy).is_err();
                    lost = Some(if blocked { file.clone() } else { copy });
                }
            },
            Err(e) => blocked = e.kind() != std::io::ErrorKind::NotFound,
        }
        expire(&mut data, boot_id());
        Self { file, data: Mutex::new(data), blocked, lost }
    }

    pub fn lost(&self) -> Option<&PathBuf> {
        self.lost.as_ref()
    }

    fn save(&self, h: &mut History) -> Res<()> {
        if self.blocked {
            return Err(ApiError::new(msg::rollback_blocked()));
        }
        h.version = 1;
        // Reverted items are only history; this limits the size of the file.
        let reverted = h.entries.iter().filter(|e| e.status == Status::Reverted).count();
        if reverted > MAX_REVERTED {
            let mut drop = reverted - MAX_REVERTED;
            h.entries.retain(|e| {
                let kill = drop > 0 && e.status == Status::Reverted;
                drop -= kill as usize;
                !kill
            });
        }
        write_json(&self.file, h).map_err(|e| ApiError::from(e).context(Key::rollback_not_saved))
    }

    /// Applies with a record made first. Changes without effect create no entry and return `None`.
    pub fn apply(&self, module: &str, title: impl Into<Text>, change: Change) -> Res<Option<u64>> {
        self.apply_with(module, title, change, false)
    }

    pub fn apply_with(
        &self,
        module: &str,
        title: impl Into<Text>,
        change: Change,
        needs_reboot: bool,
    ) -> Res<Option<u64>> {
        if change.is_noop() {
            return Ok(None);
        }
        let mut h = self.data.lock();
        let id = h.entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        h.entries.push(Entry {
            id,
            ts: now_ms(),
            module: module.into(),
            title: title.into(),
            target: change.target(),
            status: Status::Pending,
            reverted_ts: None,
            needs_reboot,
            boot: change.is_volatile().then(boot_id),
            change: change.clone(),
        });
        if let Err(e) = self.save(&mut h) {
            // Without the record on disk, the change doesn't happen.
            h.entries.pop();
            return Err(e);
        }
        match change.apply() {
            Ok(()) => {
                if let Some(e) = h.entries.iter_mut().find(|e| e.id == id) {
                    e.status = Status::Applied;
                }
                self.save(&mut h)?;
                Ok(Some(id))
            }
            Err(e) => {
                // Partial failure: gives back whatever was changed and drops the entry.
                if !matches!(change, Change::Device { .. }) {
                    let _ = change.revert();
                }
                h.entries.retain(|e| e.id != id);
                self.save(&mut h)?;
                Err(e)
            }
        }
    }

    pub fn list(&self) -> Vec<Entry> {
        let mut v = self.data.lock().entries.clone();
        v.reverse();
        v
    }

    /// The history compared with what Windows has now. Only the newest change of each target can be compared: the
    /// older ones were already replaced by it.
    pub fn compared(&self) -> Vec<Listed> {
        let mut seen: Vec<Text> = vec![];
        self.list()
            .into_iter()
            .map(|entry| {
                let newest = entry.is_active() && !seen.contains(&entry.target);
                if newest {
                    seen.push(entry.target.clone());
                }
                let drifted = newest && entry.status == Status::Applied && entry.change.holds() == Some(false);
                Listed { entry, drifted }
            })
            .collect()
    }

    pub fn active_count(&self) -> usize {
        self.data.lock().entries.iter().filter(|e| e.is_active()).count()
    }

    /// Changes of a module that are still in effect, from newest to oldest.
    pub fn active_of(&self, module: &str) -> Vec<Entry> {
        self.data.lock().entries.iter().rev().filter(|e| e.is_active() && e.module == module).cloned().collect()
    }

    /// Changes something only while `f` runs. The original value stays saved on disk during that time and the history
    /// keeps no trace.
    pub fn temporarily<T>(
        &self,
        module: &str,
        title: impl Into<Text>,
        change: Change,
        f: impl FnOnce() -> Res<T>,
    ) -> Res<T> {
        let id = self.apply(module, title, change)?;
        let r = f();
        if let Some(id) = id {
            self.revert(id)?;
            let mut h = self.data.lock();
            h.entries.retain(|e| e.id != id);
            self.save(&mut h)?;
        }
        r
    }

    /// Goes back to what was there before the change. Newer changes on the same target go with it: they started from a
    /// value that no longer exists.
    pub fn revert(&self, id: u64) -> Res<()> {
        let mut h = self.data.lock();
        let e = h.entries.iter().find(|e| e.id == id).ok_or_else(|| ApiError::invalid(Key::rollback_not_found))?;
        if !e.is_active() {
            return Ok(());
        }
        let target = e.target.clone();
        let layers: Vec<usize> = (0..h.entries.len())
            .rev()
            .filter(|i| h.entries[*i].is_active() && h.entries[*i].id >= id && h.entries[*i].target == target)
            .collect();
        for i in layers {
            h.entries[i].change.revert()?;
            h.entries[i].status = Status::Reverted;
            h.entries[i].reverted_ts = Some(now_ms());
            self.save(&mut h)?;
        }
        Ok(())
    }

    /// Undoes from newest to oldest, so that several changes on the same target end at the original.
    pub fn revert_all(&self, module: Option<&str>) -> (usize, Vec<Text>) {
        self.revert_where(|e| module.is_none_or(|m| m == e.module))
    }

    pub fn revert_where(&self, f: impl Fn(&Entry) -> bool) -> (usize, Vec<Text>) {
        let ids: Vec<(u64, Text)> = self
            .data
            .lock()
            .entries
            .iter()
            .rev()
            .filter(|e| e.is_active() && f(e))
            .map(|e| (e.id, e.title.clone()))
            .collect();
        let mut ok = 0;
        let mut errors = vec![];
        for (id, title) in ids {
            match self.revert(id) {
                Ok(()) => ok += 1,
                Err(e) => errors.push(msg::error_context(title, e)),
            }
        }
        (ok, errors)
    }

    /// Oldest active entry of a target: holds its original factory value.
    pub fn find_active(&self, target: &Text) -> Option<Entry> {
        self.data.lock().entries.iter().find(|e| e.is_active() && e.target == *target).cloned()
    }
}

/// What doesn't survive a restart has already gone back to the original by itself.
fn expire(h: &mut History, boot: u64) {
    for e in h.entries.iter_mut().filter(|e| e.is_active() && e.boot.is_some_and(|b| b != boot)) {
        e.status = Status::Reverted;
        e.reverted_ts = Some(boot_time_ms());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    const K: &str = r"Software\alkaline-test\rollback";

    fn engine(tag: &str) -> (Rollback, Paths) {
        let p = Paths::at(temp_dir(tag));
        (Rollback::load(&p), p)
    }
    fn set(v: u32) -> Option<RegValue> {
        Some(RegValue::Dword(v))
    }
    fn change(name: &str, v: Option<RegValue>) -> Change {
        Change::registry(Hive::Hkcu, K, name, v).unwrap()
    }

    #[test]
    fn undoes_one_change_even_when_the_value_did_not_exist() {
        let (rb, _) = engine("rb1");
        reg::delete_value(Hive::Hkcu, K, "new").unwrap();
        let id = rb.apply("t", "create", change("new", set(5))).unwrap().unwrap();
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "new"), Some(5));
        rb.revert(id).unwrap();
        assert_eq!(reg::read(Hive::Hkcu, K, "new").unwrap(), None);
        rb.revert(id).unwrap(); // idempotent
    }

    #[test]
    fn without_a_record_on_disk_nothing_changes() {
        let p = Paths::at(temp_dir("rb-blocked"));
        reg::delete_value(Hive::Hkcu, K, "blocked").unwrap();
        // A folder in the place of the file: it exists, but doesn't open.
        std::fs::create_dir(p.file("rollback_history.json")).unwrap();
        let rb = Rollback::load(&p);
        assert!(rb.apply("t", "x", change("blocked", set(1))).is_err());
        assert_eq!(reg::read(Hive::Hkcu, K, "blocked").unwrap(), None);
        assert_eq!(rb.active_count(), 0, "what didn't happen doesn't show in the list");
    }

    #[test]
    fn an_unreadable_history_is_kept() {
        let p = Paths::at(temp_dir("rb-junk"));
        std::fs::write(p.file("rollback_history.json"), b"{\"version\":1,\"entries\":[{\"id\":").unwrap();
        let rb = Rollback::load(&p);
        assert!(std::fs::read_to_string(rb.lost().unwrap()).unwrap().starts_with("{\"version\""));
        assert!(!p.file("rollback_history.json").exists() && rb.save(&mut rb.data.lock()).is_ok());
        assert!(Rollback::load(&p).lost().is_none());
    }

    #[test]
    fn undo_all_returns_to_the_original_even_with_many_layers() {
        let (rb, _) = engine("rb2");
        reg::write(Hive::Hkcu, K, "x", &RegValue::Dword(1)).unwrap();
        for v in [2, 3, 4] {
            rb.apply("t", "x", change("x", set(v))).unwrap();
        }
        rb.apply("other", "y", change("y", set(9))).unwrap();
        assert_eq!(rb.active_count(), 4);
        let (n, errs) = rb.revert_all(Some("t"));
        assert_eq!((n, errs.len()), (3, 0));
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "x"), Some(1));
        assert_eq!(rb.active_count(), 1);
        rb.revert_all(None);
        assert_eq!(reg::read(Hive::Hkcu, K, "y").unwrap(), None);
    }

    #[test]
    fn the_history_survives_a_restart_of_the_app() {
        let (rb, p) = engine("rb3");
        reg::write(Hive::Hkcu, K, "z", &RegValue::Sz("before".into())).unwrap();
        let id = rb.apply("t", "z", change("z", Some(RegValue::Sz("after".into())))).unwrap().unwrap();
        drop(rb);
        let rb = Rollback::load(&p);
        assert_eq!(rb.list()[0].status, Status::Applied);
        rb.revert(id).unwrap();
        assert_eq!(reg::read_str(Hive::Hkcu, K, "z").as_deref(), Some("before"));
    }

    #[test]
    fn no_change_makes_no_entry_and_a_failure_leaves_no_trace() {
        let (rb, _) = engine("rb4");
        reg::write(Hive::Hkcu, K, "w", &RegValue::Dword(1)).unwrap();
        assert!(rb.apply("t", "w", change("w", set(1))).unwrap().is_none());
        let bad = Change::PowerScheme { before: power::BALANCED.into(), after: power::HIGH_PERFORMANCE.into() };
        assert!(rb.apply("t", "bad", bad).is_err());
        assert!(rb.list().is_empty());
    }

    #[test]
    fn a_test_cannot_reach_the_real_windows() {
        let plan = power::active().ok();
        let after = [4, 8, 1];
        let all = [
            Change::PowerScheme { before: power::BALANCED.into(), after: power::POWER_SAVER.into() },
            Change::Mouse { before: after, after },
            Change::ScheduledTask { path: r"\alkaline-test".into(), before: false, after: true },
            Change::Registry {
                hive: Hive::Hklm,
                path: K.into(),
                name: "x".into(),
                before: None,
                after: Some(RegValue::Dword(1)),
            },
        ];
        for c in all {
            assert!(c.apply().is_err() && c.revert().is_err(), "{c:?}");
        }
        assert_eq!(power::active().ok(), plan);
    }

    #[test]
    fn notices_a_value_changed_outside_the_app() {
        let (rb, _) = engine("rb-drift");
        reg::write(Hive::Hkcu, K, "drift", &RegValue::Dword(0)).unwrap();
        for v in [1, 2] {
            rb.apply("t", "drift", change("drift", set(v))).unwrap();
        }
        let drifted = || rb.compared().iter().map(|l| l.drifted).collect::<Vec<_>>();
        assert_eq!(drifted(), [false, false], "the older layer was replaced by alkaline itself");
        reg::write(Hive::Hkcu, K, "drift", &RegValue::Dword(7)).unwrap();
        assert_eq!(drifted(), [true, false]);
        reg::delete_value(Hive::Hkcu, K, "drift").unwrap();
        assert_eq!(drifted(), [true, false], "deleting the value also counts");
        rb.revert_all(None);
        assert_eq!(drifted(), [false, false]);
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "drift"), Some(0));
    }

    #[test]
    fn titles_written_in_portuguese_follow_the_language() {
        use crate::i18n::{with, Lang, TempUnit};
        let p = Paths::at(temp_dir("rb-old"));
        let old = [
            ("Modo de Jogo", "Game Mode"),
            ("Otimizações para jogos em janela", "Optimizations for windowed games"),
            ("Não abrir o alkaline com o Windows", "Don't open alkaline with Windows"),
            ("Steam não inicia com o Windows", "Steam doesn't start with Windows"),
            ("Steam inicia com o Windows", "Steam starts with Windows"),
            ("Modo Eco: CPU até 80%", "Eco Mode: CPU up to 80%"),
            ("Modo Eco: RTX 3060 até 60 W", "Eco Mode: RTX 3060 up to 60 W"),
            ("DELL S2721 a 165 Hz", "DELL S2721 at 165 Hz"),
            ("Something else", "Something else"),
        ];
        let entries: Vec<_> = old
            .iter()
            .enumerate()
            .map(|(i, (title, _))| {
                let change = serde_json::to_value(change("old", set(i as u32 + 1))).unwrap();
                serde_json::json!({
                    "id": i, "ts": 0, "module": "t", "title": title, "target": "x", "status": "applied",
                    "revertedTs": null, "change": change,
                })
            })
            .collect();
        let file = serde_json::json!({ "version": 1, "entries": entries });
        std::fs::write(p.file("rollback_history.json"), file.to_string()).unwrap();
        let rb = Rollback::load(&p);
        let titles = || rb.list().iter().rev().map(|e| e.title.to_string()).collect::<Vec<_>>();
        assert_eq!(titles(), old.map(|(_, en)| en));
        assert_eq!(with(Lang::PtBr, TempUnit::C, titles), old.map(|(pt, _)| pt));
    }

    #[test]
    fn the_record_is_written_before_applying() {
        // A `pending` entry left by a crash can still be undone.
        let (rb, p) = engine("rb5");
        reg::write(Hive::Hkcu, K, "p", &RegValue::Dword(1)).unwrap();
        let c = change("p", set(2));
        let h = History {
            version: 1,
            entries: vec![Entry {
                id: 1,
                ts: 0,
                module: "t".into(),
                title: "p".into(),
                target: c.target(),
                status: Status::Pending,
                reverted_ts: None,
                needs_reboot: false,
                boot: None,
                change: c.clone(),
            }],
        };
        drop(rb);
        write_json(&p.file("rollback_history.json"), &h).unwrap();
        c.apply().unwrap();
        let rb = Rollback::load(&p);
        assert_eq!(rb.active_count(), 1);
        assert_eq!(rb.revert_all(None).0, 1);
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "p"), Some(1));
    }

    #[test]
    fn undoing_an_old_layer_takes_the_newer_ones_with_it() {
        let (rb, _) = engine("layers");
        let set = |v: u32| {
            let c = Change::registry(Hive::Hkcu, K, "layer", Some(RegValue::Dword(v))).unwrap();
            rb.apply("t", "layer", c).unwrap().unwrap()
        };
        let _ = reg::delete_value(Hive::Hkcu, K, "layer");
        let (a, b, c) = (set(1), set(2), set(3));
        rb.revert(b).unwrap();
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "layer"), Some(1));
        assert_eq!(rb.active_count(), 1);
        rb.revert(c).unwrap();
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "layer"), Some(1));
        rb.revert(a).unwrap();
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "layer"), None);
        assert_eq!(rb.active_count(), 0);
    }

    #[test]
    fn a_temporary_change_leaves_no_trace() {
        let (rb, _) = engine("rb6");
        reg::write(Hive::Hkcu, K, "t", &RegValue::Dword(7)).unwrap();
        let seen = rb.temporarily("t", "t", change("t", set(0)), || Ok(reg::read_u32(Hive::Hkcu, K, "t"))).unwrap();
        assert_eq!(seen, Some(0));
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "t"), Some(7));
        assert!(rb.list().is_empty());
        // Goes back to the original even when the operation fails.
        assert!(rb.temporarily("t", "t", change("t", set(0)), || Err::<(), _>(ApiError::new("x"))).is_err());
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "t"), Some(7));
    }

    #[test]
    fn a_gpu_limit_expires_on_restart() {
        let unit = gpuctl::Unit::Watts;
        let c = Change::GpuLimit { gpu: "g".into(), name: "GPU".into(), before: None, after: Some(90.0), unit };
        let e = |id, boot| Entry {
            id,
            ts: 0,
            module: "tuning".into(),
            title: "x".into(),
            target: c.target(),
            status: Status::Applied,
            reverted_ts: None,
            needs_reboot: false,
            boot,
            change: c.clone(),
        };
        let mut h = History { version: 1, entries: vec![e(1, Some(4)), e(2, Some(5)), e(3, None)] };
        expire(&mut h, 5);
        let st: Vec<_> = h.entries.iter().map(|e| e.is_active()).collect();
        assert_eq!(st, [false, true, true]);
    }
}
