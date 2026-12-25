//! "What is using my RAM?": the programs, from the largest down, and the parts that belong to no program.

use crate::core::procs::{self, Proc};
use crate::core::sys::is_windows_process;
use crate::core::win::{commit, file_info, memory as physical, process_path};
use crate::core::{Ctx, Res};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use windows::Win32::System::ProcessStatus::{K32GetPerformanceInfo, PERFORMANCE_INFORMATION};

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
    /// Kernel and drivers. `null` when Windows doesn't answer: it stays in `rest`.
    kernel: Option<u64>,
    /// What programs share, and what Windows doesn't attribute to anybody.
    rest: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    total: u64,
    used: u64,
    committed: Option<u64>,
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
fn divide(used: u64, programs: u64, compressed: u64, kernel: Option<u64>) -> Parts {
    let programs = programs.min(used);
    let compressed = compressed.min(used - programs);
    let left = used - programs - compressed;
    let kernel = kernel.map(|k| k.min(left));
    Parts { programs, compressed, kernel, rest: left - kernel.unwrap_or(0) }
}

/// Memory of the kernel that can't leave the RAM. The other half of it, which can, isn't reported apart.
fn kernel() -> Option<u64> {
    let size = std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32;
    let mut p = PERFORMANCE_INFORMATION { cb: size, ..Default::default() };
    let ok = unsafe { K32GetPerformanceInfo(&mut p, size) }.as_bool();
    (ok && p.KernelNonpaged > 0).then_some(p.KernelNonpaged as u64 * p.PageSize as u64)
}

/// The name that each program gives itself, which costs a file: it's read once.
static TITLES: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

fn title(p: &Program) -> Option<String> {
    let mut g = TITLES.lock();
    let known = g.get_or_insert_default();
    let read = || {
        let t = file_info(&process_path(p.pid)?).description?;
        let own = p.name.trim_end_matches(".exe");
        (!t.trim().is_empty() && !t.eq_ignore_ascii_case(own) && !t.eq_ignore_ascii_case(&p.name)).then_some(t)
    };
    known.entry(p.name.to_lowercase()).or_insert_with(read).clone()
}

pub fn status(_: &Arc<Ctx>, a: Args) -> Res<Memory> {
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
        p.title = title(p);
    }
    let parts = divide(used, sum, compressed, kernel());
    Ok(Memory { total, used, committed: commit().map(|c| c.0), parts, programs, others })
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
    fn the_parts_always_add_up_to_what_is_in_use() {
        let sum = |p: Parts| p.programs + p.compressed + p.kernel.unwrap_or(0) + p.rest;
        let p = divide(1000, 600, 100, Some(50));
        assert_eq!(p, Parts { programs: 600, compressed: 100, kernel: Some(50), rest: 250 });
        for (programs, compressed, kernel) in [(1200, 100, Some(50)), (600, 700, None), (600, 300, Some(900))] {
            assert_eq!(sum(divide(1000, programs, compressed, kernel)), 1000);
        }
        // Without an answer from Windows, no part is made up.
        assert_eq!(divide(1000, 600, 100, None).kernel, None);
    }

    #[test]
    fn reads_this_pc() {
        let ctx = Ctx::new(crate::core::paths::Paths::at(crate::core::paths::temp_dir("activity-memory")));
        let m = status(&ctx, Args { top: 2 }).unwrap();
        assert!(m.total > 0 && m.used <= m.total);
        assert!(m.programs.len() <= 2);
        assert!(m.programs.iter().all(|p| p.processes > 0));
    }
}
