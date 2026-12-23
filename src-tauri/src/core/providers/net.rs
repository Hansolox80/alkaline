//! Total network traffic of the physical interfaces.

use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;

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

/// Hardware interfaces that are working (without filters, tunnels and loopback).
pub fn is_physical_up(r: &MIB_IF_ROW2) -> bool {
    let flags = r.InterfaceAndOperStatusFlags._bitfield;
    let hardware = flags & 1 != 0;
    let filter = flags & 2 != 0;
    hardware && !filter && r.OperStatus == IfOperStatusUp
}

/// (bytes received, bytes sent) since startup.
pub fn totals() -> (u64, u64) {
    if_rows().iter().filter(|r| is_physical_up(r)).fold((0, 0), |a, r| (a.0 + r.InOctets, a.1 + r.OutOctets))
}

/// Turns cumulative totals into a rate, tolerating a counter that starts over.
#[derive(Default)]
pub struct Rate {
    prev: Option<(u64, u64, std::time::Instant)>,
}

impl Rate {
    pub fn update(&mut self, a: u64, b: u64) -> Option<(f64, f64)> {
        let now = std::time::Instant::now();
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
    fn the_rate_ignores_a_counter_that_started_over() {
        let mut r = Rate::default();
        assert!(r.update(100, 100).is_none());
        std::thread::sleep(std::time::Duration::from_millis(80));
        let (d, u) = r.update(50, 1100).unwrap();
        assert_eq!(d, 0.0);
        assert!(u > 0.0);
    }
}
