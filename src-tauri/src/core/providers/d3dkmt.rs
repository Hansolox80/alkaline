//! GPU data that Windows itself keeps (the same as Task Manager's). It works for any manufacturer.

use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::LUID;

struct Adapter(u32);
impl Drop for Adapter {
    fn drop(&mut self) {
        unsafe {
            let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: self.0 });
        }
    }
}

fn open(luid: LUID) -> Option<Adapter> {
    let mut o = D3DKMT_OPENADAPTERFROMLUID { AdapterLuid: luid, ..Default::default() };
    unsafe { D3DKMTOpenAdapterFromLuid(&mut o) }.is_ok().then_some(Adapter(o.hAdapter))
}

fn query<T: Default>(a: &Adapter, kind: KMTQUERYADAPTERINFOTYPE) -> Option<T> {
    let mut data = T::default();
    let mut q = D3DKMT_QUERYADAPTERINFO {
        hAdapter: a.0,
        Type: kind,
        pPrivateDriverData: &mut data as *mut T as *mut _,
        PrivateDriverDataSize: std::mem::size_of::<T>() as u32,
    };
    unsafe { D3DKMTQueryAdapterInfo(&mut q) }.is_ok().then_some(data)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Perf {
    pub temp: Option<f64>,
    pub fan_rpm: Option<f64>,
    /// % of the power limit.
    pub power_pct: Option<f64>,
    pub mem_mhz: Option<f64>,
}

/// Driver counters (WDDM 2.4+). Fields at zero mean "the driver doesn't say".
pub fn perf(luid: LUID) -> Option<Perf> {
    let a = open(luid)?;
    let d: D3DKMT_ADAPTER_PERFDATA = query(&a, KMTQAITYPE_ADAPTERPERFDATA)?;
    let some = |v: f64| (v > 0.0).then_some(v);
    Some(Perf {
        temp: some(d.Temperature as f64 / 10.0),
        fan_rpm: some(d.FanRPM as f64),
        power_pct: some(d.Power as f64 / 10.0),
        mem_mhz: some(d.MemoryFrequency as f64 / 1e6),
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AdapterKind {
    pub software: bool,
    pub hybrid_discrete: bool,
    pub hybrid_integrated: bool,
    /// Virtual monitors (Parsec, Spacedesk...).
    pub indirect: bool,
}

pub fn adapter_kind(luid: LUID) -> Option<AdapterKind> {
    let a = open(luid)?;
    let bits: u32 = query(&a, KMTQAITYPE_ADAPTERTYPE)?;
    Some(decode_kind(bits))
}

fn decode_kind(bits: u32) -> AdapterKind {
    let b = |n: u32| bits & (1 << n) != 0;
    AdapterKind { software: b(2), hybrid_discrete: b(4), hybrid_integrated: b(5), indirect: b(6) }
}

/// PCI (bus, device, function)
pub fn pci_address(luid: LUID) -> Option<(u32, u32, u32)> {
    let a = open(luid)?;
    let d: D3DKMT_ADAPTERADDRESS = query(&a, KMTQAITYPE_ADAPTERADDRESS)?;
    Some((d.BusNumber, d.DeviceNumber, d.FunctionNumber))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HwSched {
    pub supported: bool,
    pub enabled: bool,
}

/// Hardware scheduling (HAGS) in use right now, according to the graphics kernel.
pub fn hw_sched(luid: LUID) -> Option<HwSched> {
    let a = open(luid)?;
    let bits: u32 = query(&a, KMTQAITYPE_WDDM_2_7_CAPS)?;
    Some(HwSched { supported: bits & 1 != 0, enabled: bits & 2 != 0 })
}

/// The same for the whole PC: one GPU offering or using the feature is enough.
pub fn hw_sched_any() -> HwSched {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    let mut out = HwSched::default();
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return out };
        for a in (0..).map_while(|i| f.EnumAdapters1(i).ok()) {
            let s = a.GetDesc1().ok().and_then(|d| hw_sched(d.AdapterLuid)).unwrap_or_default();
            out.supported |= s.supported;
            out.enabled |= s.enabled;
        }
    }
    out
}

/// Version of the driver model (WDDM), such as "3.2".
pub fn wddm(luid: LUID) -> Option<String> {
    let a = open(luid)?;
    let v: i32 = query(&a, KMTQAITYPE_DRIVERVERSION)?;
    (v >= 1000).then(|| format!("{}.{}", v / 1000, v % 1000 / 100))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapter_type_bits() {
        assert!(decode_kind(0b1000100).indirect);
        assert!(decode_kind(0b1000100).software);
        assert!(decode_kind(0b0010011).hybrid_discrete);
        assert!(!decode_kind(0b0010011).hybrid_integrated);
    }
}
