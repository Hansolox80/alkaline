//! Complemento da NVML: hotspot, junção da VRAM, tensão e clocks de referência (`nvapi64.dll`).
//!
//! Os identificadores vêm da interface `nvapi_QueryInterface`. Qualquer falha resulta em `None`.

use crate::core::win::system_dll;
use libloading::os::windows::Library;
use std::ffi::{c_int, c_uint, c_void};

type Gpu = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct ThermalSensors {
    version: u32,
    mask: u32,
    reserved: [i32; 8],
    temps: [i32; 32],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VoltRails {
    version: u32,
    a: [u32; 9],
    core_uv: u32,
    b: [u32; 8],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ClockFreqs {
    version: u32,
    kind: u32,
    domains: [[u32; 2]; 32],
}

const fn version<T>(v: u32) -> u32 {
    std::mem::size_of::<T>() as u32 | (v << 16)
}

type FnThermal = unsafe extern "C" fn(Gpu, *mut ThermalSensors) -> c_int;
type FnVolt = unsafe extern "C" fn(Gpu, *mut VoltRails) -> c_int;
type FnClocks = unsafe extern "C" fn(Gpu, *mut ClockFreqs) -> c_int;
type FnU32 = unsafe extern "C" fn(Gpu, *mut u32) -> c_int;

pub struct Nvapi {
    gpus: Vec<Entry>,
    thermal: Option<FnThermal>,
    volt: Option<FnVolt>,
    clocks: Option<FnClocks>,
    ram_type: Option<FnU32>,
    _lib: Library,
}

struct Entry {
    handle: Gpu,
    bus: u32,
    mask: u32,
}

// SAFETY: a NVAPI pode ser chamada de qualquer thread; os handles são globais ao processo.
unsafe impl Send for Nvapi {}
unsafe impl Sync for Nvapi {}

#[derive(Clone, Copy, Debug, Default)]
pub struct ExtraTemps {
    pub hotspot: Option<f64>,
    pub memory: Option<f64>,
}

impl Nvapi {
    pub fn load() -> Option<Self> {
        unsafe {
            let lib = system_dll("nvapi64.dll")?;
            let query: unsafe extern "C" fn(c_uint) -> *const c_void = *lib.get(b"nvapi_QueryInterface\0").ok()?;
            macro_rules! sym {
                ($id:literal, $t:ty) => {{
                    let p = query($id);
                    (!p.is_null()).then(|| std::mem::transmute::<*const c_void, $t>(p))
                }};
            }
            let init = sym!(0x0150_E828, unsafe extern "C" fn() -> c_int)?;
            if init() != 0 {
                return None;
            }
            let enumerate = sym!(0xE5AC_921F, unsafe extern "C" fn(*mut Gpu, *mut u32) -> c_int)?;
            let bus_id = sym!(0x1BE0_B8E5, FnU32)?;
            let mut handles = [std::ptr::null_mut(); 64];
            let mut n = 0;
            if enumerate(handles.as_mut_ptr(), &mut n) != 0 {
                return None;
            }
            let mut s = Self {
                gpus: vec![],
                thermal: sym!(0x65FE_3AAD, FnThermal),
                volt: sym!(0x465F_9BCF, FnVolt),
                clocks: sym!(0xDCB6_16C3, FnClocks),
                ram_type: sym!(0x57F7_CAAC, FnU32),
                _lib: lib,
            };
            for &handle in &handles[..n.min(64) as usize] {
                let mut bus = 0;
                if bus_id(handle, &mut bus) == 0 {
                    s.gpus.push(Entry { handle, bus, mask: 0 });
                }
            }
            Some(s)
        }
    }

    pub fn index_by_bus(&self, bus: u32) -> Option<usize> {
        self.gpus.iter().position(|g| g.bus == bus)
    }

    unsafe fn read_thermal(&self, h: Gpu, mask: u32) -> Option<[i32; 32]> {
        let mut t = ThermalSensors { version: version::<ThermalSensors>(2), mask, reserved: [0; 8], temps: [0; 32] };
        (self.thermal?(h, &mut t) == 0).then_some(t.temps)
    }

    /// `name` define em qual posição cada geração publica a junção da VRAM.
    pub fn temps(&mut self, i: usize, name: &str) -> ExtraTemps {
        let Some(g) = self.gpus.get(i) else {
            return ExtraTemps::default();
        };
        let (h, mut mask) = (g.handle, g.mask);
        if mask == 0 {
            // Descobre quantos sensores a placa aceita: o driver recusa máscaras com bits inexistentes.
            mask =
                (0..32).take_while(|b| unsafe { self.read_thermal(h, 1 << b) }.is_some()).fold(0, |m, b| m | (1 << b));
            self.gpus[i].mask = if mask == 0 { u32::MAX } else { mask };
        }
        if mask == 0 || mask == u32::MAX {
            return ExtraTemps::default();
        }
        let Some(t) = (unsafe { self.read_thermal(h, mask) }) else {
            return ExtraTemps::default();
        };
        pick_temps(&t, name)
    }

    pub fn voltage(&self, i: usize) -> Option<f64> {
        let g = self.gpus.get(i)?;
        let mut v = VoltRails { version: version::<VoltRails>(1), a: [0; 9], core_uv: 0, b: [0; 8] };
        let ok = unsafe { self.volt?(g.handle, &mut v) } == 0;
        (ok && v.core_uv > 0).then_some(v.core_uv as f64 / 1e6)
    }

    /// (núcleo MHz, memória MHz); `kind`: 1 = base, 2 = boost.
    /// Clock de referência do núcleo em MHz. `kind`: 1 = base, 2 = boost.
    pub fn reference_clock(&self, i: usize, kind: u32) -> Option<f64> {
        let g = self.gpus.get(i)?;
        let mut c = ClockFreqs { version: version::<ClockFreqs>(3), kind, domains: [[0; 2]; 32] };
        if unsafe { self.clocks?(g.handle, &mut c) } != 0 {
            c.version = version::<ClockFreqs>(2);
            if unsafe { self.clocks?(g.handle, &mut c) } != 0 {
                return None;
            }
        }
        (c.domains[0][0] & 1 == 1 && c.domains[0][1] > 0).then(|| c.domains[0][1] as f64 / 1000.0)
    }

    pub fn ram_type(&self, i: usize) -> Option<&'static str> {
        let g = self.gpus.get(i)?;
        let mut v = 0;
        if unsafe { self.ram_type?(g.handle, &mut v) } != 0 {
            return None;
        }
        Some(match v {
            7 => "DDR3",
            8 => "GDDR5",
            10 => "GDDR5X",
            12 => "HBM2",
            14 => "GDDR6",
            15 => "GDDR6X",
            _ => return None,
        })
    }
}

fn pick_temps(t: &[i32; 32], name: &str) -> ExtraTemps {
    let at = |i: usize| {
        let v = t[i] as f64 / 256.0;
        (1.0..150.0).contains(&v).then_some(v)
    };
    if name.contains("RTX 50") {
        // A geração 50 deixou de publicar o hotspot.
        ExtraTemps { hotspot: None, memory: at(2) }
    } else if name.contains("RTX 40") {
        ExtraTemps { hotspot: at(1), memory: at(7) }
    } else {
        ExtraTemps { hotspot: at(1), memory: at(9) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tamanhos_das_estruturas_batem_com_o_driver() {
        assert_eq!(std::mem::size_of::<ThermalSensors>(), 168);
        assert_eq!(std::mem::size_of::<VoltRails>(), 0x4C);
        assert_eq!(std::mem::offset_of!(VoltRails, core_uv), 0x28);
        assert_eq!(std::mem::size_of::<ClockFreqs>(), 264);
    }

    #[test]
    fn posicao_dos_sensores_por_geracao() {
        let mut t = [0i32; 32];
        t[1] = 70 * 256;
        t[2] = 60 * 256;
        t[7] = 80 * 256;
        t[9] = 90 * 256;
        assert_eq!(pick_temps(&t, "NVIDIA GeForce RTX 3080").memory, Some(90.0));
        assert_eq!(pick_temps(&t, "NVIDIA GeForce RTX 4070").memory, Some(80.0));
        assert_eq!(pick_temps(&t, "NVIDIA GeForce RTX 5070").hotspot, None);
        t[1] = 0;
        assert_eq!(pick_temps(&t, "NVIDIA GeForce RTX 3080").hotspot, None);
    }
}
