//! RAM test: writes and checks bit patterns in several threads, while watching for the hardware errors that Windows
//! records (WHEA) in the same period.

mod patterns;

use crate::core::fmt::num;
use crate::core::heavy::Heavy;
use crate::core::hwwatch::{HwEvent, HwWatch};
use crate::core::load::full_speed;
use crate::core::outcome::{span, End, Outcome};
use crate::core::win::{memory, now_ms};
use crate::core::worker::{Status, Worker};
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Key, Text};
use parking_lot::Mutex;
use patterns::{Pattern, PATTERNS};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThread, SetProcessWorkingSetSize, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};

const MB: u64 = 1 << 20;
const CHUNK: usize = 32 << 20;
/// Memory always left free for Windows and the other programs.
const RESERVE: u64 = 768 * MB;
const MAX_FAULTS: usize = 100;

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct StartArgs {
    /// Percentage of the free memory to test.
    percent: u32,
    /// Complete passes; `0` = until the person stops it.
    passes: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fault {
    ts: u64,
    test: Key,
    /// Position inside the tested area, in bytes. The physical address isn't visible to ordinary programs.
    offset: u64,
    expected: String,
    found: String,
    bits: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// Reserving memory.
    starting: bool,
    elapsed: f64,
    bytes: u64,
    /// The memory was locked in RAM, with no risk of going to the page file.
    locked: bool,
    threads: usize,
    pass: u32,
    passes: u32,
    /// Index of the current test in `tests`.
    test: usize,
    tests: Vec<Key>,
    /// Progress of the current pass, from 0 to 1.
    progress: f64,
    /// Bytes written and checked so far.
    processed: u64,
    rate: f64,
    errors: u64,
    faults: Vec<Fault>,
    events: Vec<HwEvent>,
    end: Option<End>,
}

static W: LazyLock<Worker<State>> = LazyLock::new(Default::default);

#[derive(Serialize)]
pub struct Room {
    total: u64,
    free: u64,
    /// The most that the test accepts using now.
    usable: u64,
}

/// How much can be tested now.
pub fn room(_: &Arc<Ctx>, _: ()) -> Res<Room> {
    let (total, free) = memory();
    Ok(Room { total, free, usable: free.saturating_sub(RESERVE) })
}

/// Blocks of physical memory reserved for the test.
struct Region {
    chunks: Vec<*mut u64>,
    locked: bool,
}

// SAFETY: each block is used by one thread at a time, coordinated by an atomic index.
unsafe impl Send for Region {}
unsafe impl Sync for Region {}

impl Region {
    fn reserve(bytes: u64, cancelled: impl Fn() -> bool) -> Res<Self> {
        let n = (bytes / CHUNK as u64).max(1) as usize;
        let total = n * CHUNK;
        let mut r = Self { chunks: Vec::with_capacity(n), locked: true };
        unsafe {
            // Without increasing the working set, Windows refuses to lock more than a few KB in RAM.
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), total + (96 << 20), total + (512 << 20));
            for _ in 0..n {
                if cancelled() {
                    break;
                }
                let p = VirtualAlloc(None, CHUNK, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
                if p.is_null() {
                    break;
                }
                r.locked &= VirtualLock(p, CHUNK).is_ok();
                r.chunks.push(p as *mut u64);
            }
        }
        if r.chunks.is_empty() {
            return Err(ApiError::new(msg::ramtest_no_memory()));
        }
        Ok(r)
    }

    fn bytes(&self) -> u64 {
        (self.chunks.len() * CHUNK) as u64
    }
}

impl Drop for Region {
    fn drop(&mut self) {
        unsafe {
            for p in &self.chunks {
                let _ = VirtualFree(*p as *mut _, 0, MEM_RELEASE);
            }
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }
}

struct Shared {
    region: Region,
    processed: AtomicU64,
    errors: AtomicU64,
    faults: Mutex<Vec<Fault>>,
    stop: AtomicBool,
}

/// Runs one step of a pattern on all the blocks, split between the threads.
fn sweep(s: &Arc<Shared>, threads: usize, pattern: Pattern, step: usize, pass: u32) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                unsafe {
                    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                }
                full_speed();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&p) = s.region.chunks.get(i) else { break };
                    if s.stop.load(Ordering::Relaxed) {
                        break;
                    }
                    // SAFETY: the atomic index hands each block to a single thread per step.
                    let words = unsafe { std::slice::from_raw_parts_mut(p, CHUNK / 8) };
                    let base = (i * CHUNK) as u64;
                    let bytes = pattern.step(step, words, base, pass, &mut |at, expected, found| {
                        s.errors.fetch_add(1, Ordering::Relaxed);
                        let mut f = s.faults.lock();
                        if f.len() < MAX_FAULTS {
                            f.push(Fault {
                                ts: now_ms(),
                                test: pattern.name(),
                                offset: base + at as u64 * 8,
                                expected: format!("{expected:016X}"),
                                found: format!("{found:016X}"),
                                bits: (expected ^ found).count_ones(),
                            });
                        }
                    });
                    s.processed.fetch_add(bytes, Ordering::Relaxed);
                }
            });
        }
    });
}

pub fn start(_: &Arc<Ctx>, a: StartArgs) -> Res<()> {
    let (_, free) = memory();
    let want = free / 100 * a.percent.clamp(5, 95) as u64;
    let bytes = want.min(free.saturating_sub(RESERVE));
    if bytes < 128 * MB {
        return Err(ApiError::new(msg::ramtest_little_memory()));
    }
    let heavy = Heavy::begin(msg::heavy_ramtest())?;
    let first = State {
        starting: true,
        passes: a.passes,
        tests: PATTERNS.iter().map(|p| p.name()).collect(),
        ..Default::default()
    };
    W.start("ramtest", first, move |w| {
        let _heavy = heavy;
        let end = run(w, bytes, a.passes)
            .unwrap_or_else(|e| End::new(Outcome::Failed, msg::ramtest_not_started(), e.message));
        w.update(|s| {
            s.starting = false;
            s.end = Some(end);
        });
    })
}

pub fn status(_: &Arc<Ctx>, _: ()) -> Res<Status<State>> {
    Ok(W.status())
}

pub fn stop(_: &Arc<Ctx>, _: ()) -> Res<()> {
    W.stop();
    Ok(())
}

pub fn shutdown() {
    W.stop_and_wait(Duration::from_secs(5));
}

fn run(w: &'static Worker<State>, bytes: u64, passes: u32) -> Res<End> {
    let region = Region::reserve(bytes, || w.cancelled())?;
    let bytes = region.bytes();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16);
    w.update(|s| {
        s.starting = false;
        s.bytes = bytes;
        s.locked = region.locked;
        s.threads = threads;
    });
    let shared = Arc::new(Shared {
        region,
        processed: AtomicU64::new(0),
        errors: AtomicU64::new(0),
        faults: Mutex::default(),
        stop: AtomicBool::new(false),
    });
    let per_pass: u64 = PATTERNS.iter().map(|p| p.cost() * bytes).sum();
    let start = Instant::now();
    // The steps run in a thread of their own, so that the monitoring never stalls waiting.
    let worker = {
        let s = shared.clone();
        std::thread::Builder::new().name("ramtest-passadas".into()).spawn(move || {
            for pass in 1.. {
                for (i, p) in PATTERNS.iter().enumerate() {
                    w.update(|x| (x.pass, x.test) = (pass, i));
                    for step in 0..p.steps() {
                        sweep(&s, threads, *p, step, pass);
                        if s.stop.load(Ordering::Relaxed) {
                            return;
                        }
                    }
                }
                if pass == passes {
                    return;
                }
            }
        })?
    };
    let mut watch = HwWatch::default();
    let mut last = (Instant::now(), 0u64);
    while !worker.is_finished() {
        if !w.sleep(Duration::from_millis(250)) {
            shared.stop.store(true, Ordering::Relaxed);
        }
        let done = shared.processed.load(Ordering::Relaxed);
        let events = watch.poll().to_vec();
        let dt = last.0.elapsed().as_secs_f64();
        w.update(|s| {
            s.elapsed = start.elapsed().as_secs_f64();
            s.processed = done;
            s.progress = ((done as f64 / per_pass as f64) - (s.pass.max(1) - 1) as f64).clamp(0.0, 1.0);
            if dt >= 1.0 {
                s.rate = (done - last.1) as f64 / dt;
            }
            s.errors = shared.errors.load(Ordering::Relaxed);
            s.faults = shared.faults.lock().clone();
            s.events = events;
        });
        if dt >= 1.0 {
            last = (Instant::now(), done);
        }
    }
    let _ = worker.join();
    let events = watch.refresh().to_vec();
    let errors = shared.errors.load(Ordering::Relaxed);
    let elapsed = start.elapsed().as_secs_f64();
    let passed = w.update(|s| {
        s.events = events.clone();
        s.errors = errors;
        s.elapsed = elapsed;
        s.faults = shared.faults.lock().clone();
        s.pass
    });
    let tested = msg::ramtest_tested(num(bytes as f64 / (1u64 << 30) as f64, 1), span(elapsed));
    Ok(if errors > 0 {
        End::new(
            Outcome::Failed,
            msg::ramtest_errors(errors),
            match events.first() {
                Some(e) => Text::join(&[msg::ramtest_failed(), msg::ramtest_whea_too(e.text)], " "),
                None => msg::ramtest_failed(),
            },
        )
    } else if let Some(e) = events.first() {
        End::new(Outcome::Failed, msg::ramtest_whea(), msg::ramtest_whea_text(e.text))
    } else if w.cancelled() {
        End::new(Outcome::Stopped, msg::test_stopped(), msg::ramtest_stopped(tested))
    } else {
        End::new(Outcome::Passed, msg::ramtest_passed(), msg::ramtest_passes(tested, passed))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_flipped_bit() {
        // Same alignment as a real block.
        let mut raw = vec![0u64; 4098];
        let skip = raw.as_ptr().align_offset(16);
        let v = &mut raw[skip..skip + 4096];
        for p in PATTERNS {
            for bad in [false, true] {
                let mut faults = vec![];
                for step in 0..p.steps() {
                    p.step(step, v, 0x4000, 3, &mut |at, e, f| faults.push((at, e ^ f)));
                    // After the write, a bit changes by itself in the RAM.
                    if bad && step == 0 {
                        v[1234] ^= 1 << 17;
                    }
                }
                if bad {
                    assert!(!faults.is_empty(), "{} didn't find the error", p.name());
                    assert!(faults.iter().all(|f| f.1 == 1 << 17), "{}: {faults:?}", p.name());
                } else {
                    assert!(faults.is_empty(), "{}: {faults:?}", p.name());
                }
            }
        }
    }

    #[test]
    #[ignore = "measures speed"]
    fn speed_of_each_pattern() {
        let r = Region::reserve(256 << 20, || false).unwrap();
        for p in PATTERNS {
            for step in 0..p.steps() {
                let t = Instant::now();
                let mut n = 0;
                for c in &r.chunks {
                    let v = unsafe { std::slice::from_raw_parts_mut(*c, CHUNK / 8) };
                    n += p.step(step, v, 0, 1, &mut |_, _, _| ());
                }
                println!("{:<18} {step} {:.1} GB/s", p.name(), n as f64 / t.elapsed().as_secs_f64() / 1e9);
            }
        }
    }

    #[test]
    fn complete_pass_without_errors() {
        let _g = crate::core::heavy::TEST.lock();
        let heavy = Heavy::begin("teste").unwrap();
        W.start("ramtest-t", State::default(), move |w| {
            let _heavy = heavy;
            let end = run(w, 128 << 20, 1).unwrap();
            w.update(|s| s.end = Some(end));
        })
        .unwrap();
        let t = Instant::now();
        while W.is_running() && t.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let s = W.get();
        assert_eq!(s.end.as_ref().unwrap().outcome, Outcome::Passed, "{s:?}");
        assert_eq!(s.errors, 0);
        assert_eq!(s.bytes, 128 << 20);
        let expected: u64 = PATTERNS.iter().map(|p| p.cost() * s.bytes).sum();
        assert_eq!(s.processed, expected);
    }
}
