//! Contadores de desempenho. Só usa `PdhAddEnglishCounterW`: os nomes locais mudam com o idioma do Windows.

use super::win::wide;
use windows::core::PCWSTR;
use windows::Win32::System::Performance::*;

/// `PDH_FMT_NOCAP100`: clocks em turbo passam de 100%.
const NOCAP100: u32 = 0x8000;

pub struct Query {
    q: PDH_HQUERY,
    primed: bool,
}

#[derive(Clone, Copy)]
pub struct Counter(PDH_HCOUNTER);

// SAFETY: a query só é usada por uma thread de cada vez (exige &mut self para coletar).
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

    /// Contadores de taxa só têm valor a partir da segunda coleta.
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

    /// Todas as instâncias de um contador com curinga (`*`).
    pub fn array(&self, c: Option<Counter>) -> Vec<(String, f64)> {
        let Some(c) = c else { return vec![] };
        let fmt = PDH_FMT(PDH_FMT_DOUBLE.0 | NOCAP100);
        let (mut size, mut count) = (0u32, 0u32);
        unsafe {
            let r = PdhGetFormattedCounterArrayW(c.0, fmt, &mut size, &mut count, None);
            if r != PDH_MORE_DATA || size == 0 {
                return vec![];
            }
            // u64 garante o alinhamento exigido por PDH_FMT_COUNTERVALUE_ITEM_W.
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(c.0, fmt, &mut size, &mut count, Some(items)) != 0 {
                return vec![];
            }
            std::slice::from_raw_parts(items, count as usize)
                .iter()
                .filter(|i| i.FmtValue.CStatus == PDH_CSTATUS_VALID_DATA || i.FmtValue.CStatus == PDH_CSTATUS_NEW_DATA)
                .map(|i| (super::win::pwstr(i.szName), i.FmtValue.Anonymous.doubleValue))
                .collect()
        }
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.q);
        }
    }
}
