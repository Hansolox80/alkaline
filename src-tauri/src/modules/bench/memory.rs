//! Memory: latency through chained pointers and read, write and copy speed.

use super::pool::Pool;
use crate::core::load::has_avx2;
use parking_lot::Mutex;
use std::alloc::{alloc_zeroed, dealloc, handle_alloc_error, Layout};
use std::arch::x86_64::*;
use std::time::{Duration, Instant};

const PAGE: usize = 4096;
/// Distance between two links. Two cache lines, so that the prefetch of the neighboring line doesn't help.
const STRIDE: usize = 128;
/// The links are drawn at random inside 1 MB windows: the processor doesn't guess the next address and the cost of
/// translating virtual addresses hardly counts.
const WINDOW: usize = 1 << 20;

/// Memory aligned to a page.
pub struct Buf {
    p: *mut u8,
    len: usize,
}

unsafe impl Send for Buf {}
unsafe impl Sync for Buf {}

impl Buf {
    pub fn new(len: usize) -> Self {
        let l = Self::layout(len);
        let p = unsafe { alloc_zeroed(l) };
        if p.is_null() {
            handle_alloc_error(l);
        }
        Self { p, len }
    }
    fn layout(len: usize) -> Layout {
        Layout::from_size_align(len.max(PAGE), PAGE).expect("valid size")
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.p, self.len) }
    }
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.p, self.len) }
    }
}

impl Drop for Buf {
    fn drop(&mut self) {
        unsafe { dealloc(self.p, Self::layout(self.len)) };
    }
}

pub fn splitmix(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Chains the lines of the first `bytes` into a single cycle that goes through them all.
fn link(buf: &Buf, bytes: usize, seed: &mut u64) {
    let n = bytes / STRIDE;
    let mut order: Vec<u32> = (0..n as u32).collect();
    for w in order.chunks_mut(WINDOW / STRIDE) {
        for i in (1..w.len()).rev() {
            w.swap(i, (splitmix(seed) % (i as u64 + 1)) as usize);
        }
    }
    let at = |i: u32| unsafe { buf.p.add(i as usize * STRIDE) as *mut usize };
    for (i, &a) in order.iter().enumerate() {
        // SAFETY: every index is smaller than `bytes / STRIDE`.
        unsafe { *at(a) = at(order[(i + 1) % n]) as usize };
    }
}

/// Follows `loads` links. Each read only starts when the previous one ends.
#[inline(never)]
unsafe fn chase(mut p: *const usize, loads: usize) -> *const usize {
    for _ in 0..loads / 16 {
        for _ in 0..16 {
            p = *p as *const usize;
        }
    }
    std::hint::black_box(p)
}

/// Sizes measured, in bytes: two per octave, from 16 KB up to `max`.
fn sizes(max: usize) -> Vec<usize> {
    (0..).flat_map(|i| [16usize << (10 + i), 24 << (10 + i)]).take_while(|s| *s <= max).collect()
}

/// Latency in nanoseconds for larger and larger blocks. Calls `on` at each point and stops if it returns `false`.
pub fn latency(max: usize, mut on: impl FnMut(usize, f64, f64) -> bool) {
    let buf = Buf::new(max);
    let mut seed = 0xA1CA_11E5;
    let mut guess = 1.5;
    // Takes the processor out of idle before measuring.
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(80) {
        std::hint::spin_loop();
    }
    let all = sizes(max);
    for (i, &size) in all.iter().enumerate() {
        link(&buf, size, &mut seed);
        let nodes = size / STRIDE;
        let mut best = f64::MAX;
        // SAFETY: the links form a cycle inside `buf`.
        unsafe {
            let mut p = buf.p as *const usize;
            if size <= 64 << 20 {
                p = chase(p, nodes.max(4096));
            }
            for _ in 0..5 {
                let loads = ((9e6 / guess) as usize).max(4096) / 16 * 16;
                let t = Instant::now();
                p = chase(p, loads);
                best = best.min(t.elapsed().as_nanos() as f64 / loads as f64);
            }
        }
        guess = best.max(0.3);
        if !on(size, best, (i + 1) as f64 / all.len() as f64) {
            return;
        }
    }
}

macro_rules! kernels {
    ($read:ident, $write:ident, $copy:ident, $feature:literal, $size:literal, $load:ident, $stream:ident, $or:ident, $zero:ident) => {
        #[target_feature(enable = $feature)]
        unsafe fn $read(p: *const u8, len: usize) -> u64 {
            let mut acc = [$zero(); 8];
            let mut i = 0;
            while i < len {
                for (k, a) in acc.iter_mut().enumerate() {
                    *a = $or(*a, $load(p.add(i + k * $size) as *const _));
                }
                i += 8 * $size;
            }
            let mut out = [0u64; 32];
            for (k, a) in acc.iter().enumerate() {
                std::ptr::copy_nonoverlapping(
                    a as *const _ as *const u64,
                    out.as_mut_ptr().add(k * $size / 8),
                    $size / 8,
                );
            }
            out.iter().fold(0, |x, y| x | y)
        }

        /// Direct write to RAM, without first reading the line into the cache.
        #[target_feature(enable = $feature)]
        unsafe fn $write(p: *mut u8, len: usize) {
            let v = $zero();
            let mut i = 0;
            while i < len {
                for k in 0..8 {
                    $stream(p.add(i + k * $size) as *mut _, v);
                }
                i += 8 * $size;
            }
            _mm_sfence();
        }

        #[target_feature(enable = $feature)]
        unsafe fn $copy(from: *const u8, to: *mut u8, len: usize) {
            let mut i = 0;
            while i < len {
                for k in 0..8 {
                    $stream(to.add(i + k * $size) as *mut _, $load(from.add(i + k * $size) as *const _));
                }
                i += 8 * $size;
            }
            _mm_sfence();
        }
    };
}

kernels!(
    read_avx,
    write_avx,
    copy_avx,
    "avx2",
    32,
    _mm256_load_si256,
    _mm256_stream_si256,
    _mm256_or_si256,
    _mm256_setzero_si256
);
kernels!(read_sse, write_sse, copy_sse, "sse2", 16, _mm_load_si128, _mm_stream_si128, _mm_or_si128, _mm_setzero_si128);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Read,
    Write,
    Copy,
}

/// Speed in GB/s using every thread and `total` bytes. The copy counts the bytes read and the bytes written.
pub fn bandwidth(pool: &Pool, total: usize, op: Op, cancelled: &dyn Fn() -> bool) -> f64 {
    // Each half serves as source or destination in the copy.
    let per = (total / pool.len()).next_multiple_of(2 * PAGE);
    let bufs: Vec<Mutex<Option<Buf>>> = (0..pool.len()).map(|_| Mutex::new(None)).collect();
    pool.run(&|i| {
        // Whoever uses the memory is the one who touches it first.
        let mut b = Buf::new(per);
        b.bytes_mut().fill(1);
        *bufs[i].lock() = Some(b);
    });
    let avx = has_avx2();
    let start = Instant::now();
    let (mut best, mut n) = (0.0f64, 0);
    while (n < 6 || start.elapsed() < Duration::from_millis(700)) && !cancelled() {
        n += 1;
        let t = Instant::now();
        pool.run(&|i| {
            let g = bufs[i].lock();
            let b = g.as_ref().expect("memory reserved");
            // SAFETY: sizes are multiples of 4 KB and aligned; AVX2 support was checked.
            unsafe {
                match (op, avx) {
                    (Op::Read, true) => _ = std::hint::black_box(read_avx(b.p, per)),
                    (Op::Read, false) => _ = std::hint::black_box(read_sse(b.p, per)),
                    (Op::Write, true) => write_avx(b.p, per),
                    (Op::Write, false) => write_sse(b.p, per),
                    (Op::Copy, true) => copy_avx(b.p, b.p.add(per / 2), per / 2),
                    (Op::Copy, false) => copy_sse(b.p, b.p.add(per / 2), per / 2),
                }
            }
        });
        best = best.max((per * pool.len()) as f64 / t.elapsed().as_secs_f64() / 1e9);
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cycle_goes_through_every_link() {
        let bytes = 3 << 19;
        let b = Buf::new(bytes);
        link(&b, bytes, &mut 5);
        let n = bytes / STRIDE;
        let start = b.p as *const usize;
        let mut p = start;
        for i in 1..=n {
            p = unsafe { *p as *const usize };
            assert_eq!(p == start, i == n, "back to the start at link {i} of {n}");
        }
    }

    #[test]
    fn growing_sizes() {
        let s = sizes(1 << 20);
        assert_eq!(s[..4], [16 << 10, 24 << 10, 32 << 10, 48 << 10]);
        assert_eq!(*s.last().unwrap(), 1 << 20);
        assert!(s.is_sorted());
    }

    #[test]
    fn the_copy_is_the_same_in_both_versions() {
        let mut a = Buf::new(PAGE);
        a.bytes_mut().iter_mut().enumerate().for_each(|(i, v)| *v = (i * 7) as u8);
        let b = Buf::new(PAGE);
        unsafe { copy_sse(a.p, b.p, PAGE) };
        assert_eq!(a.bytes(), b.bytes());
        assert_ne!(unsafe { read_sse(a.p, PAGE) }, 0);
        if has_avx2() {
            let c = Buf::new(PAGE);
            unsafe { copy_avx(a.p, c.p, PAGE) };
            assert_eq!(a.bytes(), c.bytes());
            unsafe { write_avx(c.p, PAGE) };
            assert_eq!(unsafe { read_avx(c.p, PAGE) }, 0);
        }
    }

    #[test]
    fn measures_latency_and_bandwidth() {
        let mut got = vec![];
        latency(256 << 10, |s, ns, p| {
            got.push((s, ns, p));
            true
        });
        assert!(got.len() == 9 && got.iter().all(|g| g.1 > 0.1 && g.1 < 1000.0), "{got:?}");
        assert_eq!(got.last().unwrap().2, 1.0);
        let pool = Pool::new(2);
        for op in [Op::Read, Op::Write, Op::Copy] {
            let v = bandwidth(&pool, 16 << 20, op, &|| false);
            assert!(v > 0.1 && v < 5000.0, "{op:?} {v}");
        }
    }
}
