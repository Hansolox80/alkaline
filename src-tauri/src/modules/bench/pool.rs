//! Fixed set of threads for short parallel loops, without the cost of creating threads at each step.

use crate::core::load::{full_speed, pin};
use crate::core::win::processors;
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

type Task<'a> = dyn Fn(usize) + Sync + 'a;

struct Inner {
    task: UnsafeCell<Option<*const Task<'static>>>,
    epoch: AtomicU64,
    pending: AtomicUsize,
    failed: AtomicBool,
    stop: AtomicBool,
    gate: Mutex<()>,
    wake: Condvar,
}

// SAFETY: `task` is only written with every thread stopped (pending == 0) and read after `epoch` changes.
unsafe impl Send for Inner {}
unsafe impl Sync for Inner {}

pub struct Pool {
    inner: Arc<Inner>,
    threads: Vec<JoinHandle<()>>,
}

impl Pool {
    /// `n` worker threads, counting the one that creates the set and calls `run`. When there is one per processor, each
    /// one is pinned to its own.
    pub fn new(n: usize) -> Self {
        let cpus = processors();
        let n = n.clamp(1, cpus.len().max(1));
        let inner = Arc::new(Inner {
            task: UnsafeCell::new(None),
            epoch: AtomicU64::new(0),
            pending: AtomicUsize::new(0),
            failed: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            gate: Mutex::new(()),
            wake: Condvar::new(),
        });
        let all = n == cpus.len();
        let threads = (1..n)
            .filter_map(|i| {
                let s = inner.clone();
                let cpu = cpus[i];
                std::thread::Builder::new()
                    .name(format!("bench-{i}"))
                    .spawn(move || {
                        if all {
                            pin(cpu.0, cpu.1);
                        } else {
                            full_speed();
                        }
                        s.work(i);
                    })
                    .ok()
            })
            .collect();
        if all {
            pin(cpus[0].0, cpus[0].1);
        } else {
            full_speed();
        }
        Self { inner, threads }
    }

    pub fn len(&self) -> usize {
        self.threads.len() + 1
    }

    /// Runs `f(thread index)` on every thread and waits until they finish.
    pub fn run(&self, f: &Task) {
        let s = &*self.inner;
        // SAFETY: `run` only returns after no thread uses the reference anymore.
        let f: *const Task<'static> = unsafe { std::mem::transmute(f as *const Task) };
        unsafe { *s.task.get() = Some(f) };
        s.pending.store(self.threads.len(), Release);
        {
            let _g = s.gate.lock().unwrap();
            s.epoch.fetch_add(1, Release);
            s.wake.notify_all();
        }
        let mine = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe { (*f)(0) }));
        let mut spins = 0u32;
        while s.pending.load(Acquire) > 0 {
            spins += 1;
            if spins < 2000 {
                std::hint::spin_loop();
            } else {
                std::thread::yield_now();
            }
        }
        if mine.is_err() || s.failed.swap(false, Relaxed) {
            panic!("a benchmark thread failed");
        }
    }

    /// Splits `0..len` into pieces of `grain` and hands them out between the threads.
    pub fn each(&self, len: usize, grain: usize, f: impl Fn(std::ops::Range<usize>) + Sync) {
        let next = AtomicUsize::new(0);
        self.run(&|_| loop {
            let a = next.fetch_add(grain, Relaxed);
            if a >= len {
                break;
            }
            f(a..(a + grain).min(len));
        });
    }
}

impl Inner {
    fn work(&self, index: usize) {
        let mut seen = 0;
        loop {
            // Short active wait: the steps of the simulation follow each other within microseconds.
            let mut spins = 0u32;
            while self.epoch.load(Acquire) == seen {
                spins += 1;
                if spins < 4000 {
                    std::hint::spin_loop();
                    continue;
                }
                let mut g = self.gate.lock().unwrap();
                while self.epoch.load(Acquire) == seen {
                    g = self.wake.wait(g).unwrap();
                }
            }
            seen += 1;
            if self.stop.load(Acquire) {
                return;
            }
            // SAFETY: see `run`.
            let f = unsafe { &*(*self.task.get()).expect("task defined") };
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(index))).is_err() {
                self.failed.store(true, Relaxed);
            }
            self.pending.fetch_sub(1, Release);
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.inner.stop.store(true, Release);
        {
            let _g = self.inner.gate.lock().unwrap();
            self.inner.epoch.fetch_add(1, Release);
            self.inner.wake.notify_all();
        }
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

/// Shared slice in which each thread writes to different positions.
pub struct Slots<T>(*mut T, usize);

unsafe impl<T: Send> Send for Slots<T> {}
unsafe impl<T: Send> Sync for Slots<T> {}

impl<T: Copy> Slots<T> {
    pub fn new(v: &mut [T]) -> Self {
        Self(v.as_mut_ptr(), v.len())
    }
    /// # Safety
    ///
    /// Two threads can't write to the same position at the same time, nor can another one read it.
    #[inline(always)]
    pub unsafe fn set(&self, i: usize, v: T) {
        debug_assert!(i < self.1);
        *self.0.add(i) = v;
    }
    /// # Safety
    ///
    /// No other thread may write to this position at the same time.
    #[inline(always)]
    pub unsafe fn get(&self, i: usize) -> T {
        debug_assert!(i < self.1);
        *self.0.add(i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_up_in_parallel_many_times() {
        let p = Pool::new(3);
        assert_eq!(p.len(), 3);
        for round in 1..200usize {
            let total = AtomicUsize::new(0);
            p.each(1000, 7, |r| {
                total.fetch_add(r.sum::<usize>() * round, Relaxed);
            });
            assert_eq!(total.into_inner(), 499_500 * round);
        }
    }

    #[test]
    fn a_panic_in_one_thread_does_not_hang() {
        let p = Pool::new(2);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| p.run(&|i| assert_ne!(i, 1))));
        assert!(r.is_err());
        let n = AtomicUsize::new(0);
        p.run(&|_| {
            n.fetch_add(1, Relaxed);
        });
        assert_eq!(n.into_inner(), 2);
    }
}
