//! Transactional engine of reversible changes.
//!
//! Order of each change: read the current value → write the record (`pending`) to disk → apply → mark as `applied`. If
//! the app crashes halfway, the original value is already saved and can be restored.
//!
//! What only makes sense together is one group: it goes in whole or not at all, shows as one line and is undone at once.

mod change;

pub use change::{Change, Line, DX_LIST};

use super::error::{ApiError, Res};
use super::paths::{insist, write_json, Paths};
use super::win::{boot_id, boot_time_ms, now_ms};
use crate::i18n::{msg, Key, Text};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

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
    /// The first entry of the group that was written together with this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<u64>,
    pub change: Change,
}

impl Entry {
    pub fn is_active(&self) -> bool {
        self.status != Status::Reverted
    }
    /// Entries written together have the same number.
    pub fn group(&self) -> u64 {
        self.batch.unwrap_or(self.id)
    }
}

/// What was written at once, as the Restore screen shows it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    /// Undoing this one undoes the whole group.
    pub id: u64,
    pub ts: u64,
    pub module: String,
    pub title: Text,
    pub status: Status,
    pub reverted_ts: Option<u64>,
    pub needs_reboot: bool,
    /// Still not undone, but Windows has another value now: the person or another program changed it afterwards.
    pub drifted: bool,
    pub lines: Vec<Shown>,
}

/// One of the changes of a group.
#[derive(Clone, Debug, Serialize)]
pub struct Shown {
    #[serde(flatten)]
    pub line: Line,
    pub drifted: bool,
}

impl Shown {
    /// Puts a change with the ones that are read together. Windows keeps some settings of a power plan once for each type
    /// of core: with the same values they are one line, and otherwise the name says that it's another type.
    pub fn add(all: &mut Vec<Self>, change: &Change, drifted: bool) {
        let mut line = change.line();
        if let Some(same) = all.iter_mut().find(|s| s.line == line) {
            same.drifted |= drifted;
            return;
        }
        if matches!(change, Change::PowerSetting { .. }) && all.iter().any(|s| s.line.what == line.what) {
            line.what = msg::change_other_cores(line.what);
        }
        all.push(Self { line, drifted });
    }
}

impl Listed {
    /// Entries of one group, from the newest to the oldest, and whether each one drifted.
    fn of(mut group: Vec<(Entry, bool)>) -> Self {
        // While a part of the group is still in effect, only that part matters.
        if group.iter().any(|(e, _)| e.is_active()) {
            group.retain(|(e, _)| e.is_active());
        }
        let pending = group.iter().any(|(e, _)| e.status == Status::Pending);
        // They read in the order in which they were written.
        let mut lines = vec![];
        group.iter().rev().for_each(|(e, drifted)| Shown::add(&mut lines, &e.change, *drifted));
        let (ts, drifted) = (group.last().map_or(0, |(e, _)| e.ts), group.iter().any(|(_, drifted)| *drifted));
        let e = group.swap_remove(0).0;
        Self {
            id: e.id,
            ts,
            module: e.module,
            title: e.title,
            status: if pending { Status::Pending } else { e.status },
            reverted_ts: e.reverted_ts,
            needs_reboot: e.needs_reboot,
            drifted,
            lines,
        }
    }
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

#[derive(Default)]
struct History {
    entries: Vec<Entry>,
    /// Entries that this version can't read, usually written by a newer one. They stay in the file as they are.
    foreign: Vec<Value>,
}

/// What is in the file.
#[derive(Deserialize)]
struct Stored {
    entries: Vec<Value>,
}

#[derive(Serialize)]
struct Saved<'a> {
    version: u32,
    entries: Vec<Record<'a>>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Record<'a> {
    Ours(&'a Entry),
    Foreign(&'a Value),
}

fn id_of(v: &Value) -> u64 {
    v["id"].as_u64().unwrap_or(0)
}

impl History {
    fn parse(json: &[u8]) -> serde_json::Result<Self> {
        let mut h = Self::default();
        for v in serde_json::from_slice::<Stored>(json)?.entries {
            match Entry::deserialize(&v) {
                Ok(mut e) => {
                    // Written in the language of the time; two changes to the same target have to match.
                    e.target = e.change.target();
                    e.title = e.title.recognize(TITLES);
                    h.entries.push(e);
                }
                Err(_) => h.foreign.push(v),
            }
        }
        Ok(h)
    }

    fn saved(&self) -> Saved<'_> {
        let mut all: Vec<(u64, Record)> = self.entries.iter().map(|e| (e.id, Record::Ours(e))).collect();
        all.extend(self.foreign.iter().map(|v| (id_of(v), Record::Foreign(v))));
        all.sort_by_key(|(id, _)| *id);
        Saved { version: 1, entries: all.into_iter().map(|(_, r)| r).collect() }
    }

    fn next_id(&self) -> u64 {
        self.entries.iter().map(|e| e.id).chain(self.foreign.iter().map(id_of)).max().unwrap_or(0) + 1
    }

    /// Entries of a history that was set aside come before the current ones: they are older, and undoing goes from the
    /// newest to the oldest.
    fn put_before(&mut self, mut older: Self) {
        let shift = older.next_id() - 1;
        for e in &mut self.entries {
            e.id += shift;
            e.batch = e.batch.map(|b| b + shift);
        }
        for v in &mut self.foreign {
            v["id"] = (id_of(v) + shift).into();
            if let Some(b) = v["batch"].as_u64() {
                v["batch"] = (b + shift).into();
            }
        }
        older.entries.append(&mut self.entries);
        older.foreign.append(&mut self.foreign);
        *self = older;
    }

    /// Undone changes are only history. Limits the size of the file, always by whole groups.
    fn trim(&mut self) {
        let mut extra = self.entries.iter().filter(|e| !e.is_active()).count().saturating_sub(MAX_REVERTED);
        while extra > 0 {
            let done = |g: u64| self.entries.iter().all(|e| e.group() != g || !e.is_active());
            let Some(oldest) = self.entries.iter().map(Entry::group).find(|g| done(*g)) else { return };
            let before = self.entries.len();
            self.entries.retain(|e| e.group() != oldest);
            extra = extra.saturating_sub(before - self.entries.len());
        }
    }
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
/// Name of a history that a version of alkaline couldn't read and set aside: `rollback_history.unreadable-<ms>.json`.
const ASIDE: &str = "unreadable-";

impl Rollback {
    pub fn load(paths: &Paths) -> Self {
        let file = paths.undo.join("rollback_history.json");
        let (mut data, mut blocked, mut lost) = (History::default(), false, None);
        // Before looking at the current one, which may be set aside right here.
        let aside = set_aside(&file);
        match insist(|| std::fs::read(&file)) {
            Ok(b) => match History::parse(&b) {
                Ok(h) => data = h,
                // An unreadable history may still hold original values: keeps a copy instead of overwriting it.
                Err(_) => {
                    let copy = file.with_extension(format!("{ASIDE}{}.json", now_ms()));
                    blocked = std::fs::rename(&file, &copy).is_err();
                    lost = Some(if blocked { file.clone() } else { copy });
                }
            },
            Err(e) => blocked = e.kind() != std::io::ErrorKind::NotFound,
        }
        let mut recovered = vec![];
        for (copy, older) in aside.into_iter().filter(|_| !blocked) {
            data.put_before(older);
            recovered.push(copy);
        }
        expire(&mut data, boot_id());
        let this = Self { file, data: Mutex::new(data), blocked, lost };
        // The copies only go away once everything in them is in the history on disk.
        if !recovered.is_empty() && this.save(&mut this.data.lock()).is_ok() {
            for p in recovered {
                let _ = std::fs::remove_file(p);
            }
        }
        this
    }

    pub fn lost(&self) -> Option<&PathBuf> {
        self.lost.as_ref()
    }

    fn save(&self, h: &mut History) -> Res<()> {
        if self.blocked {
            return Err(ApiError::new(msg::rollback_blocked()));
        }
        h.trim();
        write_json(&self.file, &h.saved()).map_err(|e| ApiError::from(e).context(Key::rollback_not_saved))
    }

    /// Applies with a record made first. Changes without effect create no entry and return `None`.
    pub fn apply(&self, module: &str, title: impl Into<Text>, change: Change) -> Res<Option<u64>> {
        Ok(self.apply_many(module, title, vec![change], false)?.first().copied())
    }

    /// Applies a group: either everything goes in or nothing does. The ones without effect stay out. Returns the entries.
    pub fn apply_many(
        &self,
        module: &str,
        title: impl Into<Text>,
        changes: Vec<Change>,
        needs_reboot: bool,
    ) -> Res<Vec<u64>> {
        let changes: Vec<Change> = changes.into_iter().filter(|c| !c.is_noop()).collect();
        if changes.is_empty() {
            return Ok(vec![]);
        }
        let title = title.into();
        let mut h = self.data.lock();
        let first = h.next_id();
        let ids: Vec<u64> = (first..first + changes.len() as u64).collect();
        for (id, change) in ids.iter().zip(&changes) {
            h.entries.push(Entry {
                id: *id,
                ts: now_ms(),
                module: module.into(),
                title: title.clone(),
                target: change.target(),
                status: Status::Pending,
                reverted_ts: None,
                needs_reboot,
                boot: change.is_volatile().then(boot_id),
                batch: (ids.len() > 1).then_some(first),
                change: change.clone(),
            });
        }
        if let Err(e) = self.save(&mut h) {
            // Without the record on disk, the change doesn't happen.
            h.entries.retain(|e| e.id < first);
            return Err(e);
        }
        for (i, change) in changes.iter().enumerate() {
            let Err(e) = change.apply() else { continue };
            // Gives back whatever was changed, from the last to the first. The one that failed may have changed a part.
            if !matches!(change, Change::Device { .. }) {
                let _ = change.revert();
            }
            let stuck: Vec<u64> = (0..i).rev().filter(|i| changes[*i].revert().is_err()).map(|i| ids[i]).collect();
            // What Windows didn't take back stays in the history, to be undone later.
            h.entries.retain(|e| e.id < first || stuck.contains(&e.id));
            h.entries.iter_mut().filter(|e| e.id >= first).for_each(|e| e.status = Status::Applied);
            self.save(&mut h)?;
            return Err(e);
        }
        h.entries.iter_mut().filter(|e| e.id >= first).for_each(|e| e.status = Status::Applied);
        self.save(&mut h)?;
        Ok(ids)
    }

    pub fn list(&self) -> Vec<Entry> {
        let mut v = self.data.lock().entries.clone();
        v.reverse();
        v
    }

    /// The history as groups, compared with what Windows has now. Only the newest change of each target can be compared:
    /// the older ones were already replaced by it.
    pub fn compared(&self) -> Vec<Listed> {
        let mut seen: Vec<Text> = vec![];
        let mut groups: Vec<Vec<(Entry, bool)>> = vec![];
        for e in self.list() {
            let newest = e.is_active() && !seen.contains(&e.target);
            if newest {
                seen.push(e.target.clone());
            }
            let drifted = newest && e.status == Status::Applied && e.change.holds() == Some(false);
            match groups.iter_mut().find(|g| g[0].0.group() == e.group()) {
                Some(g) => g.push((e, drifted)),
                None => groups.push(vec![(e, drifted)]),
            }
        }
        groups.into_iter().map(Listed::of).collect()
    }

    /// Optimizations, fixes and modes still in effect, of one module or of all of them: a group counts once.
    pub fn active_count(&self, module: Option<&str>) -> usize {
        let h = self.data.lock();
        let ours = h.entries.iter().filter(|e| e.is_active() && module.is_none_or(|m| m == e.module));
        let mut all: Vec<u64> = ours.map(Entry::group).collect();
        all.sort_unstable();
        all.dedup();
        all.len()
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
            if let Some((hive, top)) = h.entries[i].change.made() {
                h.entries.iter_mut().filter(|e| e.is_active()).for_each(|e| e.change.inherit(hive, &top));
            }
            self.save(&mut h)?;
        }
        Ok(())
    }

    /// Undoes the change and the ones that were written together with it. One that fails doesn't stop the others.
    pub fn revert_group(&self, id: u64) -> Res<()> {
        let group = self.data.lock().entries.iter().find(|e| e.id == id).map(Entry::group);
        let group = group.ok_or_else(|| ApiError::invalid(Key::rollback_not_found))?;
        self.revert_each(|e| e.group() == group).1.into_iter().next().map_or(Ok(()), |(_, e)| Err(e))
    }

    /// Undoes from newest to oldest, so that several changes on the same target end at the original.
    pub fn revert_all(&self, module: Option<&str>) -> (usize, Vec<Text>) {
        self.revert_where(|e| module.is_none_or(|m| m == e.module))
    }

    /// (groups undone, what went wrong in the others)
    pub fn revert_where(&self, f: impl Fn(&Entry) -> bool) -> (usize, Vec<Text>) {
        let (ok, errors) = self.revert_each(f);
        (ok, errors.into_iter().map(|(title, e)| msg::error_context(title, e)).collect())
    }

    /// (groups undone, one error for each group that wasn't)
    fn revert_each(&self, f: impl Fn(&Entry) -> bool) -> (usize, Vec<(Text, ApiError)>) {
        let all: Vec<(u64, u64, Text)> = {
            let h = self.data.lock();
            let ours = h.entries.iter().rev().filter(|e| e.is_active() && f(e));
            ours.map(|e| (e.group(), e.id, e.title.clone())).collect()
        };
        let mut groups: Vec<u64> = vec![];
        let mut errors: Vec<(u64, Text, ApiError)> = vec![];
        for (group, id, title) in all {
            if !groups.contains(&group) {
                groups.push(group);
            }
            if let Err(e) = self.revert(id) {
                if !errors.iter().any(|(g, ..)| *g == group) {
                    errors.push((group, title, e));
                }
            }
        }
        (groups.len() - errors.len(), errors.into_iter().map(|(_, t, e)| (t, e)).collect())
    }

    /// Oldest active entry of a target: holds its original factory value.
    pub fn find_active(&self, target: &Text) -> Option<Entry> {
        self.data.lock().entries.iter().find(|e| e.is_active() && e.target == *target).cloned()
    }
}

/// Histories that an older version couldn't read, because this one had written them, from the newest to the oldest.
fn set_aside(file: &Path) -> Vec<(PathBuf, History)> {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let when = |p: &Path| -> Option<u64> {
        let name = p.file_name()?.to_str()?.strip_prefix(&stem)?.strip_prefix('.')?;
        name.strip_prefix(ASIDE)?.strip_suffix(".json")?.parse().ok()
    };
    let files = file.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten();
    let mut all: Vec<(u64, PathBuf)> = files.filter_map(|f| Some((when(&f.path())?, f.path()))).collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    let read = |p: &Path| History::parse(&std::fs::read(p).ok()?).ok();
    all.into_iter().filter_map(|(_, p)| read(&p).map(|h| (p, h))).collect()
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
    use crate::core::reg::{self, Hive, RegValue};
    use crate::core::sys::{power, services, tasks};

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
    fn entry(id: u64, change: Change) -> Entry {
        Entry {
            id,
            ts: id,
            module: "t".into(),
            title: "x".into(),
            target: change.target(),
            status: Status::Applied,
            reverted_ts: None,
            needs_reboot: false,
            boot: None,
            batch: None,
            change,
        }
    }

    #[test]
    fn a_setting_that_windows_keeps_for_each_type_of_core_is_one_line() {
        let [all, fast, _] = power::PROC_MAX_STATES;
        let shown = |changes: &[(&str, u32, bool)]| {
            let mut out = vec![];
            for (setting, before, drifted) in changes {
                let change = Change::PowerSetting {
                    scheme: power::BALANCED.into(),
                    subgroup: power::SUB_PROCESSOR.into(),
                    setting: (*setting).into(),
                    before: (*before, *before),
                    after: (80, 80),
                };
                Shown::add(&mut out, &change, *drifted);
            }
            out
        };
        let one = shown(&[(all, 100, false), (fast, 100, true)]);
        assert!(one.len() == 1 && one[0].drifted, "{one:?}");
        // With different values they are two, and the names tell them apart.
        let two = shown(&[(all, 100, true), (fast, 99, false)]);
        assert!(two.len() == 2 && two[0].line.what != two[1].line.what && !two[1].drifted, "{two:?}");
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
    fn undoing_takes_away_the_keys_that_were_made() {
        let (rb, _) = engine("rb-keys");
        const TOP: &str = r"Software\alkaline-keys";
        const DEEP: &str = r"Software\alkaline-keys\Policies\Explorer";
        let deep = |name: &str| Change::registry(Hive::Hkcu, DEEP, name, set(1)).unwrap();
        // Two values written together in a key that didn't exist.
        let ids = rb.apply_many("t", "x", vec![deep("a"), deep("b")], false).unwrap();
        rb.revert(ids[1]).unwrap();
        assert!(reg::exists(Hive::Hkcu, DEEP), "the first value is still there");
        rb.revert(ids[0]).unwrap();
        assert!(!reg::exists(Hive::Hkcu, TOP));
        // A key that was already there stays, empty as it was.
        reg::write(Hive::Hkcu, TOP, "x", &RegValue::Dword(1)).unwrap();
        reg::delete_value(Hive::Hkcu, TOP, "x").unwrap();
        let id = rb.apply("t", "x", deep("a")).unwrap().unwrap();
        rb.revert(id).unwrap();
        assert_eq!((reg::exists(Hive::Hkcu, TOP), reg::subkeys(Hive::Hkcu, TOP)), (true, vec![]));
        // What another program put there afterwards stays too.
        let id = rb.apply("t", "x", deep("a")).unwrap().unwrap();
        reg::write(Hive::Hkcu, DEEP, "theirs", &RegValue::Dword(1)).unwrap();
        rb.revert(id).unwrap();
        assert_eq!(reg::values(Hive::Hkcu, DEEP), [("theirs".to_string(), RegValue::Dword(1))]);
    }

    #[test]
    fn the_last_change_takes_away_the_keys_that_an_older_one_made() {
        let p = Paths::at(temp_dir("rb-heir"));
        const TOP: &str = r"Software\alkaline-heir";
        let at = |key: &str| Change::registry(Hive::Hkcu, &format!(r"{TOP}\{key}"), "v", set(1)).unwrap();
        let rb = Rollback::load(&p);
        let first = rb.apply("t", "x", at("one")).unwrap().unwrap();
        let second = rb.apply("t", "x", at("two")).unwrap().unwrap();
        rb.revert(first).unwrap();
        assert_eq!(reg::subkeys(Hive::Hkcu, TOP), ["two"]);
        // The app was closed in between.
        Rollback::load(&p).revert(second).unwrap();
        assert!(!reg::exists(Hive::Hkcu, TOP));
    }

    #[test]
    fn a_value_written_in_a_strange_way_comes_back_byte_for_byte() {
        let (rb, _) = engine("rb-bytes");
        // "High" without the zero at the end, as some installers write it.
        let raw: Vec<u8> = "High".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let strange = RegValue::Other(1, raw.clone());
        reg::write(Hive::Hkcu, K, "strange", &strange).unwrap();
        assert_eq!(reg::read_str(Hive::Hkcu, K, "strange").unwrap(), "High");
        let same = change("strange", Some(RegValue::Sz("High".into())));
        assert!(same.is_noop(), "it already says that");
        let c = change("strange", Some(RegValue::Sz("Medium".into())));
        assert_eq!(c.line().before.to_string(), "High");
        let id = rb.apply("t", "x", c).unwrap().unwrap();
        rb.revert(id).unwrap();
        assert_eq!(reg::read_exact(Hive::Hkcu, K, "strange").unwrap(), Some(strange));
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
        assert_eq!(rb.active_count(None), 0, "what didn't happen doesn't show in the list");
    }

    #[test]
    fn an_unreadable_history_is_kept() {
        let p = Paths::at(temp_dir("rb-junk"));
        std::fs::write(p.file("rollback_history.json"), b"{\"version\":1,\"entries\":[{\"id\":").unwrap();
        let rb = Rollback::load(&p);
        let copy = rb.lost().unwrap().clone();
        assert!(!p.file("rollback_history.json").exists() && rb.save(&mut rb.data.lock()).is_ok());
        let rb = Rollback::load(&p);
        assert!(rb.lost().is_none() && rb.list().is_empty());
        assert!(std::fs::read_to_string(copy).unwrap().starts_with("{\"version\""), "what can't be read stays there");
    }

    /// A change that only a newer alkaline knows.
    fn foreign(id: u64) -> Value {
        serde_json::json!({
            "id": id, "ts": 5, "module": "future", "title": "Something new", "target": "x", "status": "applied",
            "revertedTs": null, "change": { "kind": "from_the_future", "before": 1, "after": 2 },
        })
    }

    #[test]
    fn a_change_of_a_newer_version_is_not_lost() {
        let (rb, p) = engine("rb-newer");
        rb.apply("t", "x", change("newer", set(1))).unwrap();
        let read =
            || serde_json::from_slice::<Value>(&std::fs::read(p.file("rollback_history.json")).unwrap()).unwrap();
        let mut file = read();
        file["entries"].as_array_mut().unwrap().push(foreign(7));
        std::fs::write(p.file("rollback_history.json"), file.to_string()).unwrap();
        let rb = Rollback::load(&p);
        assert!(rb.lost().is_none());
        assert_eq!(rb.list().len(), 1, "the ones that this version knows are still there");
        // The next one doesn't take the number of the one that it can't read, and both stay in the file.
        assert_eq!(rb.apply("t", "y", change("newer2", set(1))).unwrap(), Some(8));
        assert_eq!(read()["entries"][1], foreign(7));
        rb.revert_all(None);
        assert_eq!(read()["entries"][1], foreign(7));
    }

    #[test]
    fn a_history_that_an_older_version_set_aside_comes_back() {
        let (rb, p) = engine("rb-older");
        reg::write(Hive::Hkcu, K, "aside", &RegValue::Dword(1)).unwrap();
        rb.apply_many("t", "both", vec![change("aside", set(2)), change("aside2", set(2))], false).unwrap();
        // What 1.0.1 does with a kind of change that it doesn't know: renames the file and starts from zero.
        let (file, copy) = (p.file("rollback_history.json"), p.file("rollback_history.unreadable-1700000000000.json"));
        std::fs::rename(&file, &copy).unwrap();
        let rb = Rollback::load(&p);
        rb.revert_all(None);
        std::fs::rename(&file, &copy).unwrap();
        let old = Rollback { file: file.clone(), data: Mutex::default(), blocked: false, lost: None };
        reg::write(Hive::Hkcu, K, "aside", &RegValue::Dword(2)).unwrap();
        old.apply("t", "later", change("aside", set(3))).unwrap();
        old.apply_many("t", "group", vec![change("aside3", set(1)), change("aside4", set(1))], false).unwrap();
        drop(old);
        let rb = Rollback::load(&p);
        assert!(!copy.exists() && rb.lost().is_none());
        let all: Vec<_> = rb.list().iter().rev().map(|e| (e.id, e.batch, e.title.to_string())).collect();
        let expected = [
            (1, Some(1), "both"),
            (2, Some(1), "both"),
            (3, None, "later"),
            (4, Some(4), "group"),
            (5, Some(4), "group"),
        ];
        assert_eq!(all, expected.map(|(id, batch, title)| (id, batch, title.to_string())));
        assert_eq!(Rollback::load(&p).list().len(), 5, "it was written to the disk");
        rb.revert_all(None);
    }

    #[test]
    fn undo_all_returns_to_the_original_even_with_many_layers() {
        let (rb, _) = engine("rb2");
        reg::write(Hive::Hkcu, K, "x", &RegValue::Dword(1)).unwrap();
        for v in [2, 3, 4] {
            rb.apply("t", "x", change("x", set(v))).unwrap();
        }
        rb.apply("other", "y", change("y", set(9))).unwrap();
        assert_eq!(rb.active_count(None), 4);
        let (n, errs) = rb.revert_all(Some("t"));
        assert_eq!((n, errs.len()), (3, 0));
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "x"), Some(1));
        assert_eq!(rb.active_count(None), 1);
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
        assert!(rb.apply("t", "bad", refused()).is_err());
        assert!(rb.list().is_empty());
    }

    #[test]
    fn a_test_cannot_reach_the_real_windows() {
        let all = [
            Change::ScheduledTask { path: r"\alkaline-test".into(), before: false, after: true },
            Change::Firewall { app: r"C:\alkaline-test.exe".into(), blocked: false },
            Change::Device { instance_id: "alkaline-test".into(), name: "x".into(), backup: "x".into() },
            // A real service, because the test didn't prepare one with this name.
            Change::Service {
                name: "Spooler".into(),
                label: "x".into(),
                before: services::State { start: services::Start::Automatic, running: true },
                after: services::Start::Disabled,
            },
        ];
        for c in all {
            assert!(c.apply().is_err() && c.revert().is_err(), "{c:?}");
        }
    }

    #[test]
    fn a_group_goes_in_whole_and_comes_out_whole() {
        let (rb, _) = engine("rb-group");
        reg::write(Hive::Hkcu, K, "g1", &RegValue::Dword(1)).unwrap();
        let three = vec![change("g1", set(2)), change("g2", None), change("g3", set(4))];
        let ids = rb.apply_many("t", "group", three, true).unwrap();
        assert_eq!(ids.len(), 2, "what changes nothing stays out");
        assert_eq!(rb.active_count(None), 1, "a group counts once");
        let all = rb.compared();
        assert_eq!((all.len(), all[0].id, all[0].lines.len()), (1, ids[1], 2));
        assert!(all[0].needs_reboot && !all[0].drifted);
        assert_eq!(
            [0, 1].map(|i| all[0].lines[i].line.after.to_string()),
            ["2", "4"],
            "in the order they were written"
        );
        // Someone else changes one of the values.
        reg::write(Hive::Hkcu, K, "g3", &RegValue::Dword(9)).unwrap();
        let l = &rb.compared()[0];
        assert_eq!((l.drifted, l.lines[0].drifted, l.lines[1].drifted), (true, false, true));
        rb.revert_group(ids[1]).unwrap();
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "g1"), Some(1));
        assert_eq!(reg::read(Hive::Hkcu, K, "g3").unwrap(), None);
        assert_eq!((rb.active_count(None), rb.compared()[0].status), (0, Status::Reverted));
        assert_eq!(rb.compared()[0].lines.len(), 2, "undone, it still tells everything that it was");
    }

    /// A program that is uninstalled takes its scheduled tasks along, and "Undo all" would say forever that it failed.
    #[test]
    fn what_left_with_its_program_does_not_stay_in_the_list() {
        const TASK: &str = r"\ACME\Updater";
        let (rb, _) = engine("rb-gone");
        crate::core::pretend::put(&format!("task:{TASK}"), &Some(true));
        rb.apply("startup", "x", Change::task(TASK, false).unwrap()).unwrap().unwrap();
        assert_eq!(tasks::state(TASK).unwrap(), Some(false));
        crate::core::pretend::put(&format!("task:{TASK}"), &None::<bool>);
        assert_eq!(rb.revert_all(None), (1, vec![]));
        assert_eq!((tasks::state(TASK).unwrap(), rb.active_count(None)), (None, 0));
    }

    #[test]
    fn a_plan_that_was_deleted_gives_way_to_the_one_of_windows() {
        let _windows = crate::core::sys::tweaks::factory_windows();
        const OWN: &str = "11111111-2222-3333-4444-555555555555";
        let (rb, _) = engine("rb-plan");
        let plans = |all: &[&str]| crate::core::pretend::put("power:plans", &all);
        let there_and_back = |gone: bool| {
            plans(&[power::BALANCED, power::HIGH_PERFORMANCE, OWN]);
            crate::core::pretend::put("power:active", &OWN);
            rb.apply("t", "x", Change::power_scheme(power::HIGH_PERFORMANCE).unwrap()).unwrap().unwrap();
            if gone {
                plans(&[power::BALANCED, power::HIGH_PERFORMANCE]);
            }
            assert_eq!(rb.revert_all(None), (1, vec![]));
            power::active().unwrap()
        };
        assert_eq!(there_and_back(false), OWN);
        assert_eq!(there_and_back(true), power::BALANCED, "the person deleted the plan in the meantime");
    }

    /// A change that this test can't write: the engine refuses it, as Windows would refuse it without permission.
    fn refused() -> Change {
        Change::ScheduledTask { path: r"\alkaline-test".into(), before: false, after: true }
    }

    #[test]
    fn a_group_that_fails_halfway_leaves_nothing_behind() {
        let (rb, p) = engine("rb-half");
        reg::write(Hive::Hkcu, K, "h1", &RegValue::Dword(1)).unwrap();
        let bad = vec![change("h1", set(2)), change("h2", set(2)), refused(), change("h3", set(2))];
        assert!(rb.apply_many("t", "half", bad, false).is_err());
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "h1"), Some(1));
        assert!(["h2", "h3"].iter().all(|n| reg::read(Hive::Hkcu, K, n).unwrap().is_none()));
        assert!(rb.list().is_empty() && Rollback::load(&p).list().is_empty());
    }

    #[test]
    fn a_part_that_cannot_be_undone_stays_in_the_list() {
        let (_, p) = engine("rb-part");
        let c = change("part", set(2));
        c.apply().unwrap();
        let entries = [entry(1, c), entry(2, refused())].map(|e| Entry { batch: Some(1), ..e }).into();
        let h = History { entries, foreign: vec![] };
        write_json(&p.file("rollback_history.json"), &h.saved()).unwrap();
        let rb = Rollback::load(&p);
        assert!(rb.revert_group(1).is_err());
        assert_eq!(reg::read(Hive::Hkcu, K, "part").unwrap(), None, "the rest goes back anyway");
        let all = rb.compared();
        assert_eq!((all[0].status, all[0].lines.len(), rb.active_count(None)), (Status::Applied, 1, 1));
        let (n, errors) = rb.revert_all(None);
        assert_eq!((n, errors.len()), (0, 1));
    }

    #[test]
    fn old_undone_groups_leave_the_file_whole() {
        let (rb, _) = engine("rb-trim");
        for i in 0..(MAX_REVERTED as u32 / 2 + 5) {
            rb.apply_many("t", "x", vec![change("t1", set(i + 1)), change("t2", set(i + 1))], false).unwrap();
            rb.revert_all(None);
        }
        let all = rb.list();
        assert!(all.len() <= MAX_REVERTED + 2, "{}", all.len());
        assert!(rb.compared().iter().all(|l| l.lines.len() == 2), "never half of a group");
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
            ("COM3 liberada", "COM3 freed"),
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
        let entries = vec![Entry { status: Status::Pending, ..entry(1, c.clone()) }];
        drop(rb);
        write_json(&p.file("rollback_history.json"), &History { entries, foreign: vec![] }.saved()).unwrap();
        c.apply().unwrap();
        let rb = Rollback::load(&p);
        assert_eq!(rb.active_count(None), 1);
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
        assert_eq!(rb.active_count(None), 1);
        rb.revert(c).unwrap();
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "layer"), Some(1));
        rb.revert(a).unwrap();
        assert_eq!(reg::read_u32(Hive::Hkcu, K, "layer"), None);
        assert_eq!(rb.active_count(None), 0);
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
        let limit = Change::GpuLimit {
            gpu: "g".into(),
            name: "GPU".into(),
            before: None,
            after: Some(90.0),
            unit: crate::core::gpuctl::Unit::Watts,
        };
        let e = |id, boot| Entry { boot, ..entry(id, limit.clone()) };
        let mut h = History { entries: vec![e(1, Some(4)), e(2, Some(5)), e(3, None)], foreign: vec![] };
        expire(&mut h, 5);
        let st: Vec<_> = h.entries.iter().map(|e| e.is_active()).collect();
        assert_eq!(st, [false, true, true]);
    }

    #[test]
    fn the_title_of_a_group_follows_the_language() {
        use crate::i18n::{with, Lang, TempUnit};
        let (rb, p) = engine("rb-title");
        rb.apply_many("t", Key::tweak_game_mode, vec![change("l1", set(1)), change("l2", set(1))], false).unwrap();
        let rb = Rollback::load(&p);
        let title = || rb.compared()[0].title.to_string();
        assert_eq!([title(), with(Lang::PtBr, TempUnit::C, title)], ["Game Mode", "Modo de Jogo"]);
        rb.revert_all(None);
    }
}
