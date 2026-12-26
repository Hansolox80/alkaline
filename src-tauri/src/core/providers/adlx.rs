//! Tuning of AMD cards through ADLX (`amdadlx64.dll`), loaded at run time.
//!
//! ADLX exposes objects with a virtual table, like COM. The positions come from the official C headers of the SDK
//! (GPUOpen-LibrariesAndSDKs/ADLX); the methods used here exist since version 1.0.

use crate::core::error::{ApiError, Res};
use crate::core::win::{system_dll, wide};
use crate::i18n::msg;
use libloading::os::windows::Library;
use serde::{Deserialize, Serialize};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::ptr::null_mut;

type Obj = *mut c_void;

/// Minimum version requested from the driver: 1.0.0.0.
const VERSION: u64 = 1 << 48;

/// Calls the method at position `$slot` of the virtual table of `$obj`.
macro_rules! call {
    ($obj:expr, $slot:expr, ($($t:ty),*) $(, $a:expr)*) => {{
        let this: Obj = $obj;
        let table = *(this as *const *const *const c_void);
        // SAFETY: the position and the signature are the ones the SDK declares for this interface.
        let f: unsafe extern "system" fn(Obj $(, $t)*) -> c_int = std::mem::transmute(*table.add($slot));
        f(this $(, $a)*)
    }};
}

/// Object with a reference count (`IADLXInterface`).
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

/// Receives an object through an output pointer.
fn out(f: impl FnOnce(*mut Obj) -> c_int) -> Res<Ref> {
    let mut o: Obj = null_mut();
    check(f(&mut o))?;
    if o.is_null() {
        return Err(ApiError::unsupported(msg::amd_no_control()));
    }
    Ok(Ref(o))
}

fn check(r: c_int) -> Res<()> {
    match r {
        // OK, already enabled, already initialized.
        0..=2 => Ok(()),
        12 => Err(ApiError::unsupported(msg::amd_unsupported())),
        14 => Err(ApiError::new(msg::amd_asleep())),
        18 => Err(ApiError::new(msg::amd_other_tuning())),
        c => Err(ApiError::new(msg::amd_refused(c))),
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct IntRange {
    min: c_int,
    max: c_int,
    step: c_int,
}

/// Original fan curve, kept to be given back at the end.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FanState {
    /// (temperature, %)
    points: Vec<(i32, i32)>,
    zero_rpm: Option<bool>,
}

#[cfg(test)]
impl FanState {
    pub fn for_test(percent: i32) -> Self {
        Self { points: vec![(50, percent)], zero_rpm: None }
    }
}

pub struct Adlx {
    gpus: Vec<(String, Ref)>,
    tuning: Option<Ref>,
    terminate: Option<unsafe extern "C" fn() -> c_int>,
    _lib: Library,
}

// SAFETY: ADLX accepts calls from any thread; whoever holds the object serializes the access.
unsafe impl Send for Adlx {}
unsafe impl Sync for Adlx {}

impl Adlx {
    /// `None` without an AMD driver or with a driver older than ADLX (2022).
    pub fn load() -> Option<Self> {
        unsafe {
            let lib = system_dll("amdadlx64.dll")?;
            let init: unsafe extern "C" fn(u64, *mut Obj) -> c_int = *lib.get(b"ADLXInitialize\0").ok()?;
            let terminate = lib.get(b"ADLXTerminate\0").ok().map(|f| *f);
            let mut system: Obj = null_mut();
            if check(init(VERSION, &mut system)).is_err() || system.is_null() {
                return None;
            }
            // From here on `Drop` shuts ADLX down, also on early exits.
            let mut a = Self { gpus: vec![], tuning: None, terminate, _lib: lib };
            // `IADLXSystem` has no reference count; that's why it doesn't go through `Ref`.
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

    /// Position of the card by the Windows instance ID (`PCI\VEN_1002&DEV_...`).
    pub fn index_of(&self, instance_id: &str) -> Option<usize> {
        self.gpus.iter().position(|g| same_device(&g.0, instance_id))
    }

    /// `supported` and `get` are the positions of `IADLXGPUTuningServices`.
    fn feature(&self, i: usize, supported: usize, get: usize, iid: &str) -> Res<Ref> {
        let none = || ApiError::unsupported(msg::amd_unsupported());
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

    /// (minimum, maximum, current, default), in % relative to the factory limit.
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
            return Err(ApiError::unsupported(msg::amd_power_fixed()));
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

    /// Range (%) accepted by the fan.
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

    /// Fixed speed: every point of the card's curve gets the same value.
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
        // The objects have to be released before the library shuts down.
        self.gpus.clear();
        self.tuning = None;
        if let Some(f) = self.terminate {
            unsafe { f() };
        }
    }
}

/// ADLX may change the separators of the ID; compares only letters and digits.
fn same_device(a: &str, b: &str) -> bool {
    let clean = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase();
    let (a, b) = (clean(a), clean(b));
    !a.is_empty() && (a == b || a.starts_with(&b) || b.starts_with(&a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_device_ids() {
        let id = r"PCI\VEN_1002&DEV_73BF&SUBSYS_0E3A1002&REV_C1\6&2A7B4F&0&00000019";
        assert!(same_device(id, &id.replace('\\', "#").to_lowercase()));
        assert!(same_device(r"PCI\VEN_1002&DEV_73BF&SUBSYS_0E3A1002&REV_C1", id));
        assert!(!same_device(r"PCI\VEN_1002&DEV_744C&SUBSYS_0E3A1002&REV_C1", id));
        assert!(!same_device("", id));
    }

    /// Pretend object with the same layout as ADLX: checks `call!` and the reference count.
    #[test]
    fn virtual_table_and_reference_count() {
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
    fn without_an_amd_driver_nothing_breaks() {
        assert!(Adlx::load().is_none());
    }
}
