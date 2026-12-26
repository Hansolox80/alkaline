//! Counts the memory that a piece of code asks for, and what the whole program holds. Only in the tests, so that what runs
//! every second stays light.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

struct Counting;

static HELD: AtomicI64 = AtomicI64::new(0);

thread_local! {
    static ASKED: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

fn note(size: usize) {
    let _ = ASKED.try_with(|a| a.set((a.get().0 + 1, a.get().1 + size as u64)));
    HELD.fetch_add(size as i64, Ordering::Relaxed);
}

/// Bytes that every thread asked for and nobody gave back yet.
pub fn held() -> i64 {
    HELD.load(Ordering::Relaxed)
}

// SAFETY: only counts, and hands everything over to the allocator of the system.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note(l.size());
        System.alloc(l)
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        note(l.size());
        System.alloc_zeroed(l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        note(size);
        HELD.fetch_sub(l.size() as i64, Ordering::Relaxed);
        System.realloc(p, l, size)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        HELD.fetch_sub(l.size() as i64, Ordering::Relaxed);
        System.dealloc(p, l)
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// How many times `f` asked for memory on this thread, and how many bytes.
pub fn asked(f: impl FnOnce()) -> (u64, u64) {
    let before = ASKED.get();
    f();
    let after = ASKED.get();
    (after.0 - before.0, after.1 - before.1)
}

/// Prints the average time and memory of `f`, to compare versions and sources on the same PC. The tests that use it are run
/// by hand: `cargo test --lib -- --ignored --nocapture --test-threads=1 cost`.
pub fn cost(name: &str, mut f: impl FnMut()) {
    const TIMES: u32 = 30;
    let (mut calls, mut bytes, mut spent) = (0, 0, Duration::ZERO);
    for i in 0..TIMES + 5 {
        std::thread::sleep(Duration::from_millis(100));
        let t = Instant::now();
        let (c, b) = asked(&mut f);
        // The first ones prepare what the others use again.
        if i >= 5 {
            (calls, bytes, spent) = (calls + c, bytes + b, spent + t.elapsed());
        }
    }
    let n = TIMES as u64;
    println!("{name}: {} us, {} requests, {} bytes", (spent / TIMES).as_micros(), calls / n, bytes / n);
}

#[test]
fn counts_what_was_asked_for() {
    assert_eq!(asked(|| ()), (0, 0));
    assert_eq!(asked(|| drop(vec![0u8; 100])), (1, 100));
}
