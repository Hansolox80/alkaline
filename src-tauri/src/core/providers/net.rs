//! Total network traffic of the physical interfaces.

use std::time::{Duration, Instant};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfEntry2, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::{IfOperStatusUp, NET_LUID_LH};

pub fn if_rows() -> Vec<MIB_IF_ROW2> {
    unsafe {
        let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut t).is_err() || t.is_null() {
            return vec![];
        }
        let n = (*t).NumEntries as usize;
        let first = std::ptr::addr_of!((*t).Table) as *const MIB_IF_ROW2;
        let rows = std::slice::from_raw_parts(first, n).to_vec();
        FreeMibTable(t as *const _);
        rows
    }
}

/// Network cards, without filters, tunnels and loopback.
fn is_physical(r: &MIB_IF_ROW2) -> bool {
    let flags = r.InterfaceAndOperStatusFlags._bitfield;
    let hardware = flags & 1 != 0;
    let filter = flags & 2 != 0;
    hardware && !filter
}

/// How often it looks for new cards.
const RELOOK: Duration = Duration::from_secs(10);

/// Bytes that went through the network cards. The full list of Windows has dozens of interfaces and takes long to put
/// together, so it's only asked for from time to time: in between, each card tells its own numbers.
#[derive(Default)]
pub struct Traffic {
    cards: Vec<NET_LUID_LH>,
    looked: Option<Instant>,
    rate: Rate,
}

impl Traffic {
    /// Bytes per second received and sent since the last reading.
    pub fn read(&mut self) -> Option<(f64, f64)> {
        let (down, up) = self.totals();
        self.rate.update(down, up)
    }

    /// (bytes received, bytes sent) since startup, by the cards that are working.
    fn totals(&mut self) -> (u64, u64) {
        if self.looked.is_none_or(|t| t.elapsed() >= RELOOK) {
            self.cards.clear();
            self.cards.extend(if_rows().iter().filter(|r| is_physical(r)).map(|r| r.InterfaceLuid));
            self.looked = Some(Instant::now());
        }
        let (mut down, mut up) = (0, 0);
        for card in &self.cards {
            let mut r = MIB_IF_ROW2 { InterfaceLuid: *card, ..Default::default() };
            if unsafe { GetIfEntry2(&mut r) }.is_err() {
                // It left: the next reading looks for all of them again.
                self.looked = None;
            } else if r.OperStatus == IfOperStatusUp {
                down += r.InOctets;
                up += r.OutOctets;
            }
        }
        (down, up)
    }
}

/// Turns cumulative totals into a rate, tolerating a counter that starts over.
#[derive(Default)]
struct Rate {
    prev: Option<(u64, u64, Instant)>,
}

impl Rate {
    fn update(&mut self, a: u64, b: u64) -> Option<(f64, f64)> {
        let now = Instant::now();
        let out = self.prev.and_then(|(pa, pb, t)| {
            let dt = now.duration_since(t).as_secs_f64();
            (dt > 0.05).then(|| (a.saturating_sub(pa) as f64 / dt, b.saturating_sub(pb) as f64 / dt))
        });
        self.prev = Some((a, b, now));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cards_are_the_ones_of_the_whole_list() {
        let want: (u64, u64) = if_rows()
            .iter()
            .filter(|r| is_physical(r) && r.OperStatus == IfOperStatusUp)
            .fold((0, 0), |a, r| (a.0 + r.InOctets, a.1 + r.OutOctets));
        let mut n = Traffic::default();
        let (first, second) = (n.totals(), n.totals());
        // The counters keep going up between one question and the other.
        assert!(first.0 >= want.0 && first.1 >= want.1, "{first:?} {want:?}");
        assert!(second.0 >= first.0 && second.1 >= first.1);
        assert!(first.0 - want.0 < 100_000_000);
        // A card that left makes it look for all of them again.
        n.cards.push(NET_LUID_LH { Value: 1 });
        n.totals();
        assert!(n.looked.is_none());
        n.totals();
        assert!(n.looked.is_some() && !n.cards.iter().any(|c| unsafe { c.Value } == 1));
    }

    #[test]
    fn the_rate_ignores_a_counter_that_started_over() {
        let mut r = Rate::default();
        assert!(r.update(100, 100).is_none());
        std::thread::sleep(std::time::Duration::from_millis(80));
        let (d, u) = r.update(50, 1100).unwrap();
        assert_eq!(d, 0.0);
        assert!(u > 0.0);
    }
}
