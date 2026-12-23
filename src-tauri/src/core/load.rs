//! CPU load with result checking. Each block of math is deterministic: if the result differs from the expected one, the
//! processor got a calculation wrong, which is a sign of instability.

use super::win::processors;
use super::{ApiError, Res};
use crate::i18n::Key;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::arch::x86_64::*;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use windows::Win32::System::SystemInformation::GROUP_AFFINITY;
use windows::Win32::System::Threading::*;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Alternates AVX2, integers and memory: the closest to real heavy use.
    #[default]
    Mixed,
    /// AVX2 with FMA in the L1 cache: the highest power draw and temperature.
    Avx,
    /// SSE2 floating point, present in every 64-bit CPU.
    Float,
    Integer,
}

const LEN: usize = 2048;

/// 16 KB: fits in the L1 data cache of every supported CPU.
#[repr(align(64))]
struct Buf([f64; LEN]);

/// Memory covered by each thread in the mixed load: larger than the typical L2, to exercise L3 and the memory
/// controller.
const MEM: usize = 4 << 20;

const PASSES: u32 = 6_000;
const INT_ROUNDS: u32 = 1_500_000;
const R: f64 = 3.987;

// Correct results of each block. IEEE 754 and integer arithmetic guarantee the same bits on any CPU.
const EXPECT_AVX: u64 = 0x4DA2_E7BB_9221_EFCF;
const EXPECT_SSE: u64 = 0x54CB_0D8D_02E5_1F49;
const EXPECT_INT: u64 = 0x6131_D953_4B4B_9505;
const EXPECT_MEM: u64 = 0xA661_4A92_AB34_3730;

fn splitmix(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Values between 0.05 and 0.95: the range in which the logistic map is chaotic and never overflows.
fn seed(b: &mut Buf) {
    let mut s = 0x0A1C_A11E;
    for v in &mut b.0 {
        *v = 0.05 + 0.9 * ((splitmix(&mut s) >> 11) as f64 / (1u64 << 53) as f64);
    }
}

fn digest(b: &Buf) -> u64 {
    b.0.iter().fold(0, |h, v| (h ^ v.to_bits()).rotate_left(7).wrapping_mul(0x9E37_79B9_7F4A_7C15))
}

/// Logistic map x ← r·(x − x²). Because it is chaotic, any wrong bit spreads and shows up in the final digest.
#[target_feature(enable = "avx2,fma")]
unsafe fn logistic_avx(b: &mut Buf) {
    let r = _mm256_set1_pd(R);
    for _ in 0..PASSES {
        let mut p = b.0.as_mut_ptr();
        let end = p.add(LEN);
        while p < end {
            let mut v = [_mm256_setzero_pd(); 8];
            for (i, x) in v.iter_mut().enumerate() {
                *x = _mm256_load_pd(p.add(i * 4));
            }
            for _ in 0..2 {
                for x in &mut v {
                    *x = _mm256_mul_pd(r, _mm256_fnmadd_pd(*x, *x, *x));
                }
            }
            for (i, x) in v.iter().enumerate() {
                _mm256_store_pd(p.add(i * 4), *x);
            }
            p = p.add(32);
        }
    }
}

unsafe fn logistic_sse(b: &mut Buf) {
    let r = _mm_set1_pd(R);
    for _ in 0..PASSES / 2 {
        let mut p = b.0.as_mut_ptr();
        let end = p.add(LEN);
        while p < end {
            let mut v = [_mm_setzero_pd(); 8];
            for (i, x) in v.iter_mut().enumerate() {
                *x = _mm_load_pd(p.add(i * 2));
            }
            for _ in 0..2 {
                for x in &mut v {
                    *x = _mm_mul_pd(r, _mm_sub_pd(*x, _mm_mul_pd(*x, *x)));
                }
            }
            for (i, x) in v.iter().enumerate() {
                _mm_store_pd(p.add(i * 2), *x);
            }
            p = p.add(16);
        }
    }
}

fn integer() -> u64 {
    let mut s: [u64; 6] = std::array::from_fn(|i| 0x1234_5678_9ABC_DEF0 ^ (i as u64) << 40);
    for n in 0..INT_ROUNDS as u64 {
        for (i, x) in s.iter_mut().enumerate() {
            *x = (*x ^ (*x >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9).rotate_left(23).wrapping_add(n ^ i as u64);
        }
    }
    // Keeps the compiler from simplifying the loop.
    std::hint::black_box(s).iter().fold(0, |h, v| h.rotate_left(11) ^ v)
}

fn memory(m: &mut [u64]) -> u64 {
    let mut s = 0x00C0_FFEE;
    for v in m.iter_mut() {
        *v = splitmix(&mut s);
    }
    std::hint::black_box(&mut *m);
    m.iter().fold(0, |h, v| h.rotate_left(1) ^ v)
}

pub fn has_avx2() -> bool {
    is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma")
}

struct Worker {
    buf: Box<Buf>,
    mem: Vec<u64>,
    avx: bool,
    turn: u32,
}

impl Worker {
    fn new(kind: Kind) -> Self {
        Self {
            buf: Box::new(Buf([0.0; LEN])),
            mem: if kind == Kind::Mixed { vec![0; MEM / 8] } else { vec![] },
            avx: has_avx2(),
            turn: 0,
        }
    }

    /// Runs one block (a few milliseconds) and tells whether the result is right.
    fn block(&mut self, kind: Kind) -> bool {
        self.turn += 1;
        let kind = match (kind, self.turn % 8) {
            (Kind::Mixed, 3) => return memory(&mut self.mem) == EXPECT_MEM,
            (Kind::Mixed, 5 | 7) => Kind::Integer,
            (Kind::Mixed, _) => Kind::Avx,
            (k, _) => k,
        };
        match kind {
            Kind::Integer => integer() == EXPECT_INT,
            Kind::Avx if self.avx => {
                seed(&mut self.buf);
                unsafe { logistic_avx(&mut self.buf) };
                digest(&self.buf) == EXPECT_AVX
            }
            _ => {
                seed(&mut self.buf);
                unsafe { logistic_sse(&mut self.buf) };
                digest(&self.buf) == EXPECT_SSE
            }
        }
    }
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    blocks: AtomicU64,
    errors: AtomicU64,
    /// Logical processors that got a calculation wrong.
    bad: Mutex<Vec<u32>>,
}

/// Load in progress. When it goes out of scope, it stops and waits for every thread.
pub struct Load {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Load {
    /// `threads` limits how many logical processors work; `0` uses them all.
    pub fn start(kind: Kind, threads: usize) -> Res<Self> {
        let cpus = processors();
        let n = if threads == 0 { cpus.len() } else { threads.min(cpus.len()) };
        let mut l = Self { shared: Arc::default(), threads: vec![] };
        for (i, (group, bit)) in spread(&cpus, n).into_iter().enumerate() {
            let s = l.shared.clone();
            let t = std::thread::Builder::new()
                .name(format!("carga-{i}"))
                .spawn(move || {
                    pin(group, bit);
                    let mut w = Worker::new(kind);
                    while !s.stop.load(Ordering::Relaxed) {
                        let ok = w.block(kind);
                        s.blocks.fetch_add(1, Ordering::Relaxed);
                        if !ok {
                            s.errors.fetch_add(1, Ordering::Relaxed);
                            let cpu = group as u32 * 64 + bit as u32;
                            let mut b = s.bad.lock();
                            if !b.contains(&cpu) {
                                b.push(cpu);
                            }
                        }
                    }
                })
                .map_err(|e| ApiError::from(e).context(Key::load_failed))?;
            l.threads.push(t);
        }
        Ok(l)
    }

    pub fn threads(&self) -> usize {
        self.threads.len()
    }
    pub fn blocks(&self) -> u64 {
        self.shared.blocks.load(Ordering::Relaxed)
    }
    pub fn errors(&self) -> u64 {
        self.shared.errors.load(Ordering::Relaxed)
    }
    pub fn bad_cpus(&self) -> Vec<u32> {
        let mut b = self.shared.bad.lock().clone();
        b.sort_unstable();
        b
    }
}

impl Drop for Load {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

/// With fewer threads than processors, uses one per physical core first (SMT siblings are neighbors).
fn spread(cpus: &[(u16, u8)], n: usize) -> Vec<(u16, u8)> {
    if n >= cpus.len() {
        return cpus.to_vec();
    }
    let mut v: Vec<_> = cpus.iter().step_by(2).chain(cpus.iter().skip(1).step_by(2)).copied().collect();
    v.truncate(n);
    v
}

/// Pins the thread to a processor, with low priority so that Windows keeps responding, and asks the scheduler not to
/// treat it as an efficiency task.
pub fn pin(group: u16, bit: u8) {
    let g = GROUP_AFFINITY { Mask: 1 << bit, Group: group, ..Default::default() };
    unsafe {
        let t = GetCurrentThread();
        let _ = SetThreadGroupAffinity(t, &g, None);
        let _ = SetThreadPriority(t, THREAD_PRIORITY_BELOW_NORMAL);
    }
    full_speed();
}

/// Refuses EcoQoS, which lowers the clock of background threads.
pub fn full_speed() {
    let q = THREAD_POWER_THROTTLING_STATE {
        Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    unsafe {
        let _ = SetThreadInformation(
            GetCurrentThread(),
            ThreadPowerThrottling,
            &q as *const _ as *const _,
            std::mem::size_of_val(&q) as u32,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_results() {
        let mut b = Box::new(Buf([0.0; LEN]));
        seed(&mut b);
        unsafe { logistic_sse(&mut b) };
        assert_eq!(digest(&b), EXPECT_SSE, "sse {:#x}", digest(&b));
        assert!(b.0.iter().all(|v| (0.0..=1.0).contains(v)));
        // The chaos has to stay alive: repeated values would mean it fell into a short cycle.
        let mut distinct: Vec<u64> = b.0.iter().map(|v| v.to_bits()).collect();
        distinct.sort_unstable();
        distinct.dedup();
        assert!(distinct.len() > LEN - 8, "{}", distinct.len());
        assert_eq!(integer(), EXPECT_INT, "int {:#x}", integer());
        assert_eq!(memory(&mut vec![0; MEM / 8]), EXPECT_MEM, "mem {:#x}", memory(&mut vec![0; MEM / 8]));
        if has_avx2() {
            seed(&mut b);
            unsafe { logistic_avx(&mut b) };
            assert_eq!(digest(&b), EXPECT_AVX, "avx {:#x}", digest(&b));
        }
    }

    #[test]
    fn the_load_runs_without_errors_and_stops() {
        for kind in [Kind::Mixed, Kind::Avx, Kind::Float, Kind::Integer] {
            let l = Load::start(kind, 2).unwrap();
            assert_eq!(l.threads(), 2);
            // The priority is low: on a busy PC, the first result takes a while.
            assert!(crate::core::until(30, || l.blocks() > 0), "{kind:?}");
            assert_eq!(l.errors(), 0, "{kind:?}");
            assert!(l.bad_cpus().is_empty());
        }
    }

    #[test]
    fn few_threads_use_different_cores() {
        let c: Vec<(u16, u8)> = (0..8).map(|b| (0, b)).collect();
        assert_eq!(spread(&c, 3), vec![(0, 0), (0, 2), (0, 4)]);
        assert_eq!(spread(&c, 5), vec![(0, 0), (0, 2), (0, 4), (0, 6), (0, 1)]);
        assert_eq!(spread(&c, 99).len(), 8);
    }
}
