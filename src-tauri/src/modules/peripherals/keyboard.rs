//! Keys pressed, held together, chatter and auto-repeat.

use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};

const KEEP: usize = 256;
/// A fast human tap on the same key takes longer than this between releasing and pressing.
const CHATTER_MS: f64 = 30.0;

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct KeyEvent {
    seq: u64,
    /// Scan code (0xE0xx for extended keys).
    code: u16,
    up: bool,
    /// Auto-repeat with the key held down.
    repeat: bool,
    /// Time held down, on release; when pressed again, time since it was released.
    ms: Option<f64>,
}

#[derive(Default)]
struct Key {
    down_at: Option<f64>,
    up_at: Option<f64>,
    last: f64,
    repeats: u32,
    presses: u32,
    chatter: u32,
}

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Repeat {
    /// Wait until the first repeat.
    delay_ms: f64,
    /// Repeats per second after it.
    per_second: Option<f64>,
}

#[derive(Default)]
pub struct Meter {
    keys: BTreeMap<u16, Key>,
    events: VecDeque<KeyEvent>,
    seq: u64,
    max_down: usize,
    repeat: Option<Repeat>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    seq: u64,
    down: Vec<u16>,
    /// Keys already tested.
    seen: Vec<u16>,
    max_down: usize,
    presses: u32,
    /// `[code, chatters]`
    chatter: Vec<(u16, u32)>,
    repeat: Option<Repeat>,
    events: Vec<KeyEvent>,
}

impl Meter {
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// Restarts the count without rewinding the numbering, so as not to confuse whoever is waiting for events.
    pub fn reset(&mut self) {
        *self = Self { seq: self.seq + 1, ..Default::default() };
    }

    pub fn event(&mut self, code: u16, up: bool, ms: f64) {
        self.seq += 1;
        let k = self.keys.entry(code).or_default();
        let mut e = KeyEvent { seq: self.seq, code, up, repeat: false, ms: None };
        if up {
            e.ms = k.down_at.map(|d| ms - d);
            k.down_at = None;
            k.up_at = Some(ms);
            k.repeats = 0;
        } else if let Some(d) = k.down_at {
            e.repeat = true;
            k.repeats += 1;
            match k.repeats {
                1 => self.repeat = Some(Repeat { delay_ms: ms - d, per_second: None }),
                _ => {
                    if let Some(r) = self.repeat.as_mut() {
                        // Moving average: the interval between repeats varies by a few ms.
                        let now = 1000.0 / (ms - k.last).max(1.0);
                        r.per_second = Some(r.per_second.map_or(now, |p| p * 0.8 + now * 0.2));
                    }
                }
            }
        } else {
            e.ms = k.up_at.map(|u| ms - u);
            k.chatter += e.ms.is_some_and(|g| g < CHATTER_MS) as u32;
            k.down_at = Some(ms);
            k.presses += 1;
        }
        k.last = ms;
        self.max_down = self.max_down.max(self.keys.values().filter(|k| k.down_at.is_some()).count());
        if self.events.len() == KEEP {
            self.events.pop_front();
        }
        self.events.push_back(e);
    }

    pub fn status(&self, since: u64) -> Status {
        let list = |f: fn(&Key) -> bool| self.keys.iter().filter(|(_, k)| f(k)).map(|(c, _)| *c).collect();
        Status {
            seq: self.seq,
            down: list(|k| k.down_at.is_some()),
            seen: list(|k| k.presses > 0),
            max_down: self.max_down,
            presses: self.keys.values().map(|k| k.presses).sum(),
            chatter: self.keys.iter().filter(|(_, k)| k.chatter > 0).map(|(c, k)| (*c, k.chatter)).collect(),
            repeat: self.repeat,
            events: self.events.iter().filter(|e| e.seq > since).copied().collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_keys_held_together_and_chatter() {
        let mut m = Meter::default();
        m.event(0x11, false, 0.0);
        m.event(0x1E, false, 5.0);
        m.event(0x11, true, 50.0);
        m.event(0x11, false, 60.0); // chatter: 10 ms
        let s = m.status(0);
        assert_eq!((s.max_down, s.down.len(), s.presses), (2, 2, 3));
        assert_eq!(s.chatter, vec![(0x11, 1)]);
        assert_eq!(m.status(3).events.len(), 1);
    }

    #[test]
    fn measures_auto_repeat() {
        let mut m = Meter::default();
        m.event(0x1E, false, 0.0);
        for i in 0..20 {
            m.event(0x1E, false, 500.0 + i as f64 * 33.0);
        }
        let r = m.status(0).repeat.unwrap();
        assert_eq!(r.delay_ms, 500.0);
        assert!((r.per_second.unwrap() - 30.3).abs() < 0.2);
        // Holding a key down isn't chatter.
        assert!(m.status(0).chatter.is_empty());
    }

    #[test]
    fn resetting_keeps_the_numbering() {
        let mut m = Meter::default();
        m.event(1, false, 0.0);
        let n = m.seq();
        m.reset();
        assert!(m.seq() > n);
        assert_eq!(m.status(0).presses, 0);
    }
}
