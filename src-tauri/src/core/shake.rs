//! Damaged copies of a good sample, for the readers of everything that comes from outside: files, devices, other programs
//! and the network. Whatever arrives, alkaline has to go on: a reader may refuse it, and never stop the program. Only in the
//! tests, and always the same copies, so that a failure can be repeated.

use std::panic::{catch_unwind, AssertUnwindSafe};

/// Positions visited, however long the sample is.
const PLACES: usize = 700;
/// Copies with several damages at once.
const MIXED: usize = 3000;

struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.roll() >> 8) as usize % n.max(1)
    }
}

fn survives(what: impl Fn() -> String, read: impl FnOnce()) {
    if catch_unwind(AssertUnwindSafe(read)).is_err() {
        panic!("the reader stopped with a copy {}", what());
    }
}

/// Cuts the sample at each position, writes numbers that a reader doesn't expect over each one (sizes too small for what
/// comes inside, and enormous ones), and mixes several damages.
pub fn bytes(good: &[u8], read: impl Fn(&[u8])) {
    const EXTREMES: [(usize, u64); 15] = [
        (1, 0),
        (1, 1),
        (1, 2),
        (1, 4),
        (1, 8),
        (1, 9),
        (1, 12),
        (1, 0x7F),
        (1, u64::MAX),
        (2, u64::MAX),
        (4, i32::MAX as u64),
        (4, u64::MAX),
        (8, i64::MAX as u64),
        (8, u64::MAX),
        (8, 1 << 47),
    ];
    let step = good.len().div_ceil(PLACES).max(1);
    for at in (0..good.len()).step_by(step).chain([good.len()]) {
        survives(|| format!("cut at {at}"), || read(&good[..at]));
    }
    let mut copy = good.to_vec();
    for at in (0..good.len()).step_by(step) {
        for (size, value) in EXTREMES {
            let end = (at + size).min(good.len());
            copy[at..end].copy_from_slice(&value.to_le_bytes()[..end - at]);
            survives(|| format!("with {value:#x} in {size} bytes at {at}"), || read(&copy));
            copy[at..end].copy_from_slice(&good[at..end]);
        }
    }
    let mut dice = Dice(0x2545_F491_4F6C_DD1D);
    for n in 0..MIXED {
        let mut copy = good.to_vec();
        for _ in 0..=dice.below(6) {
            let (at, byte) = (dice.below(copy.len()), dice.roll() as u8);
            match dice.below(6) {
                _ if copy.is_empty() => copy.push(byte),
                0 => copy.truncate(at),
                1 => drop(copy.remove(at)),
                2 => copy.insert(at, byte),
                3 => copy[at] ^= 1 << (byte % 8),
                4 => copy[at..].iter_mut().take(4).for_each(|b| *b = 0xFF),
                _ => copy[at] = byte,
            }
        }
        survives(|| format!("number {n}"), || read(&copy));
    }
}

/// The same for texts, with letters of several bytes and the signs that mean something in the usual formats.
pub fn text(good: &str, read: impl Fn(&str)) {
    const ODD: [&str; 24] = [
        "",
        "é",
        "İ",
        "ß",
        "😀",
        "\0",
        "\"",
        "'",
        "<",
        ">",
        "&",
        "{",
        "}",
        "[",
        "\\",
        "/",
        ":",
        ".",
        "-",
        "%",
        "\n",
        " ",
        "0",
        "99999999999999999999999",
    ];
    let good: Vec<char> = good.chars().collect();
    let all = |c: &[char]| c.iter().collect::<String>();
    let step = good.len().div_ceil(PLACES).max(1);
    for at in (0..good.len()).step_by(step).chain([good.len()]) {
        survives(|| format!("cut at {at}"), || read(&all(&good[..at])));
        for odd in ODD {
            let (before, after) = (all(&good[..at]), all(&good[at..]));
            survives(|| format!("with {odd:?} at {at}"), || read(&format!("{before}{odd}{after}")));
            let after = all(good.get(at + 1..).unwrap_or_default());
            survives(|| format!("with {odd:?} in place of the letter {at}"), || read(&format!("{before}{odd}{after}")));
        }
    }
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    for n in 0..MIXED {
        let mut copy = good.clone();
        for _ in 0..=dice.below(6) {
            let (at, odd) = (dice.below(copy.len()), ODD[dice.below(ODD.len())]);
            match dice.below(3) {
                0 if dice.below(4) == 0 => copy.truncate(at),
                0 if !copy.is_empty() => drop(copy.remove(at)),
                _ => drop(copy.splice(at..at, odd.chars())),
            }
        }
        survives(|| format!("number {n}"), || read(&all(&copy)));
    }
}

#[test]
fn finds_a_reader_that_trusts_what_it_reads() {
    let failed = |f: &dyn Fn()| catch_unwind(AssertUnwindSafe(f)).is_err();
    // The first byte tells where another one is.
    assert!(failed(&|| bytes(&[1, 2, 3], |b| assert!(b.is_empty() || b[b[0] as usize] < 255))));
    bytes(&[1, 2, 3], |b| assert!(b.first().and_then(|n| b.get(*n as usize)).is_none_or(|x| b.contains(x))));
    // A letter after the sign, of one byte.
    assert!(failed(&|| text("a:b", |s| assert!(s.find(':').is_none_or(|i| s[..i + 2].contains(':'))))));
    text("a:b", |s| assert!(s.split_once(':').is_none_or(|(a, _)| !a.contains(':'))));
}
