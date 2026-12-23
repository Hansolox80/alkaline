//! Watches for hardware errors during a test: WHEA and display driver restarts (TDR).

use super::eventlog::{self, Event};
use super::win::now_ms;
use crate::i18n::Key;
use serde::Serialize;
use std::time::{Duration, Instant};

const WHEA: &str = "Microsoft-Windows-WHEA-Logger";
const EVERY: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct HwEvent {
    pub ts: u64,
    pub text: Key,
}

fn describe(e: &Event) -> Key {
    match (e.provider.as_str(), e.id) {
        (WHEA, 17) => Key::hw_pcie,
        (WHEA, 19) => Key::hw_cpu,
        (WHEA, 47) => Key::hw_ram,
        (WHEA, _) => Key::hw_other,
        _ => Key::hw_tdr,
    }
}

pub struct HwWatch {
    since: u64,
    next: Instant,
    events: Vec<HwEvent>,
}

impl Default for HwWatch {
    fn default() -> Self {
        Self { since: now_ms(), next: Instant::now() + EVERY, events: vec![] }
    }
}

impl HwWatch {
    /// Events since the start. Asks Windows at most every 3 s.
    pub fn poll(&mut self) -> &[HwEvent] {
        if Instant::now() >= self.next {
            self.next = Instant::now() + EVERY;
            self.refresh();
        }
        &self.events
    }

    /// Asks now. Used at the end of the test, so that a recently logged event isn't missed.
    pub fn refresh(&mut self) -> &[HwEvent] {
        let age = now_ms().saturating_sub(self.since) + 1000;
        let x = eventlog::xpath_ms(&[(WHEA, &[]), ("Display", &[4101]), ("nvlddmkm", &[13, 14, 153])], age);
        if let Ok(v) = eventlog::query("System", &x, 200) {
            self.events =
                v.iter().filter(|e| e.ts >= self.since).map(|e| HwEvent { ts: e.ts, text: describe(e) }).collect();
        }
        &self.events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_events() {
        let e = |p: &str, id| Event { record: 1, ts: 0, provider: p.into(), id, level: 2, data: Default::default() };
        assert!(describe(&e(WHEA, 47)).contains("RAM"));
        assert!(describe(&e(WHEA, 18)).contains("hardware"));
        assert!(describe(&e("Display", 4101)).contains("display"));
    }
}
