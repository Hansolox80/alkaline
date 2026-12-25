//! NVIDIA through NVML (`nvml.dll`), loaded at run time.

use crate::core::error::{ApiError, Res};
use crate::core::folders;
use crate::core::win::system_dll;
use crate::i18n::{msg, Key};
use libloading::os::windows::{Library, Symbol};
use std::ffi::{c_char, c_int, c_uint, c_ulonglong, c_void, CStr};

type Dev = *mut c_void;
type Ret = c_int;

const OK: Ret = 0;
const INVALID_ARGUMENT: Ret = 2;

#[repr(C)]
#[derive(Clone, Copy)]
struct PciInfo {
    bus_id_legacy: [c_char; 16],
    domain: c_uint,
    bus: c_uint,
    device: c_uint,
    pci_device_id: c_uint,
    pci_subsystem_id: c_uint,
    bus_id: [c_char; 32],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Utilization {
    gpu: c_uint,
    memory: c_uint,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Memory {
    total: c_ulonglong,
    free: c_ulonglong,
    used: c_ulonglong,
}

/// Same reading with what the driver reserves for itself apart; in the first version it counts as used.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Memory2 {
    version: c_uint,
    total: c_ulonglong,
    reserved: c_ulonglong,
    free: c_ulonglong,
    used: c_ulonglong,
}

const MEMORY2: c_uint = std::mem::size_of::<Memory2>() as c_uint | 2 << 24;

/// Declares the table of optional functions: an old driver without one symbol only loses that feature.
macro_rules! table {
    ($( $field:ident : $sym:literal => fn($($a:ty),*) ),* $(,)?) => {
        struct Fns { $( $field: Option<Symbol<unsafe extern "C" fn($($a),*) -> Ret>>, )* }
        impl Fns {
            unsafe fn load(lib: &Library) -> Self {
                Self { $( $field: lib.get(concat!($sym, "\0").as_bytes()).ok(), )* }
            }
        }
    };
}

table! {
    init: "nvmlInit_v2" => fn(),
    shutdown: "nvmlShutdown" => fn(),
    driver_version: "nvmlSystemGetDriverVersion" => fn(*mut c_char, c_uint),
    count: "nvmlDeviceGetCount_v2" => fn(*mut c_uint),
    by_index: "nvmlDeviceGetHandleByIndex_v2" => fn(c_uint, *mut Dev),
    name: "nvmlDeviceGetName" => fn(Dev, *mut c_char, c_uint),
    pci: "nvmlDeviceGetPciInfo_v3" => fn(Dev, *mut PciInfo),
    temperature: "nvmlDeviceGetTemperature" => fn(Dev, c_int, *mut c_uint),
    threshold: "nvmlDeviceGetTemperatureThreshold" => fn(Dev, c_int, *mut c_uint),
    utilization: "nvmlDeviceGetUtilizationRates" => fn(Dev, *mut Utilization),
    enc_util: "nvmlDeviceGetEncoderUtilization" => fn(Dev, *mut c_uint, *mut c_uint),
    dec_util: "nvmlDeviceGetDecoderUtilization" => fn(Dev, *mut c_uint, *mut c_uint),
    clock: "nvmlDeviceGetClockInfo" => fn(Dev, c_int, *mut c_uint),
    max_clock: "nvmlDeviceGetMaxClockInfo" => fn(Dev, c_int, *mut c_uint),
    power: "nvmlDeviceGetPowerUsage" => fn(Dev, *mut c_uint),
    enforced_limit: "nvmlDeviceGetEnforcedPowerLimit" => fn(Dev, *mut c_uint),
    limit: "nvmlDeviceGetPowerManagementLimit" => fn(Dev, *mut c_uint),
    limit_default: "nvmlDeviceGetPowerManagementDefaultLimit" => fn(Dev, *mut c_uint),
    limit_range: "nvmlDeviceGetPowerManagementLimitConstraints" => fn(Dev, *mut c_uint, *mut c_uint),
    set_limit: "nvmlDeviceSetPowerManagementLimit" => fn(Dev, c_uint),
    num_fans: "nvmlDeviceGetNumFans" => fn(Dev, *mut c_uint),
    fan: "nvmlDeviceGetFanSpeed_v2" => fn(Dev, c_uint, *mut c_uint),
    set_fan: "nvmlDeviceSetFanSpeed_v2" => fn(Dev, c_uint, c_uint),
    default_fan: "nvmlDeviceSetDefaultFanSpeed_v2" => fn(Dev, c_uint),
    fan_range: "nvmlDeviceGetMinMaxFanSpeed" => fn(Dev, *mut c_uint, *mut c_uint),
    lock_clocks: "nvmlDeviceSetGpuLockedClocks" => fn(Dev, c_uint, c_uint),
    unlock_clocks: "nvmlDeviceResetGpuLockedClocks" => fn(Dev),
    memory: "nvmlDeviceGetMemoryInfo" => fn(Dev, *mut Memory),
    memory2: "nvmlDeviceGetMemoryInfo_v2" => fn(Dev, *mut Memory2),
    bar1: "nvmlDeviceGetBAR1MemoryInfo" => fn(Dev, *mut Memory),
    reasons: "nvmlDeviceGetCurrentClocksThrottleReasons" => fn(Dev, *mut c_ulonglong),
    pcie_gen: "nvmlDeviceGetCurrPcieLinkGeneration" => fn(Dev, *mut c_uint),
    pcie_width: "nvmlDeviceGetCurrPcieLinkWidth" => fn(Dev, *mut c_uint),
    pcie_max_gen: "nvmlDeviceGetMaxPcieLinkGeneration" => fn(Dev, *mut c_uint),
    pcie_max_width: "nvmlDeviceGetMaxPcieLinkWidth" => fn(Dev, *mut c_uint),
    pcie_gpu_gen: "nvmlDeviceGetGpuMaxPcieLinkGeneration" => fn(Dev, *mut c_uint),
    arch: "nvmlDeviceGetArchitecture" => fn(Dev, *mut c_uint),
    bus_width: "nvmlDeviceGetMemoryBusWidth" => fn(Dev, *mut c_uint),
    cores: "nvmlDeviceGetNumGpuCores" => fn(Dev, *mut c_uint),
    vbios: "nvmlDeviceGetVbiosVersion" => fn(Dev, *mut c_char, c_uint),
    cuda_version: "nvmlSystemGetCudaDriverVersion_v2" => fn(*mut c_int),
    cuda_compute: "nvmlDeviceGetCudaComputeCapability" => fn(Dev, *mut c_int, *mut c_int),
}

pub struct Nvml {
    f: Fns,
    devices: Vec<(Dev, u32)>,
    _lib: Library,
}

// SAFETY: NVML is thread-safe by contract and the handles are global to the process.
unsafe impl Send for Nvml {}
unsafe impl Sync for Nvml {}

#[derive(Clone, Copy, Debug, Default)]
pub struct PowerLimits {
    pub current_w: f64,
    pub default_w: Option<f64>,
    /// Range accepted for changes. `None` when the manufacturer blocks the setting, which is common on laptops.
    pub range_w: Option<(f64, f64)>,
}

pub mod clock {
    pub const GRAPHICS: i32 = 0;
    pub const MEMORY: i32 = 2;
    pub const VIDEO: i32 = 3;
}

/// Bits of `nvmlClocksEventReasons`.
pub mod reason {
    pub const IDLE: u64 = 0x1;
    pub const APP_CLOCKS: u64 = 0x2;
    pub const SW_POWER_CAP: u64 = 0x4;
    pub const HW_SLOWDOWN: u64 = 0x8;
    pub const SYNC_BOOST: u64 = 0x10;
    pub const SW_THERMAL: u64 = 0x20;
    pub const HW_THERMAL: u64 = 0x40;
    pub const HW_POWER_BRAKE: u64 = 0x80;
    pub const DISPLAY_CLOCK: u64 = 0x100;
    pub const BOARD_LIMIT: u64 = 0x200;
    pub const RELIABILITY: u64 = 0x400;
}

fn cstr(buf: &[c_char]) -> String {
    // SAFETY: NVML's functions always end the string with a zero; we guarantee the last byte.
    unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned()
}

impl Nvml {
    /// `None` when there is no NVIDIA driver.
    pub fn load() -> Option<Self> {
        unsafe {
            let lib = system_dll("nvml.dll").or_else(|| {
                // Old drivers.
                Library::new(folders::program_files()?.join(r"NVIDIA Corporation\NVSMI\nvml.dll")).ok()
            })?;
            let f = Fns::load(&lib);
            if f.init.as_ref()?() != OK {
                return None;
            }
            let mut n = 0;
            f.count.as_ref()?(&mut n);
            let mut devices = vec![];
            for i in 0..n {
                let mut d: Dev = std::ptr::null_mut();
                if f.by_index.as_ref()?(i, &mut d) != OK {
                    continue;
                }
                let mut p: PciInfo = std::mem::zeroed();
                let bus = match f.pci.as_ref() {
                    Some(pci) if pci(d, &mut p) == OK => p.bus,
                    _ => u32::MAX,
                };
                devices.push((d, bus));
            }
            Some(Self { f, devices, _lib: lib })
        }
    }

    pub fn count(&self) -> usize {
        self.devices.len()
    }

    /// NVML index of the card on a PCI bus.
    pub fn index_by_bus(&self, bus: u32) -> Option<usize> {
        self.devices.iter().position(|d| d.1 == bus)
    }

    pub fn driver_version(&self) -> Option<String> {
        let mut b = [0 as c_char; 81];
        let f = self.f.driver_version.as_ref()?;
        (unsafe { f(b.as_mut_ptr(), 80) } == OK).then(|| cstr(&b))
    }

    pub fn name(&self, i: usize) -> Option<String> {
        self.text(i, &self.f.name)
    }
    pub fn vbios(&self, i: usize) -> Option<String> {
        self.text(i, &self.f.vbios)
    }

    fn text(
        &self,
        i: usize,
        f: &Option<Symbol<unsafe extern "C" fn(Dev, *mut c_char, c_uint) -> Ret>>,
    ) -> Option<String> {
        let mut b = [0 as c_char; 129];
        let f = f.as_ref()?;
        (unsafe { f(self.devices.get(i)?.0, b.as_mut_ptr(), 128) } == OK).then(|| cstr(&b))
    }

    fn uint(&self, i: usize, f: &Option<Symbol<unsafe extern "C" fn(Dev, *mut c_uint) -> Ret>>) -> Option<u32> {
        let mut v = 0;
        let f = f.as_ref()?;
        (unsafe { f(self.devices.get(i)?.0, &mut v) } == OK).then_some(v)
    }

    pub fn temperature(&self, i: usize) -> Option<f64> {
        let mut v = 0;
        let f = self.f.temperature.as_ref()?;
        (unsafe { f(self.devices.get(i)?.0, 0, &mut v) } == OK).then_some(v as f64)
    }

    /// Threshold in °C: 0 = shutdown, 1 = slowdown, 3 = GPU maximum.
    pub fn threshold(&self, i: usize, kind: i32) -> Option<f64> {
        let mut v = 0;
        let f = self.f.threshold.as_ref()?;
        (unsafe { f(self.devices.get(i)?.0, kind, &mut v) } == OK && v > 0).then_some(v as f64)
    }

    /// (core %, memory controller %)
    pub fn utilization(&self, i: usize) -> Option<(f64, f64)> {
        let mut u = Utilization::default();
        let f = self.f.utilization.as_ref()?;
        (unsafe { f(self.devices.get(i)?.0, &mut u) } == OK).then_some((u.gpu as f64, u.memory as f64))
    }

    /// (encoder %, decoder %)
    pub fn video_utilization(&self, i: usize) -> Option<(f64, f64)> {
        let d = self.devices.get(i)?.0;
        let (mut e, mut dc, mut p) = (0, 0, 0);
        unsafe {
            (self.f.enc_util.as_ref()?(d, &mut e, &mut p) == OK && self.f.dec_util.as_ref()?(d, &mut dc, &mut p) == OK)
                .then_some((e as f64, dc as f64))
        }
    }

    pub fn clock(&self, i: usize, kind: i32) -> Option<f64> {
        let mut v = 0;
        let f = self.f.clock.as_ref()?;
        (unsafe { f(self.devices.get(i)?.0, kind, &mut v) } == OK).then_some(v as f64)
    }
    pub fn max_clock(&self, i: usize, kind: i32) -> Option<f64> {
        let mut v = 0;
        let f = self.f.max_clock.as_ref()?;
        (unsafe { f(self.devices.get(i)?.0, kind, &mut v) } == OK).then_some(v as f64)
    }

    pub fn power_w(&self, i: usize) -> Option<f64> {
        self.uint(i, &self.f.power).map(|v| v as f64 / 1000.0)
    }
    pub fn enforced_limit_w(&self, i: usize) -> Option<f64> {
        self.uint(i, &self.f.enforced_limit).map(|v| v as f64 / 1000.0)
    }

    pub fn power_limits(&self, i: usize) -> Option<PowerLimits> {
        let d = self.devices.get(i)?.0;
        let w = |mw: c_uint| mw as f64 / 1000.0;
        let (mut lo, mut hi) = (0, 0);
        let ranged = self.f.limit_range.as_ref().is_some_and(|f| unsafe { f(d, &mut lo, &mut hi) } == OK) && hi > lo;
        let read = |f| self.uint(i, f).filter(|v| *v > 0).map(w);
        // Cards locked by the manufacturer still report the range, but not the configurable limit: only the effective
        // one.
        let configured = read(&self.f.limit);
        Some(PowerLimits {
            current_w: configured.or_else(|| read(&self.f.enforced_limit))?,
            default_w: read(&self.f.limit_default),
            range_w: configured.filter(|_| ranged).map(|_| (w(lo), w(hi))),
        })
    }

    pub fn set_power_limit(&self, i: usize, watts: f64) -> Res<()> {
        let (d, f) = self.target(i, &self.f.set_limit)?;
        check(unsafe { f(d, (watts * 1000.0).round() as c_uint) }, Key::nvidia_set_power)
    }

    /// Keeps the core from going past `mhz`. Goes back to normal with [`Nvml::unlock_clocks`] or when the PC restarts.
    pub fn limit_clock(&self, i: usize, mhz: f64) -> Res<()> {
        let (d, f) = self.target(i, &self.f.lock_clocks)?;
        let max = mhz.round() as c_uint;
        // A minimum of zero lets the card save energy while idle. The documentation doesn't guarantee that it will be
        // accepted; in that case, the most common idle clock is used.
        let r = match unsafe { f(d, 0, max) } {
            INVALID_ARGUMENT => unsafe { f(d, 210.min(max), max) },
            r => r,
        };
        check(r, Key::nvidia_set_clock)
    }
    pub fn unlock_clocks(&self, i: usize) -> Res<()> {
        let (d, f) = self.target(i, &self.f.unlock_clocks)?;
        check(unsafe { f(d) }, Key::nvidia_free_clock)
    }
    pub fn can_limit_clock(&self) -> bool {
        self.f.lock_clocks.is_some() && self.f.unlock_clocks.is_some()
    }

    pub fn fan_count(&self, i: usize) -> u32 {
        self.uint(i, &self.f.num_fans).unwrap_or(0)
    }
    pub fn fan_percent(&self, i: usize, fan: u32) -> Option<f64> {
        let mut v = 0;
        let f = self.f.fan.as_ref()?;
        (unsafe { f(self.devices.get(i)?.0, fan, &mut v) } == OK).then_some(v as f64)
    }
    pub fn set_fan(&self, i: usize, fan: u32, percent: f64) -> Res<()> {
        let (d, f) = self.target(i, &self.f.set_fan)?;
        check(unsafe { f(d, fan, percent.clamp(0.0, 100.0).round() as c_uint) }, Key::nvidia_set_fan)
    }
    pub fn reset_fan(&self, i: usize, fan: u32) -> Res<()> {
        let (d, f) = self.target(i, &self.f.default_fan)?;
        check(unsafe { f(d, fan) }, Key::nvidia_free_fan)
    }
    pub fn can_set_fan(&self) -> bool {
        self.f.set_fan.is_some() && self.f.default_fan.is_some()
    }
    /// Range (%) accepted by the card. Many don't spin below 30%.
    pub fn fan_range(&self, i: usize) -> Option<(f64, f64)> {
        let (mut lo, mut hi) = (0, 0);
        let f = self.f.fan_range.as_ref()?;
        (unsafe { f(self.devices.get(i)?.0, &mut lo, &mut hi) } == OK && hi > lo).then_some((lo as f64, hi as f64))
    }

    fn target<'a, F>(&'a self, i: usize, f: &'a Option<Symbol<F>>) -> Res<(Dev, &'a Symbol<F>)> {
        let d = self.devices.get(i).ok_or_else(|| ApiError::invalid(msg::gpu_not_found()))?;
        let f = f.as_ref().ok_or_else(|| ApiError::unsupported(msg::nvidia_no_control()))?;
        Ok((d.0, f))
    }

    /// (used, total) in bytes. Old drivers, before the 510, also count what they reserve as used.
    pub fn memory(&self, i: usize) -> Option<(f64, f64)> {
        let d = self.devices.get(i)?.0;
        if let Some(f) = self.f.memory2.as_ref() {
            let mut m = Memory2 { version: MEMORY2, ..Default::default() };
            if unsafe { f(d, &mut m) } == OK && m.total > 0 {
                return Some((m.used as f64, m.total as f64));
            }
        }
        let mut m = Memory::default();
        let f = self.f.memory.as_ref()?;
        (unsafe { f(d, &mut m) } == OK).then_some((m.used as f64, m.total as f64))
    }

    /// Size of the BAR1 window in bytes. With Resizable BAR active it covers the whole VRAM.
    pub fn bar1_total(&self, i: usize) -> Option<f64> {
        let mut m = Memory::default();
        let f = self.f.bar1.as_ref()?;
        (unsafe { f(self.devices.get(i)?.0, &mut m) } == OK && m.total > 0).then_some(m.total as f64)
    }

    pub fn throttle_reasons(&self, i: usize) -> Option<u64> {
        let mut v = 0;
        let f = self.f.reasons.as_ref()?;
        (unsafe { f(self.devices.get(i)?.0, &mut v) } == OK).then_some(v)
    }

    /// (current generation, current lanes, highest generation, highest lanes)
    pub fn pcie(&self, i: usize) -> Option<(u32, u32, u32, u32)> {
        Some((
            self.uint(i, &self.f.pcie_gen)?,
            self.uint(i, &self.f.pcie_width)?,
            self.uint(i, &self.f.pcie_gpu_gen).or_else(|| self.uint(i, &self.f.pcie_max_gen))?,
            self.uint(i, &self.f.pcie_max_width)?,
        ))
    }

    pub fn architecture(&self, i: usize) -> Option<&'static str> {
        Some(match self.uint(i, &self.f.arch)? {
            2 => "Kepler",
            3 => "Maxwell",
            4 => "Pascal",
            5 => "Volta",
            6 => "Turing",
            7 => "Ampere",
            8 => "Ada Lovelace",
            9 => "Hopper",
            10 => "Blackwell",
            13 => "Rubin",
            _ => return None,
        })
    }
    pub fn bus_width(&self, i: usize) -> Option<u32> {
        self.uint(i, &self.f.bus_width).filter(|v| *v > 0)
    }
    pub fn cores(&self, i: usize) -> Option<u32> {
        self.uint(i, &self.f.cores).filter(|v| *v > 0)
    }

    /// Newest CUDA that this driver runs, as (13, 1).
    pub fn cuda_version(&self) -> Option<(u32, u32)> {
        let mut v = 0;
        let f = self.f.cuda_version.as_ref()?;
        // 13010 = 13.1
        (unsafe { f(&mut v) } == OK && v > 0).then_some((v as u32 / 1000, v as u32 % 1000 / 10))
    }

    /// Generation of the CUDA cores, as (8, 6). Programs say which ones they were built for.
    pub fn cuda_compute(&self, i: usize) -> Option<(u32, u32)> {
        let (mut major, mut minor) = (0, 0);
        let f = self.f.cuda_compute.as_ref()?;
        let r = unsafe { f(self.devices.get(i)?.0, &mut major, &mut minor) };
        (r == OK && major > 0).then_some((major as u32, minor as u32))
    }

    /// Highest bandwidth of the video memory, in GB/s: the memory clock counts twice per cycle.
    pub fn bandwidth(&self, i: usize) -> Option<f64> {
        let (mhz, bits) = (self.max_clock(i, clock::MEMORY)?, self.bus_width(i)?);
        Some(mhz * 2.0 * bits as f64 / 8.0 / 1000.0).filter(|v| *v > 0.0)
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        if let Some(f) = &self.f.shutdown {
            unsafe { f() };
        }
    }
}

fn check(r: Ret, what: Key) -> Res<()> {
    match r {
        OK => Ok(()),
        3 => Err(ApiError::unsupported(msg::nvidia_locked(what))),
        4 => Err(ApiError::denied(what)),
        INVALID_ARGUMENT => Err(ApiError::invalid(msg::nvidia_out_of_range(what))),
        15 => Err(ApiError::new(msg::nvidia_unplugged(what))),
        c => Err(ApiError::new(msg::nvidia_failed(what, c))),
    }
}

/// "32.0.15.8142" → "581.42": the last five digits form the version that NVIDIA publishes.
pub fn public_version(v: &str) -> Option<String> {
    let d: String = v.chars().filter(char::is_ascii_digit).collect();
    let t = d.get(d.len().checked_sub(5)?..)?;
    Some(format!("{}.{}", t[..3].trim_start_matches('0'), &t[3..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_version_of_the_driver() {
        assert_eq!(public_version("32.0.15.8142").as_deref(), Some("581.42"));
        assert_eq!(public_version("31.0.15.5222").as_deref(), Some("552.22"));
        assert_eq!(public_version("9.1"), None);
    }
}
