//! NVIDIA via NVML (`nvml.dll`), carregada em tempo de execução.

use crate::core::error::{ApiError, Res};
use libloading::os::windows::{Library, Symbol};
use std::ffi::{c_char, c_int, c_uint, c_ulonglong, c_void, CStr};

type Dev = *mut c_void;
type Ret = c_int;

const OK: Ret = 0;
const INVALID_ARGUMENT: Ret = 2;
const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;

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

/// Declara a tabela de funções opcionais: driver antigo sem um símbolo só perde aquele recurso.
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
}

pub struct Nvml {
    f: Fns,
    devices: Vec<(Dev, u32)>,
    _lib: Library,
}

// SAFETY: a NVML é thread-safe por contrato e os handles são globais ao processo.
unsafe impl Send for Nvml {}
unsafe impl Sync for Nvml {}

#[derive(Clone, Copy, Debug, Default)]
pub struct PowerLimits {
    pub current_w: f64,
    pub default_w: Option<f64>,
    /// Faixa aceita para alteração. `None` quando o fabricante bloqueia o ajuste, comum em notebooks.
    pub range_w: Option<(f64, f64)>,
}

pub mod clock {
    pub const GRAPHICS: i32 = 0;
    pub const MEMORY: i32 = 2;
    pub const VIDEO: i32 = 3;
}

/// Bits de `nvmlClocksEventReasons`.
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
    // SAFETY: as funções da NVML sempre terminam a string em zero; o último byte é garantido por nós.
    unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned()
}

impl Nvml {
    /// `None` quando não há driver NVIDIA.
    pub fn load() -> Option<Self> {
        unsafe {
            let lib = Library::load_with_flags("nvml.dll", LOAD_LIBRARY_SEARCH_SYSTEM32).ok().or_else(|| {
                let pf = std::env::var("ProgramFiles").ok()?;
                Library::new(format!(r"{pf}\NVIDIA Corporation\NVSMI\nvml.dll")).ok()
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

    /// Índice NVML da placa em um barramento PCI.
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

    /// Limiar em °C: 0 = desligamento, 1 = redução de clock, 3 = máximo da GPU.
    pub fn threshold(&self, i: usize, kind: i32) -> Option<f64> {
        let mut v = 0;
        let f = self.f.threshold.as_ref()?;
        (unsafe { f(self.devices.get(i)?.0, kind, &mut v) } == OK && v > 0).then_some(v as f64)
    }

    /// (núcleo %, controlador de memória %)
    pub fn utilization(&self, i: usize) -> Option<(f64, f64)> {
        let mut u = Utilization::default();
        let f = self.f.utilization.as_ref()?;
        (unsafe { f(self.devices.get(i)?.0, &mut u) } == OK).then_some((u.gpu as f64, u.memory as f64))
    }

    /// (codificador %, decodificador %)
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
        // Placas travadas pelo fabricante ainda informam a faixa, mas não o limite configurável: só o efetivo.
        let configured = read(&self.f.limit);
        Some(PowerLimits {
            current_w: configured.or_else(|| read(&self.f.enforced_limit))?,
            default_w: read(&self.f.limit_default),
            range_w: configured.filter(|_| ranged).map(|_| (w(lo), w(hi))),
        })
    }

    pub fn set_power_limit(&self, i: usize, watts: f64) -> Res<()> {
        let (d, f) = self.target(i, &self.f.set_limit)?;
        check(unsafe { f(d, (watts * 1000.0).round() as c_uint) }, "Alterar o limite de energia")
    }

    /// Impede que o núcleo passe de `mhz`. Volta ao normal com [`Nvml::unlock_clocks`] ou ao reiniciar o PC.
    pub fn limit_clock(&self, i: usize, mhz: f64) -> Res<()> {
        let (d, f) = self.target(i, &self.f.lock_clocks)?;
        let max = mhz.round() as c_uint;
        // O mínimo zero deixa a placa economizar energia quando está ociosa. A documentação não garante que ele seja
        // aceito; nesse caso vale o clock ocioso mais comum.
        let r = match unsafe { f(d, 0, max) } {
            INVALID_ARGUMENT => unsafe { f(d, 210.min(max), max) },
            r => r,
        };
        check(r, "Limitar o clock da GPU")
    }
    pub fn unlock_clocks(&self, i: usize) -> Res<()> {
        let (d, f) = self.target(i, &self.f.unlock_clocks)?;
        check(unsafe { f(d) }, "Liberar o clock da GPU")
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
        check(unsafe { f(d, fan, percent.clamp(0.0, 100.0).round() as c_uint) }, "Controlar a ventoinha da GPU")
    }
    pub fn reset_fan(&self, i: usize, fan: u32) -> Res<()> {
        let (d, f) = self.target(i, &self.f.default_fan)?;
        check(unsafe { f(d, fan) }, "Restaurar a ventoinha da GPU")
    }
    pub fn can_set_fan(&self) -> bool {
        self.f.set_fan.is_some() && self.f.default_fan.is_some()
    }
    /// Faixa (%) aceita pela placa. Muitas não giram abaixo de 30%.
    pub fn fan_range(&self, i: usize) -> Option<(f64, f64)> {
        let (mut lo, mut hi) = (0, 0);
        let f = self.f.fan_range.as_ref()?;
        (unsafe { f(self.devices.get(i)?.0, &mut lo, &mut hi) } == OK && hi > lo).then_some((lo as f64, hi as f64))
    }

    fn target<'a, F>(&'a self, i: usize, f: &'a Option<Symbol<F>>) -> Res<(Dev, &'a Symbol<F>)> {
        let d = self.devices.get(i).ok_or_else(|| ApiError::invalid("GPU não encontrada"))?;
        let f =
            f.as_ref().ok_or_else(|| ApiError::unsupported("O driver NVIDIA instalado não oferece este controle."))?;
        Ok((d.0, f))
    }

    /// (usada, total) em bytes.
    pub fn memory(&self, i: usize) -> Option<(f64, f64)> {
        let mut m = Memory::default();
        let f = self.f.memory.as_ref()?;
        (unsafe { f(self.devices.get(i)?.0, &mut m) } == OK).then_some((m.used as f64, m.total as f64))
    }

    /// Tamanho da janela BAR1 em bytes. Com Resizable BAR ativo ela cobre a VRAM inteira.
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

    /// (geração atual, pistas atuais, geração máxima, pistas máximas)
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
}

impl Drop for Nvml {
    fn drop(&mut self) {
        if let Some(f) = &self.f.shutdown {
            unsafe { f() };
        }
    }
}

fn check(r: Ret, what: &str) -> Res<()> {
    match r {
        OK => Ok(()),
        3 => Err(ApiError::unsupported(format!("{what}: o fabricante bloqueou este controle nesta placa."))),
        4 => Err(ApiError::denied(what)),
        INVALID_ARGUMENT => Err(ApiError::invalid(format!("{what}: valor fora da faixa permitida."))),
        15 => Err(ApiError::new(format!("{what}: a GPU foi desconectada."))),
        c => Err(ApiError::new(format!("{what}: a NVML retornou o erro {c}."))),
    }
}

/// "32.0.15.8142" → "581.42": os cinco últimos dígitos formam a versão que a NVIDIA divulga.
pub fn public_version(v: &str) -> Option<String> {
    let d: String = v.chars().filter(char::is_ascii_digit).collect();
    let t = d.get(d.len().checked_sub(5)?..)?;
    Some(format!("{}.{}", t[..3].trim_start_matches('0'), &t[3..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versao_publica() {
        assert_eq!(public_version("32.0.15.8142").as_deref(), Some("581.42"));
        assert_eq!(public_version("31.0.15.5222").as_deref(), Some("552.22"));
        assert_eq!(public_version("9.1"), None);
    }
}
