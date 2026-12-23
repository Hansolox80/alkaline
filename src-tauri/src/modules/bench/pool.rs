//! Conjunto fixo de threads para laços paralelos curtos, sem o custo de criar threads a cada etapa.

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

// SAFETY: `task` só é escrito com todas as threads paradas (pending == 0) e lido depois de `epoch` mudar.
unsafe impl Send for Inner {}
unsafe impl Sync for Inner {}

pub struct Pool {
    inner: Arc<Inner>,
    threads: Vec<JoinHandle<()>>,
}

impl Pool {
    /// `n` threads de trabalho, contando a que cria o conjunto e chama `run`. Quando há uma por processador, cada
    /// uma fica presa ao seu.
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

    /// Executa `f(índice da thread)` em todas as threads e espera terminar.
    pub fn run(&self, f: &Task) {
        let s = &*self.inner;
        // SAFETY: `run` só retorna depois que nenhuma thread usa mais a referência.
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
            panic!("uma thread do benchmark falhou");
        }
    }

    /// Divide `0..len` em pedaços de `grain` e distribui entre as threads.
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
            // Espera curta ativa: as etapas da simulação se sucedem em microssegundos.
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
            // SAFETY: ver `run`.
            let f = unsafe { &*(*self.task.get()).expect("tarefa definida") };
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

/// Fatia compartilhada em que cada thread escreve em posições diferentes.
pub struct Slots<T>(*mut T, usize);

unsafe impl<T: Send> Send for Slots<T> {}
unsafe impl<T: Send> Sync for Slots<T> {}

impl<T: Copy> Slots<T> {
    pub fn new(v: &mut [T]) -> Self {
        Self(v.as_mut_ptr(), v.len())
    }
    /// # Safety
    /// Duas threads não podem escrever na mesma posição ao mesmo tempo, nem outra lê-la.
    #[inline(always)]
    pub unsafe fn set(&self, i: usize, v: T) {
        debug_assert!(i < self.1);
        *self.0.add(i) = v;
    }
    /// # Safety
    /// Nenhuma outra thread pode escrever nesta posição ao mesmo tempo.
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
    fn soma_em_paralelo_muitas_vezes() {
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
    fn panico_em_uma_thread_nao_trava() {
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
