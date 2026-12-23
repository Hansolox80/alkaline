//! Bit patterns. The writes don't go through the cache; the reads come from RAM because the tested area is much larger
//! than it.

use crate::i18n::Key;
use std::arch::x86_64::*;

/// Receives (position, expected value, value read).
pub type OnFault<'a> = &'a mut dyn FnMut(usize, u64, u64);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pattern {
    /// Each position keeps its own address: finds swapped address lines.
    Address,
    /// All zeros and all ones: finds stuck bits.
    Solid,
    /// 0101 and 1010: maximum interference between neighboring bits.
    Checker,
    /// A single bit on that changes place at each position.
    Walking,
    /// Pseudorandom values, different at each pass.
    Random,
    /// Copies blocks to another place and checks: exercises reading and writing together.
    Move,
}

pub const PATTERNS: [Pattern; 6] =
    [Pattern::Address, Pattern::Solid, Pattern::Checker, Pattern::Walking, Pattern::Random, Pattern::Move];

fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Pattern {
    pub fn name(self) -> Key {
        match self {
            Self::Address => Key::pattern_address,
            Self::Solid => Key::pattern_solid,
            Self::Checker => Key::pattern_checker,
            Self::Walking => Key::pattern_walking,
            Self::Random => Key::pattern_random,
            Self::Move => Key::pattern_move,
        }
    }

    /// Steps: write, check and write the inverse (going up), check (going down).
    pub fn steps(self) -> usize {
        3
    }

    /// Bytes moved per byte tested, adding up all the steps.
    pub fn cost(self) -> u64 {
        match self {
            // Writes; copies half to the other half (reads and writes half a block); checks everything.
            Self::Move => 3,
            _ => 4,
        }
    }

    /// Runs one step on a block and returns how many bytes were moved.
    pub fn step(self, step: usize, v: &mut [u64], base: u64, pass: u32, fault: OnFault) -> u64 {
        let p = pass as u64;
        let first = base / 8;
        // Each pattern becomes a loop of its own: choosing the pattern at each word would make the test slower than the
        // RAM.
        match self {
            Self::Address => run(step, v, |i| ((first + i) * 8).wrapping_add(p), fault),
            Self::Solid => {
                let x = if pass.is_multiple_of(2) { 0 } else { !0 };
                run(step, v, |_| x, fault)
            }
            Self::Checker => run(step, v, |i| 0x5555_5555_5555_5555 ^ ((first + i + p) & 1).wrapping_neg(), fault),
            Self::Walking => run(step, v, |i| 1 << ((first + i + p) & 63), fault),
            Self::Random => run(step, v, |i| random(first + i, p), fault),
            Self::Move => {
                let half = v.len() / 2;
                let f = |i: u64| random(first + i, p);
                match step {
                    0 => fill(v, f),
                    1 => {
                        let (a, b) = v.split_at_mut(half);
                        fill(b, |i| a[i as usize]);
                    }
                    _ => {
                        let (a, b) = v.split_at(half);
                        verify(a, 0, f, fault);
                        verify(b, 0, f, &mut |i, e, g| fault(i + half, e, g));
                    }
                }
                v.len() as u64 * 8
            }
        }
    }
}

fn random(i: u64, pass: u64) -> u64 {
    mix(i.wrapping_add(pass << 40).wrapping_mul(0x9E37_79B9_7F4A_7C15))
}

/// Words checked at once: a single comparison per 512-byte line.
const LINE: usize = 64;

/// Write; check and write the inverse, going up; check the inverse, going down.
#[inline(always)]
fn run(step: usize, v: &mut [u64], f: impl Fn(u64) -> u64 + Copy, fault: OnFault) -> u64 {
    let bytes = v.len() as u64 * 8;
    match step {
        0 => {
            fill(v, f);
            bytes
        }
        1 => {
            for (n, line) in v.chunks_mut(LINE).enumerate() {
                let at = n * LINE;
                verify(line, at, f, fault);
                fill_at(line, at, |i| !f(i));
            }
            unsafe { _mm_sfence() };
            bytes * 2
        }
        _ => {
            for (n, line) in v.chunks(LINE).enumerate().rev() {
                verify(line, n * LINE, |i| !f(i), fault);
            }
            bytes
        }
    }
}

/// Checks a stretch that starts at position `at` of the block. It only looks for the exact point if there is a
/// difference.
#[inline(always)]
fn verify(v: &[u64], at: usize, f: impl Fn(u64) -> u64, fault: OnFault) {
    for (n, line) in v.chunks(LINE).enumerate() {
        let first = at + n * LINE;
        let bad = line.iter().enumerate().fold(0, |b, (k, x)| b | (x ^ f((first + k) as u64)));
        if bad != 0 {
            for (k, x) in line.iter().enumerate() {
                let e = f((first + k) as u64);
                if *x != e {
                    fault(first + k, e, *x);
                }
            }
        }
    }
}

/// Writes straight to RAM, without leaving a copy in the cache.
#[inline(always)]
fn fill_at(v: &mut [u64], at: usize, f: impl Fn(u64) -> u64) {
    let (pairs, rest) = v.as_chunks_mut::<2>();
    for (n, x) in pairs.iter_mut().enumerate() {
        let i = (at + n * 2) as u64;
        // SAFETY: the blocks are aligned to 64 KB and walked in steps of 16 bytes.
        unsafe { _mm_stream_si128(x.as_mut_ptr().cast(), _mm_set_epi64x(f(i + 1) as i64, f(i) as i64)) };
    }
    if let [x] = rest {
        *x = f((at + pairs.len() * 2) as u64);
    }
}

#[inline(always)]
fn fill(v: &mut [u64], f: impl Fn(u64) -> u64) {
    fill_at(v, 0, f);
    unsafe { _mm_sfence() };
}
