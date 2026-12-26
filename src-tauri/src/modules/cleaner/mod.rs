//! Cleaner: measures shader caches, temporary files, old Windows Update downloads, crash dumps and the Recycle Bin, and
//! deletes only after confirmation. What doesn't come back by itself starts out unchecked.

mod places;

use crate::core::sys::storage;
use crate::core::wipe::{self, Freed};
use crate::core::worker::{Status, Worker};
use crate::core::{recycle, scan, ApiError, Ctx, Res};
use crate::i18n::{msg, Key};
use places::{Place, Rule};
use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    id: &'static str,
    /// `shaders`, `temp`, `update` or `optional`
    group: &'static str,
    title: Key,
    detail: Key,
    paths: Vec<String>,
    bytes: u64,
    files: u64,
    /// Too recent to delete safely; they stay in place.
    recent: u64,
    needs_admin: bool,
    /// It doesn't come back by itself: it only goes when the person chooses it.
    optional: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    /// `scan` or `clean`
    phase: &'static str,
    current: Option<Key>,
    /// Categories found on this PC, from largest to smallest.
    items: Vec<Item>,
    scanned: bool,
    /// Result of the last cleanup.
    result: Option<Report>,
}

impl Job {
    /// What went leaves the list right away: after a cancel, nobody measures it again.
    fn forget(&mut self, id: &str, freed: Freed) {
        if let Some(i) = self.items.iter_mut().find(|i| i.id == id) {
            i.bytes = i.bytes.saturating_sub(freed.bytes);
            i.files = i.files.saturating_sub(freed.files);
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    freed: Freed,
    items: Vec<Line>,
    /// Free space on the Windows drive, before and after.
    free_before: u64,
    free_after: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Line {
    title: Key,
    #[serde(flatten)]
    freed: Freed,
}

static JOB: LazyLock<Worker<Job>> = LazyLock::new(Worker::default);

pub fn status(_: &Arc<Ctx>, _: ()) -> Res<Status<Job>> {
    Ok(JOB.status())
}

/// Works out what can be recovered, without deleting anything.
pub fn start(ctx: &Arc<Ctx>, _: ()) -> Res<Status<Job>> {
    let result = JOB.get().result;
    let elevated = ctx.elevated;
    JOB.start("alkaline-cleaner", Job { phase: "scan", result, ..Job::default() }, move |w| {
        measure(elevated, w);
    })?;
    Ok(JOB.status())
}

pub fn stop(_: &Arc<Ctx>, _: ()) -> Res<()> {
    JOB.stop();
    Ok(())
}

fn measure(elevated: bool, w: &Worker<Job>) {
    let mut items = vec![];
    for p in places::all() {
        if w.cancelled() {
            return;
        }
        w.update(|s| s.current = Some(p.title));
        let (mut bytes, mut files, mut recent) = (0, 0, 0);
        let mut count = |e: &scan::Entry| {
            if e.dir {
            } else if p.rule.keeps(e) {
                recent += 1;
            } else {
                bytes += e.disk;
                files += 1;
            }
        };
        for f in &p.found {
            match scan::file(f) {
                Some(e) => count(&e),
                None => scan::walk(f, 32, &mut |_, e| count(e)),
            }
        }
        if p.id == places::BIN {
            // A PC without any Recycle Bin has nothing to show.
            match recycle::contents() {
                Ok(c) => (bytes, files) = c,
                Err(_) => continue,
            }
        }
        items.push(Item {
            id: p.id,
            group: p.group,
            title: p.title,
            detail: p.detail,
            paths: p.found.iter().map(|f| f.to_string_lossy().into_owned()).collect(),
            bytes,
            files,
            recent,
            needs_admin: p.admin && !elevated,
            optional: p.optional,
        });
    }
    items.sort_by_key(|i| std::cmp::Reverse(i.bytes));
    w.update(|s| {
        s.items = items;
        s.scanned = true;
        s.current = None;
    });
}

#[derive(Deserialize)]
pub struct CleanArgs {
    ids: Vec<String>,
}

/// Deletes the contents of the chosen categories. Files in use or recent stay.
pub fn clean(ctx: &Arc<Ctx>, a: CleanArgs) -> Res<Status<Job>> {
    let list: Vec<Place> = places::all().into_iter().filter(|p| a.ids.iter().any(|i| i == p.id)).collect();
    if list.is_empty() {
        return Err(ApiError::invalid(msg::cleaner_nothing()));
    }
    if list.iter().any(|p| p.admin) {
        ctx.require_admin(msg::cleaner_windows_files())?;
    }
    let elevated = ctx.elevated;
    let old = JOB.get();
    JOB.start("alkaline-cleaner", Job { phase: "clean", result: None, ..old }, move |w| {
        let mut r = Report { free_before: free(), ..Report::default() };
        for p in &list {
            if w.cancelled() {
                break;
            }
            w.update(|s| s.current = Some(p.title));
            let freed = empty(p, w.cancel_flag());
            r.freed.add(freed);
            r.items.push(Line { title: p.title, freed });
            w.update(|s| s.forget(p.id, freed));
        }
        r.free_after = free();
        w.update(|s| s.result = Some(r));
        measure(elevated, w);
    })?;
    Ok(JOB.status())
}

fn empty(p: &Place, cancel: &AtomicBool) -> Freed {
    use std::sync::atomic::Ordering;
    let mut out = Freed::default();
    // After canceling, the rest counts as kept by the rule and nothing else is deleted.
    let keep = |e: &scan::Entry| cancel.load(Ordering::Relaxed) || p.rule.keeps(e);
    for f in &p.found {
        out.add(match scan::file(f) {
            Some(e) if keep(&e) => Freed::default(),
            Some(_) => wipe::remove_files(std::slice::from_ref(f)),
            None => wipe::empty_dir(f, &keep),
        });
    }
    if p.id == places::BIN && !cancel.load(Ordering::Relaxed) {
        out.add(empty_bin());
    }
    out
}

/// Windows deletes everything at once, and the difference says what went.
fn empty_bin() -> Freed {
    let of = || recycle::contents().unwrap_or_default();
    let before = of();
    if before.1 > 0 {
        let _ = recycle::empty();
    }
    let after = of();
    Freed {
        bytes: before.0.saturating_sub(after.0),
        files: before.1.saturating_sub(after.1),
        kept: after.1,
        kept_bytes: after.0,
    }
}

fn free() -> u64 {
    let win = crate::core::folders::windows();
    let letter = win.as_ref().and_then(|w| w.to_string_lossy().chars().next());
    storage::volumes().into_iter().find(|v| v.letter.chars().next() == letter).map_or(0, |v| v.free)
}

pub fn shutdown() {
    JOB.stop_and_wait(Duration::from_secs(5));
}

impl Rule {
    fn keeps(self, e: &scan::Entry) -> bool {
        let recent = |h: u64| e.modified.saturating_add(h * 3_600_000) > crate::core::win::now_ms();
        match self {
            Rule::All => false,
            Rule::OlderThan(h) => recent(h),
            Rule::FilesOlderThan(h) => e.dir || recent(h),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::{Path, PathBuf};

    fn place(rule: Rule, found: Vec<PathBuf>) -> Place {
        let (title, detail) = (Key::other, Key::other);
        Place { id: "t", group: "temp", title, detail, admin: false, optional: false, rule, found }
    }

    /// As if nobody had touched it for two days.
    fn age(p: &Path) {
        // Folders only open with FILE_FLAG_BACKUP_SEMANTICS.
        let f = std::fs::File::options().write(true).custom_flags(0x0200_0000).open(p).unwrap();
        f.set_modified(std::time::SystemTime::now() - Duration::from_secs(48 * 3600)).unwrap();
    }

    #[test]
    fn a_dump_goes_and_the_folders_of_windows_stay() {
        let r = temp_dir("cleaner-dumps");
        let (dump, live) = (r.join("MEMORY.DMP"), r.join("LiveKernelReports"));
        std::fs::create_dir_all(live.join("WATCHDOG")).unwrap();
        for f in [&dump, &live.join(r"WATCHDOG\old.dmp"), &live.join(r"WATCHDOG\new.dmp")] {
            std::fs::write(f, vec![1u8; 5000]).unwrap();
        }
        let p = place(Rule::FilesOlderThan(24), vec![dump.clone(), live.clone()]);
        assert_eq!(empty(&p, &AtomicBool::new(false)), Freed::default(), "all of them are recent");
        for f in [dump.clone(), live.join(r"WATCHDOG\old.dmp"), live.join("WATCHDOG")] {
            age(&f);
        }
        assert_eq!(empty(&p, &AtomicBool::new(true)).files, 0, "canceled");
        let f = empty(&p, &AtomicBool::new(false));
        assert_eq!((f.files, f.kept), (2, 0), "{f:?}");
        assert!(!dump.exists() && live.join(r"WATCHDOG\new.dmp").exists());
        std::fs::remove_file(live.join(r"WATCHDOG\new.dmp")).unwrap();
        empty(&p, &AtomicBool::new(false));
        assert!(live.join("WATCHDOG").is_dir());
        std::fs::remove_dir_all(r).unwrap();
    }

    /// A canceled cleanup used to keep the sizes from before, with the files already gone.
    #[test]
    fn what_went_leaves_the_list_without_measuring_again() {
        let item = |id, bytes, files| Item {
            id,
            group: "temp",
            title: Key::other,
            detail: Key::other,
            paths: vec![],
            bytes,
            files,
            recent: 2,
            needs_admin: false,
            optional: false,
        };
        let mut job = Job { items: vec![item("a", 9000, 30), item("b", 500, 4)], ..Job::default() };
        job.forget("a", Freed { bytes: 8192, files: 29, kept: 1, kept_bytes: 808 });
        // Something written between the look and the cleanup also went.
        job.forget("b", Freed { bytes: 700, files: 5, ..Freed::default() });
        job.forget("c", Freed { bytes: 1, files: 1, ..Freed::default() });
        assert_eq!(job.items.iter().map(|i| (i.bytes, i.files)).collect::<Vec<_>>(), [(808, 1), (0, 0)]);
    }

    #[test]
    fn respects_the_minimum_age() {
        let r = temp_dir("cleaner");
        let d = r.join("Temp");
        std::fs::create_dir_all(d.join("installer")).unwrap();
        std::fs::create_dir_all(d.join("just-created")).unwrap();
        std::fs::write(d.join(r"installer\old.tmp"), vec![1u8; 8192]).unwrap();
        std::fs::write(d.join("new.tmp"), vec![1u8; 8192]).unwrap();
        age(&d.join(r"installer\old.tmp"));
        age(&d.join("installer"));
        let p = place(Rule::OlderThan(24), vec![d.clone()]);
        let f = empty(&p, &AtomicBool::new(true));
        assert_eq!(f.files, 0);
        let f = empty(&p, &AtomicBool::new(false));
        assert_eq!((f.files, f.kept), (1, 0), "{f:?}");
        assert!(d.join("new.tmp").exists() && !d.join("installer").exists());
        assert!(d.join("just-created").exists(), "an open program may be about to use it");
        std::fs::remove_dir_all(r).unwrap();
    }
}
