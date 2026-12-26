//! "What is using my RAM?": the programs, from the largest down, and the parts that belong to no program.

use crate::core::pdh;
use crate::core::procs::{self, Proc};
use crate::core::providers::gpu::GpuLive;
use crate::core::sys::is_windows_process;
use crate::core::sys::standby::STANDBY;
use crate::core::win::{commit, file_info, installed_memory, memory as physical, process_path};
use crate::core::{Ctx, Res};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

/// Process where Windows keeps, squeezed, the memory that programs haven't touched for a while.
const COMPRESSED: &str = "memory compression";

#[derive(Deserialize)]
pub struct Args {
    /// How many programs to list. The others are only added up.
    top: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Program {
    /// Name of the executable; processes with the same name are added up.
    name: String,
    title: Option<String>,
    processes: u32,
    memory: u64,
    /// Part of Windows: it shows up, but shouldn't be closed.
    system: bool,
    #[serde(skip)]
    pid: u32,
}

/// The memory in use, divided. The parts add up to `used`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Parts {
    programs: u64,
    compressed: u64,
    /// What graphics cards borrow from the RAM. `null` when there is no reading: it stays in `rest`.
    graphics: Option<u64>,
    /// Kernel, drivers and the files that the system keeps open. The same rule for `null`.
    windows: Option<u64>,
    /// Libraries and files that programs share, and what Windows doesn't attribute to anybody.
    rest: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    /// What Windows can use, and what is plugged into the motherboard. The hardware keeps the difference.
    total: u64,
    installed: Option<u64>,
    used: u64,
    /// Files and programs that Windows keeps at hand, as "Cached" in Task Manager. Almost all of it is also available.
    cached: Option<u64>,
    committed: Option<u64>,
    commit_limit: Option<u64>,
    parts: Parts,
    programs: Vec<Program>,
    /// Programs left out of the list.
    others: usize,
}

fn group(list: &[Proc]) -> Vec<Program> {
    let mut by: HashMap<String, (Program, u64)> = HashMap::new();
    for p in list.iter().filter(|p| !p.name.eq_ignore_ascii_case(COMPRESSED)) {
        let (a, largest) = by.entry(p.name.to_lowercase()).or_default();
        if a.processes == 0 || p.memory > *largest {
            (a.name, a.pid, *largest) = (p.name.clone(), p.pid, p.memory);
        }
        a.processes += 1;
        a.memory += p.memory;
    }
    let mut out: Vec<Program> = by.into_values().map(|(p, _)| p).collect();
    out.sort_by(|a, b| b.memory.cmp(&a.memory).then_with(|| a.name.cmp(&b.name)));
    out
}

/// Each part is read at its own instant, so none may take more than what is left.
fn divide(used: u64, programs: u64, compressed: u64, graphics: Option<u64>, windows: Option<u64>) -> Parts {
    let mut rest = used;
    let mut take = |v: u64| {
        let v = v.min(rest);
        rest -= v;
        v
    };
    let (programs, compressed) = (take(programs), take(compressed));
    let (graphics, windows) = (graphics.map(&mut take), windows.map(&mut take));
    Parts { programs, compressed, graphics, windows, rest }
}

/// What Windows itself has in the RAM now. The pools count in only with the part that is really there.
const WINDOWS: [&str; 5] = [
    "Pool Nonpaged Bytes",
    "Pool Paged Resident Bytes",
    "System Cache Resident Bytes",
    "System Code Resident Bytes",
    "System Driver Resident Bytes",
];
/// What is ready to be used again, plus what still has to be written to the drive before that.
const CACHED: [&str; 4] = [STANDBY[0], STANDBY[1], STANDBY[2], "Modified Page List Bytes"];

/// What the graphics cards borrow now, the integrated ones included.
fn graphics(cards: &[GpuLive]) -> Option<u64> {
    let mut known = cards.iter().filter_map(|g| g.borrowed).peekable();
    known.peek()?;
    Some(known.sum())
}

/// The name that the program at `path` gives itself, which costs a file: it's read once.
fn title(path: &str, read: impl FnOnce(&str) -> Option<String>) -> Option<String> {
    static KNOWN: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);
    let mut g = KNOWN.lock();
    let known = g.get_or_insert_default().entry(path.to_lowercase());
    known
        .or_insert_with(|| {
            let file = Path::new(path);
            let repeats =
                |t: &str| [file.file_name(), file.file_stem()].iter().flatten().any(|n| n.eq_ignore_ascii_case(t));
            read(path).filter(|t| !t.trim().is_empty() && !repeats(t))
        })
        .clone()
}

pub fn status(ctx: &Arc<Ctx>, a: Args) -> Res<Memory> {
    // Without Administrator the list is the same, and the short version costs less.
    let list = procs::list(false);
    let (total, free) = physical();
    let used = total.saturating_sub(free);
    let mut programs = group(&list);
    let sum = programs.iter().map(|p| p.memory).sum();
    let compressed = list.iter().filter(|p| p.name.eq_ignore_ascii_case(COMPRESSED)).map(|p| p.memory).sum();
    let others = programs.len().saturating_sub(a.top);
    programs.truncate(a.top);
    for p in &mut programs {
        p.system = is_windows_process(&p.name);
        p.title = process_path(p.pid).and_then(|path| title(&path, |f| file_info(f).description));
    }
    let [windows, cached] = pdh::sums("Memory", [&WINDOWS, &CACHED]);
    let parts = divide(used, sum, compressed, graphics(&ctx.hub.latest().gpus), windows);
    let (committed, commit_limit) = commit().unzip();
    let installed = installed_memory().filter(|i| *i >= total);
    Ok(Memory { total, installed, used, cached, committed, commit_limit, parts, programs, others })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(pid: u32, name: &str, memory: u64) -> Proc {
        Proc { pid, name: name.into(), memory, ..Default::default() }
    }

    #[test]
    fn adds_up_the_processes_of_each_program_from_the_largest_down() {
        let list = [
            proc(1, "chrome.exe", 300),
            proc(2, "Chrome.exe", 500),
            proc(3, "game.exe", 700),
            proc(4, "Memory Compression", 9000),
        ];
        let g = group(&list);
        let short: Vec<_> = g.iter().map(|p| (p.name.as_str(), p.processes, p.memory, p.pid)).collect();
        // The title comes from the largest process of the program.
        assert_eq!(short, [("Chrome.exe", 2, 800, 2), ("game.exe", 1, 700, 3)]);
    }

    #[test]
    fn two_programs_with_the_same_file_name_keep_their_own_titles() {
        let read = |p: &str| Some(format!("made at {p}"));
        assert_eq!(title(r"C:\one\launcher.exe", read).as_deref(), Some(r"made at C:\one\launcher.exe"));
        assert_eq!(title(r"C:\two\launcher.exe", read).as_deref(), Some(r"made at C:\two\launcher.exe"));
        // The file is read once.
        assert_eq!(title(r"C:\One\Launcher.exe", |_| None).as_deref(), Some(r"made at C:\one\launcher.exe"));
        // A title that only repeats the name of the file says nothing new.
        assert_eq!(title(r"C:\three\game.exe", |_| Some("Game".into())), None);
        assert_eq!(title(r"C:\four\game.exe", |_| Some("GAME.exe".into())), None);
        assert_eq!(title(r"C:\five\game.exe", |_| Some(" ".into())), None);
    }

    #[test]
    fn the_parts_always_add_up_to_what_is_in_use() {
        let sum = |p: Parts| p.programs + p.compressed + p.graphics.unwrap_or(0) + p.windows.unwrap_or(0) + p.rest;
        let p = divide(1000, 600, 100, Some(80), Some(50));
        assert_eq!(p, Parts { programs: 600, compressed: 100, graphics: Some(80), windows: Some(50), rest: 170 });
        for (programs, compressed, graphics, windows) in
            [(1200, 100, Some(10), Some(50)), (600, 700, None, None), (600, 300, Some(90), Some(900))]
        {
            assert_eq!(sum(divide(1000, programs, compressed, graphics, windows)), 1000);
        }
        // Without an answer from Windows, no part is made up.
        let p = divide(1000, 600, 100, None, None);
        assert_eq!((p.graphics, p.windows, p.rest), (None, None, 300));
    }

    /// On a notebook with two cards, the windows live in what the integrated one borrows.
    #[test]
    fn every_card_that_borrows_memory_counts() {
        let card = |integrated, borrowed| GpuLive { integrated, borrowed, ..GpuLive::for_test() };
        assert_eq!(graphics(&[card(false, Some(256)), card(true, Some(2048))]), Some(2304));
        // The dedicated one is asleep.
        assert_eq!(graphics(&[card(false, None), card(true, Some(2048))]), Some(2048));
        assert_eq!(graphics(&[card(false, None)]), None);
    }

    #[test]
    fn reads_this_pc() {
        let ctx = Ctx::new(crate::core::paths::Paths::at(crate::core::paths::temp_dir("activity-memory")));
        let m = status(&ctx, Args { top: 2 }).unwrap();
        assert!(m.total > 0 && m.used <= m.total);
        assert!(m.programs.len() <= 2);
        assert!(m.parts.windows != Some(0) && m.cached != Some(0));
        assert!(m.cached.is_none_or(|c| c < m.total));
        assert!(m.installed.is_none_or(|i| i >= m.total));
        assert!(m.committed <= m.commit_limit);
        assert!(m.programs.iter().all(|p| p.processes > 0));
    }

    #[test]
    #[ignore = "prints the numbers of this PC"]
    fn what_the_list_costs() {
        use crate::core::heap::cost;
        let ctx = Ctx::new(crate::core::paths::Paths::at(crate::core::paths::temp_dir("activity-cost")));
        cost("programs using the memory", || drop(status(&ctx, Args { top: 5 })));
        cost("  processes", || drop(procs::list(false)));
        cost("  counters", || _ = pdh::sums("Memory", [&WINDOWS, &CACHED]));
    }
}
