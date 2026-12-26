//! AMD Radeon through ADL (`atiadlxx.dll`), loaded at run time.

use crate::core::win::system_dll;
use libloading::os::windows::{Library, Symbol};
use std::ffi::{c_char, c_int, c_void};

type Ctx = *mut c_void;

const MAX_PATH: usize = 256;
const MAX_SENSORS: usize = 256;

#[repr(C)]
#[derive(Clone, Copy)]
struct AdapterInfo {
    size: c_int,
    index: c_int,
    udid: [c_char; MAX_PATH],
    bus: c_int,
    device: c_int,
    function: c_int,
    vendor: c_int,
    name: [c_char; MAX_PATH],
    display: [c_char; MAX_PATH],
    present: c_int,
    exist: c_int,
    driver_path: [c_char; MAX_PATH],
    driver_path_ext: [c_char; MAX_PATH],
    pnp: [c_char; MAX_PATH],
    os_display: c_int,
}

#[repr(C)]
struct PmLog {
    size: c_int,
    sensors: [[c_int; 2]; MAX_SENSORS],
}

type FnQuery = unsafe extern "C" fn(Ctx, c_int, *mut PmLog) -> c_int;
type FnVram = unsafe extern "C" fn(Ctx, c_int, *mut c_int) -> c_int;

pub struct Adl {
    ctx: Ctx,
    adapters: Vec<(c_int, u32)>,
    query: Symbol<FnQuery>,
    vram: Option<Symbol<FnVram>>,
    destroy: Option<Symbol<unsafe extern "C" fn(Ctx) -> c_int>>,
    _lib: Library,
}

// SAFETY: one thread at a time uses the ADL2 context (the hub's Mutex requires exclusive access).
unsafe impl Send for Adl {}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AmdReading {
    pub temp: Option<f64>,
    pub hotspot: Option<f64>,
    pub mem_temp: Option<f64>,
    pub load: Option<f64>,
    pub mem_load: Option<f64>,
    pub core_mhz: Option<f64>,
    pub mem_mhz: Option<f64>,
    pub power_w: Option<f64>,
    /// The power is only the one of the chip, without the memory and the circuits of the card.
    pub chip_only: bool,
    pub voltage: Option<f64>,
    pub fan_rpm: Option<f64>,
    pub fan_pct: Option<f64>,
    /// Highest occupancy (%) among the limiters of each family.
    pub limit_thermal: Option<f64>,
    pub limit_current: Option<f64>,
    pub limit_power: Option<f64>,
}

unsafe extern "C" fn alloc(size: c_int) -> *mut c_void {
    // ADL asks the caller for memory; it is only used during initialization.
    let v = vec![0u8; size.max(0) as usize];
    Box::into_raw(v.into_boxed_slice()) as *mut c_void
}

impl Adl {
    pub fn load() -> Option<Self> {
        unsafe {
            let lib = system_dll("atiadlxx.dll")?;
            let create: Symbol<
                unsafe extern "C" fn(unsafe extern "C" fn(c_int) -> *mut c_void, c_int, *mut Ctx) -> c_int,
            > = lib.get(b"ADL2_Main_Control_Create\0").ok()?;
            let mut ctx: Ctx = std::ptr::null_mut();
            if create(alloc, 1, &mut ctx) != 0 {
                return None;
            }
            let number: Symbol<unsafe extern "C" fn(Ctx, *mut c_int) -> c_int> =
                lib.get(b"ADL2_Adapter_NumberOfAdapters_Get\0").ok()?;
            let info: Symbol<unsafe extern "C" fn(Ctx, *mut AdapterInfo, c_int) -> c_int> =
                lib.get(b"ADL2_Adapter_AdapterInfo_Get\0").ok()?;
            let mut n = 0;
            if number(ctx, &mut n) != 0 || n <= 0 {
                return None;
            }
            let mut list: Vec<AdapterInfo> = vec![std::mem::zeroed(); n as usize];
            let bytes = std::mem::size_of::<AdapterInfo>() * list.len();
            if info(ctx, list.as_mut_ptr(), bytes as c_int) != 0 {
                return None;
            }
            // Each video output becomes an "adapter"; only the first one of each card stays.
            let mut adapters: Vec<(c_int, u32)> = vec![];
            for a in &list {
                let bus = a.bus as u32;
                if a.present != 0 && !adapters.iter().any(|x| x.1 == bus) {
                    adapters.push((a.index, bus));
                }
            }
            Some(Self {
                ctx,
                adapters,
                query: lib.get(b"ADL2_New_QueryPMLogData_Get\0").ok()?,
                vram: lib.get(b"ADL2_Adapter_DedicatedVRAMUsage_Get\0").ok(),
                destroy: lib.get(b"ADL2_Main_Control_Destroy\0").ok(),
                _lib: lib,
            })
        }
    }

    pub fn index_by_bus(&self, bus: u32) -> Option<usize> {
        self.adapters.iter().position(|a| a.1 == bus)
    }

    pub fn read(&self, i: usize) -> Option<AmdReading> {
        let id = self.adapters.get(i)?.0;
        let mut log = PmLog { size: std::mem::size_of::<PmLog>() as c_int, sensors: [[0; 2]; MAX_SENSORS] };
        (unsafe { (self.query)(self.ctx, id, &mut log) } == 0).then(|| decode(&log.sensors))
    }

    /// Dedicated VRAM in use, in bytes.
    pub fn vram_used(&self, i: usize) -> Option<f64> {
        let mut mb = 0;
        let f = self.vram.as_ref()?;
        (unsafe { f(self.ctx, self.adapters.get(i)?.0, &mut mb) } == 0).then_some(mb as f64 * 1_048_576.0)
    }
}

impl Drop for Adl {
    fn drop(&mut self) {
        if let Some(f) = &self.destroy {
            unsafe { f(self.ctx) };
        }
    }
}

fn decode(s: &[[c_int; 2]; MAX_SENSORS]) -> AmdReading {
    let g = |i: usize| (s[i][0] != 0).then_some(s[i][1] as f64);
    let max = |r: std::ops::RangeInclusive<usize>| r.filter_map(g).reduce(f64::max);
    AmdReading {
        temp: g(8),
        hotspot: g(27).or_else(|| g(50)),
        mem_temp: g(9),
        load: g(19),
        mem_load: g(20),
        core_mhz: g(1),
        mem_mhz: g(2),
        // Draw of the whole card when it exists; otherwise, the chip's.
        power_w: g(73).or_else(|| g(23)).or_else(|| g(30)),
        chip_only: g(73).is_none(),
        voltage: g(21).map(|mv| mv / 1000.0),
        fan_rpm: g(14),
        fan_pct: g(15),
        limit_thermal: max(52..=63),
        limit_current: max(64..=66),
        limit_power: max(67..=70),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_only_the_supported_sensors() {
        let mut s = [[0; 2]; MAX_SENSORS];
        s[8] = [1, 55];
        s[27] = [1, 68];
        s[9] = [0, 99];
        s[21] = [1, 1050];
        s[23] = [1, 180];
        s[73] = [1, 220];
        s[53] = [1, 80];
        s[52] = [1, 60];
        let r = decode(&s);
        assert_eq!(r.temp, Some(55.0));
        assert_eq!(r.hotspot, Some(68.0));
        assert_eq!(r.mem_temp, None);
        assert_eq!(r.voltage, Some(1.05));
        assert_eq!((r.power_w, r.chip_only), (Some(220.0), false));
        assert_eq!(r.limit_thermal, Some(80.0));
        assert_eq!(r.limit_power, None);
        // Older cards only measure the chip.
        s[73] = [0, 0];
        let r = decode(&s);
        assert_eq!((r.power_w, r.chip_only), (Some(180.0), true));
    }
}
