//! Ajustes de placas AMD via ADLX (`amdadlx64.dll`), carregada em tempo de execução.
//!
//! A ADLX expõe objetos com tabela virtual, como o COM. As posições vêm dos cabeçalhos C oficiais do SDK
//! (GPUOpen-LibrariesAndSDKs/ADLX); os métodos usados existem desde a versão 1.0.

use crate::core::error::{ApiError, Res};
use crate::core::win::wide;
use libloading::os::windows::Library;
use serde::{Deserialize, Serialize};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::ptr::null_mut;

type Obj = *mut c_void;

/// Versão mínima pedida ao driver: 1.0.0.0.
const VERSION: u64 = 1 << 48;

/// Chama o método na posição `$slot` da tabela virtual de `$obj`.
macro_rules! call {
    ($obj:expr, $slot:expr, ($($t:ty),*) $(, $a:expr)*) => {{
        let this: Obj = $obj;
        let table = *(this as *const *const *const c_void);
        // SAFETY: a posição e a assinatura são as declaradas no SDK para esta interface.
        let f: unsafe extern "system" fn(Obj $(, $t)*) -> c_int = std::mem::transmute(*table.add($slot));
        f(this $(, $a)*)
    }};
}

/// Objeto com contagem de referências (`IADLXInterface`).
struct Ref(Obj);

impl Drop for Ref {
    fn drop(&mut self) {
        unsafe {
            call!(self.0, 1, ());
        }
    }
}

impl Ref {
    fn cast(&self, iid: &str) -> Option<Ref> {
        let id = wide(iid);
        out(|p| unsafe { call!(self.0, 2, (*const u16, *mut Obj), id.as_ptr(), p) }).ok()
    }
}

/// Recebe um objeto por ponteiro de saída.
fn out(f: impl FnOnce(*mut Obj) -> c_int) -> Res<Ref> {
    let mut o: Obj = null_mut();
    check(f(&mut o))?;
    if o.is_null() {
        return Err(ApiError::unsupported("O driver AMD não ofereceu este controle."));
    }
    Ok(Ref(o))
}

fn check(r: c_int) -> Res<()> {
    match r {
        // OK, já ativo, já inicializado.
        0..=2 => Ok(()),
        12 => Err(ApiError::unsupported("Esta placa AMD não oferece o controle.")),
        14 => Err(ApiError::new("A GPU AMD está em repouso. Abra um programa que use a placa e tente de novo.")),
        18 => Err(ApiError::new(
            "O AMD Software está com outro ajuste ativo. Restaure o padrão em Desempenho > Ajuste e tente de novo.",
        )),
        c => Err(ApiError::new(format!("O driver AMD recusou o ajuste (ADLX {c})."))),
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct IntRange {
    min: c_int,
    max: c_int,
    step: c_int,
}

/// Curva original da ventoinha, guardada para devolver ao final.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FanState {
    /// (temperatura, %)
    points: Vec<(i32, i32)>,
    zero_rpm: Option<bool>,
}

pub struct Adlx {
    gpus: Vec<(String, Ref)>,
    tuning: Option<Ref>,
    terminate: Option<unsafe extern "C" fn() -> c_int>,
    _lib: Library,
}

// SAFETY: a ADLX aceita chamadas de qualquer thread; o acesso é serializado por quem guarda o objeto.
unsafe impl Send for Adlx {}
unsafe impl Sync for Adlx {}

impl Adlx {
    /// `None` sem driver AMD ou com driver anterior à ADLX (2022).
    pub fn load() -> Option<Self> {
        unsafe {
            let lib = Library::load_with_flags("amdadlx64.dll", 0x800).ok()?;
            let init: unsafe extern "C" fn(u64, *mut Obj) -> c_int = *lib.get(b"ADLXInitialize\0").ok()?;
            let terminate = lib.get(b"ADLXTerminate\0").ok().map(|f| *f);
            let mut system: Obj = null_mut();
            if check(init(VERSION, &mut system)).is_err() || system.is_null() {
                return None;
            }
            // Daqui em diante `Drop` encerra a ADLX, inclusive nas saídas antecipadas.
            let mut a = Self { gpus: vec![], tuning: None, terminate, _lib: lib };
            // `IADLXSystem` não conta referências; por isso não passa por `Ref`.
            a.tuning = out(|p| call!(system, 8, (*mut Obj), p)).ok();
            let list = out(|p| call!(system, 1, (*mut Obj), p)).ok()?;
            for i in 0..call!(list.0, 3, ()) as u32 {
                let Ok(g) = out(|p| call!(list.0, 11, (u32, *mut Obj), i, p)) else { continue };
                let mut s: *const c_char = std::ptr::null();
                if call!(g.0, 9, (*mut *const c_char), &mut s) == 0 && !s.is_null() {
                    a.gpus.push((CStr::from_ptr(s).to_string_lossy().to_uppercase(), g));
                }
            }
            Some(a)
        }
    }

    /// Posição da placa pelo ID de instância do Windows (`PCI\VEN_1002&DEV_...`).
    pub fn index_of(&self, instance_id: &str) -> Option<usize> {
        self.gpus.iter().position(|g| same_device(&g.0, instance_id))
    }

    /// `supported` e `get` são as posições de `IADLXGPUTuningServices`.
    fn feature(&self, i: usize, supported: usize, get: usize, iid: &str) -> Res<Ref> {
        let none = || ApiError::unsupported("Esta placa AMD não oferece o controle.");
        let (t, g) = (self.tuning.as_ref().ok_or_else(none)?, &self.gpus.get(i).ok_or_else(none)?.1);
        let mut ok = 0u8;
        unsafe {
            check(call!(t.0, supported, (Obj, *mut u8), g.0, &mut ok))?;
            if ok == 0 {
                return Err(none());
            }
            out(|p| call!(t.0, get, (Obj, *mut Obj), g.0, p))?.cast(iid).ok_or_else(none)
        }
    }

    fn power(&self, i: usize) -> Res<Ref> {
        self.feature(i, 11, 17, "IADLXManualPowerTuning")
    }

    /// (mínimo, máximo, atual, padrão), em % sobre o limite de fábrica.
    pub fn power_limit(&self, i: usize) -> Res<(f64, f64, f64, f64)> {
        let p = self.power(i)?;
        let (mut r, mut cur, mut def) = (IntRange::default(), 0, 0);
        unsafe {
            check(call!(p.0, 3, (*mut IntRange), &mut r))?;
            check(call!(p.0, 4, (*mut c_int), &mut cur))?;
            if let Some(p1) = p.cast("IADLXManualPowerTuning1") {
                let _ = call!(p1.0, 10, (*mut c_int), &mut def);
            }
        }
        if r.max <= r.min {
            return Err(ApiError::unsupported("O fabricante fixou o limite de energia desta placa."));
        }
        Ok((r.min as f64, r.max as f64, cur as f64, def.clamp(r.min, r.max) as f64))
    }

    pub fn set_power_limit(&self, i: usize, percent: f64) -> Res<()> {
        let p = self.power(i)?;
        unsafe { check(call!(p.0, 5, (c_int), percent.round() as c_int)) }
    }

    fn fan(&self, i: usize) -> Res<Ref> {
        self.feature(i, 10, 16, "IADLXManualFanTuning")
    }

    /// Faixa (%) aceita pela ventoinha.
    pub fn fan_range(&self, i: usize) -> Option<(f64, f64)> {
        let f = self.fan(i).ok()?;
        let (mut speed, mut temp) = (IntRange::default(), IntRange::default());
        let r = unsafe { call!(f.0, 3, (*mut IntRange, *mut IntRange), &mut speed, &mut temp) };
        (r == 0 && speed.max > speed.min).then_some((speed.min as f64, speed.max as f64))
    }

    pub fn fan_state(&self, i: usize) -> Res<FanState> {
        let f = self.fan(i)?;
        let mut s = FanState::default();
        unsafe {
            let list = out(|p| call!(f.0, 4, (*mut Obj), p))?;
            for k in 0..call!(list.0, 3, ()) as u32 {
                let st = out(|p| call!(list.0, 11, (u32, *mut Obj), k, p))?;
                let (mut speed, mut temp) = (0, 0);
                check(call!(st.0, 3, (*mut c_int), &mut speed))?;
                check(call!(st.0, 5, (*mut c_int), &mut temp))?;
                s.points.push((temp, speed));
            }
            let (mut ok, mut on) = (0u8, 0u8);
            if call!(f.0, 8, (*mut u8), &mut ok) == 0 && ok != 0 && call!(f.0, 9, (*mut u8), &mut on) == 0 {
                s.zero_rpm = Some(on != 0);
            }
        }
        Ok(s)
    }

    /// Velocidade fixa: todos os pontos da curva da placa recebem o mesmo valor.
    pub fn set_fan(&self, i: usize, percent: f64) -> Res<()> {
        let (lo, hi) = self.fan_range(i).unwrap_or((0.0, 100.0));
        let v = percent.clamp(lo, hi).round() as c_int;
        self.write_fan(i, Some(false), |_, _| Some(v))
    }

    pub fn restore_fan(&self, i: usize, s: &FanState) -> Res<()> {
        self.write_fan(i, s.zero_rpm, |k, _| s.points.get(k).map(|p| p.1))
    }

    fn write_fan(&self, i: usize, zero_rpm: Option<bool>, speed: impl Fn(usize, c_int) -> Option<c_int>) -> Res<()> {
        let f = self.fan(i)?;
        unsafe {
            let mut ok = 0u8;
            if let Some(on) = zero_rpm {
                if call!(f.0, 8, (*mut u8), &mut ok) == 0 && ok != 0 {
                    check(call!(f.0, 10, (u8), on as u8))?;
                }
            }
            let list = out(|p| call!(f.0, 4, (*mut Obj), p))?;
            for k in 0..call!(list.0, 3, ()) as u32 {
                let st = out(|p| call!(list.0, 11, (u32, *mut Obj), k, p))?;
                let mut cur = 0;
                check(call!(st.0, 3, (*mut c_int), &mut cur))?;
                if let Some(v) = speed(k as usize, cur) {
                    check(call!(st.0, 4, (c_int), v))?;
                }
            }
            let mut bad = 0;
            check(call!(f.0, 6, (Obj, *mut c_int), list.0, &mut bad))?;
            check(call!(f.0, 7, (Obj), list.0))
        }
    }
}

impl Drop for Adlx {
    fn drop(&mut self) {
        // Os objetos precisam ser soltos antes de encerrar a biblioteca.
        self.gpus.clear();
        self.tuning = None;
        if let Some(f) = self.terminate {
            unsafe { f() };
        }
    }
}

/// A ADLX pode trocar os separadores do ID; compara só letras e números.
fn same_device(a: &str, b: &str) -> bool {
    let clean = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase();
    let (a, b) = (clean(a), clean(b));
    !a.is_empty() && (a == b || a.starts_with(&b) || b.starts_with(&a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compara_ids_de_dispositivo() {
        let id = r"PCI\VEN_1002&DEV_73BF&SUBSYS_0E3A1002&REV_C1\6&2A7B4F&0&00000019";
        assert!(same_device(id, &id.replace('\\', "#").to_lowercase()));
        assert!(same_device(r"PCI\VEN_1002&DEV_73BF&SUBSYS_0E3A1002&REV_C1", id));
        assert!(!same_device(r"PCI\VEN_1002&DEV_744C&SUBSYS_0E3A1002&REV_C1", id));
        assert!(!same_device("", id));
    }

    /// Objeto de mentira com a mesma organização da ADLX: confere `call!` e a contagem de referências.
    #[test]
    fn tabela_virtual_e_contagem_de_referencias() {
        #[repr(C)]
        struct Fake {
            table: *const *const c_void,
            refs: i32,
            value: c_int,
        }
        unsafe extern "system" fn release(o: *mut Fake) -> c_int {
            (*o).refs -= 1;
            (*o).refs
        }
        unsafe extern "system" fn get(o: *mut Fake, v: *mut c_int) -> c_int {
            *v = (*o).value;
            0
        }
        unsafe extern "system" fn set(o: *mut Fake, v: c_int) -> c_int {
            (*o).value = v;
            if v > 100 {
                4
            } else {
                0
            }
        }
        let table: [*const c_void; 6] = [
            std::ptr::null(),
            release as *const c_void,
            std::ptr::null(),
            std::ptr::null(),
            get as *const c_void,
            set as *const c_void,
        ];
        let mut f = Fake { table: table.as_ptr(), refs: 1, value: 7 };
        {
            let r = Ref(&mut f as *mut Fake as Obj);
            let mut v = 0;
            unsafe {
                assert!(check(call!(r.0, 4, (*mut c_int), &mut v)).is_ok());
                assert_eq!(v, 7);
                assert!(check(call!(r.0, 5, (c_int), 42)).is_ok());
                assert!(check(call!(r.0, 5, (c_int), 150)).is_err());
            }
        }
        assert_eq!((f.refs, f.value), (0, 150));
    }

    #[test]
    fn sem_driver_amd_nao_quebra() {
        assert!(Adlx::load().is_none());
    }
}
