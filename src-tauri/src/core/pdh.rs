//! Performance counters. Only `PdhAddEnglishCounterW` is used: the local names change with the language of Windows.

use super::win::wide;
use windows::core::PCWSTR;
use windows::Win32::System::Performance::*;

/// `PDH_FMT_NOCAP100`: turbo clocks go past 100%.
const NOCAP100: u32 = 0x8000;

pub struct Query {
    q: PDH_HQUERY,
    primed: bool,
}

#[derive(Clone, Copy)]
pub struct Counter(PDH_HCOUNTER);

// SAFETY: only one thread at a time uses the query (collecting requires &mut self).
unsafe impl Send for Query {}
unsafe impl Send for Counter {}
unsafe impl Sync for Counter {}

impl Query {
    pub fn new() -> Option<Self> {
        let mut q = PDH_HQUERY::default();
        let r = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut q) };
        (r == 0).then_some(Self { q, primed: false })
    }

    pub fn add(&mut self, path: &str) -> Option<Counter> {
        let p = wide(path);
        let mut c = PDH_HCOUNTER::default();
        let r = unsafe { PdhAddEnglishCounterW(self.q, PCWSTR(p.as_ptr()), 0, &mut c) };
        (r == 0).then_some(Counter(c))
    }

    /// Rate counters only have a value from the second collection on.
    pub fn collect(&mut self) -> bool {
        let ok = unsafe { PdhCollectQueryData(self.q) } == 0;
        let ready = self.primed;
        self.primed |= ok;
        ok && ready
    }

    pub fn value(&self, c: Option<Counter>) -> Option<f64> {
        let mut v = PDH_FMT_COUNTERVALUE::default();
        let fmt = PDH_FMT(PDH_FMT_DOUBLE.0 | NOCAP100);
        let r = unsafe { PdhGetFormattedCounterValue(c?.0, fmt, None, &mut v) };
        if r == 0 && (v.CStatus == PDH_CSTATUS_VALID_DATA || v.CStatus == PDH_CSTATUS_NEW_DATA) {
            Some(unsafe { v.Anonymous.doubleValue })
        } else {
            None
        }
    }

    /// Every instance of a counter with a wildcard (`*`).
    pub fn array(&self, c: Option<Counter>) -> Vec<(String, f64)> {
        let mut out = vec![];
        self.each(c, &mut Scratch::default(), |n, v| out.push((n.to_string(), v)));
        out
    }

    /// The same without a list: goes through the instances reusing the memory of the last time.
    pub fn each(&self, c: Option<Counter>, s: &mut Scratch, mut f: impl FnMut(&str, f64)) {
        let Some(c) = c else { return };
        let fmt = PDH_FMT(PDH_FMT_DOUBLE.0 | NOCAP100);
        let (mut size, mut count) = (0u32, 0u32);
        unsafe {
            let r = PdhGetFormattedCounterArrayW(c.0, fmt, &mut size, &mut count, None);
            if r != PDH_MORE_DATA || size == 0 {
                return;
            }
            // u64 guarantees the alignment that PDH_FMT_COUNTERVALUE_ITEM_W requires.
            s.raw.resize((size as usize).div_ceil(8), 0);
            let items = s.raw.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(c.0, fmt, &mut size, &mut count, Some(items)) != 0 {
                return;
            }
            for i in std::slice::from_raw_parts(items, count as usize) {
                let ok = i.FmtValue.CStatus == PDH_CSTATUS_VALID_DATA || i.FmtValue.CStatus == PDH_CSTATUS_NEW_DATA;
                if ok && !i.szName.is_null() {
                    s.name.clear();
                    let name = char::decode_utf16(i.szName.as_wide().iter().copied());
                    s.name.extend(name.map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
                    f(&s.name, i.FmtValue.Anonymous.doubleValue);
                }
            }
        }
    }
}

/// Sums of counters of one object, one for each group. `None` when Windows answers none of a group.
pub fn sums<const N: usize>(object: &str, groups: [&[&str]; N]) -> [Option<u64>; N] {
    let Some(mut q) = Query::new() else { return [None; N] };
    let ids = groups.map(|g| g.iter().map(|c| q.add(&format!(r"\{object}\{c}"))).collect::<Vec<_>>());
    q.collect();
    ids.map(|g| {
        let sum: f64 = g.iter().filter_map(|c| q.value(*c)).sum();
        (sum > 0.0).then_some(sum as u64)
    })
}

/// Memory that [`Query::each`] uses again at each reading.
#[derive(Default)]
pub struct Scratch {
    raw: Vec<u64>,
    name: String,
}

impl Drop for Query {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.q);
        }
    }
}
