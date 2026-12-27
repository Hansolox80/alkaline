//! GPU data that Windows itself keeps (the same as Task Manager's). It works for any manufacturer.

use std::time::{Duration, Instant};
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
    query_from(a, kind, T::default())
}

/// The same when the question comes inside the data.
fn query_from<T>(a: &Adapter, kind: KMTQUERYADAPTERINFOTYPE, mut data: T) -> Option<T> {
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

/// What the graphics kernel counts for a card, whoever made it. Asking doesn't wake it up.
fn statistics(
    luid: LUID,
    kind: D3DKMT_QUERYSTATISTICS_TYPE,
    of: D3DKMT_QUERYSTATISTICS_0,
) -> Option<D3DKMT_QUERYSTATISTICS_RESULT> {
    let mut q = D3DKMT_QUERYSTATISTICS { Type: kind, AdapterLuid: luid, Anonymous: of, ..Default::default() };
    // The answer comes in the same structure, even though the header calls it an input.
    unsafe { D3DKMTQueryStatistics(&raw mut q) }.is_ok().then_some(q.QueryResult)
}

/// How long the engine has worked since Windows started, in units of 100 ns.
fn ran(luid: LUID, engine: u32) -> Option<u64> {
    let of = D3DKMT_QUERYSTATISTICS_0 { QueryNode: D3DKMT_QUERYSTATISTICS_QUERY_NODE { NodeId: engine } };
    let r = statistics(luid, D3DKMT_QUERYSTATISTICS_NODE, of)?;
    Some(unsafe { r.NodeInformation }.GlobalInformation.RunningTime as u64)
}

/// The load of a card and the memory in use, from what Windows counts. The performance counters have the same, but one
/// for each engine of each program: hundreds of them to add up.
pub struct Meter {
    luid: LUID,
    /// For each engine, whether it decodes, encodes or processes video.
    video: Vec<bool>,
    /// How long each one had worked at the last look.
    ran: Vec<u64>,
    looked: Option<Instant>,
    segments: u32,
}

impl Meter {
    pub fn new(luid: LUID) -> Option<Self> {
        const VIDEO: [DXGK_ENGINE_TYPE; 4] = [
            DXGK_ENGINE_TYPE_VIDEO_DECODE,
            DXGK_ENGINE_TYPE_VIDEO_ENCODE,
            DXGK_ENGINE_TYPE_VIDEO_PROCESSING,
            // Decodes and encodes, on newer cards.
            DXGK_ENGINE_TYPE(9),
        ];
        let all = statistics(luid, D3DKMT_QUERYSTATISTICS_ADAPTER, Default::default())?;
        let all = unsafe { all.AdapterInformation };
        let a = open(luid)?;
        let is_video = |n| {
            let ask = D3DKMT_NODEMETADATA { NodeOrdinalAndAdapterIndex: n, ..Default::default() };
            let m = query_from(&a, KMTQAITYPE_NODEMETADATA, ask);
            m.is_some_and(|m| VIDEO.contains(&{ m.NodeData.EngineType }))
        };
        let video: Vec<bool> = (0..all.NodeCount).map(is_video).collect();
        (!video.is_empty()).then(|| Self::of(luid, video, all.NbSegments))
    }

    fn of(luid: LUID, video: Vec<bool>, segments: u32) -> Self {
        Self { luid, ran: vec![0; video.len()], video, looked: None, segments }
    }

    /// The busiest engine and the busiest one of video since the last look, in %, like Task Manager. The first look has
    /// nothing to compare with.
    pub fn load(&mut self) -> Option<(f64, f64)> {
        let luid = self.luid;
        self.step(Instant::now(), |n| ran(luid, n as u32))
    }

    fn step(&mut self, now: Instant, ran: impl Fn(usize) -> Option<u64>) -> Option<(f64, f64)> {
        /// The slowest pace is 10 s. More than this and the PC, or the card, was sleeping.
        const LONG: Duration = Duration::from_secs(15);
        let passed = self.looked.replace(now).map(|t| now - t).filter(|d| (1..LONG.as_nanos()).contains(&d.as_nanos()));
        let (mut load, mut video) = (0.0f64, 0.0f64);
        for (n, before) in self.ran.iter_mut().enumerate() {
            let Some(total) = ran(n) else {
                self.looked = None;
                return None;
            };
            let worked = total.saturating_sub(std::mem::replace(before, total));
            // 100 ns out of so many ns, in %.
            let share = passed.map_or(0.0, |d| (worked as f64 * 1e4 / d.as_nanos() as f64).min(100.0));
            load = load.max(share);
            if self.video[n] {
                video = video.max(share);
            }
        }
        passed.map(|_| (load, video))
    }

    /// Memory of the card in use, and the memory of the PC that it borrows, in bytes.
    pub fn memory(&self) -> Option<(f64, f64)> {
        let (mut own, mut borrowed) = (0, 0);
        for id in 0..self.segments {
            let of = D3DKMT_QUERYSTATISTICS_0 { QuerySegment: D3DKMT_QUERYSTATISTICS_QUERY_SEGMENT { SegmentId: id } };
            let s = unsafe { statistics(self.luid, D3DKMT_QUERYSTATISTICS_SEGMENT, of)?.SegmentInformation };
            *(if s.Aperture != 0 { &mut borrowed } else { &mut own }) += s.BytesResident;
        }
        Some((own as f64, borrowed as f64))
    }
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

    /// Two engines for 3D and one for video, seen three times: at the start, 1 s later and 10 min after the PC slept.
    #[test]
    fn the_load_is_the_one_of_the_busiest_engine() {
        let mut m = Meter::of(LUID::default(), vec![false, false, true], 0);
        let t = Instant::now();
        let ms = |n: u64| Some(n * 10_000);
        let mut look = |after, ran: [Option<u64>; 3]| m.step(t + Duration::from_secs(after), |n| ran[n]);
        assert_eq!(look(0, [ms(900), ms(50), ms(7)]), None, "one look says nothing");
        assert_eq!(look(1, [ms(1150), ms(600), ms(127)]), Some((55.0, 12.0)));
        assert_eq!(look(2, [ms(2400), ms(600), ms(127)]), Some((100.0, 0.0)), "never more than all of the time");
        assert_eq!(look(600, [ms(2500), ms(600), ms(127)]), None, "an average of 10 min isn't the load of now");
        assert_eq!(look(601, [ms(2600), None, ms(127)]), None, "a card that stopped answering");
    }

    /// On a real PC every card that is awake answers, without Administrator. The one that Windows makes up when there is no
    /// driver, as in a virtual machine, has nothing to count.
    #[test]
    fn windows_counts_the_work_of_every_card() {
        const MICROSOFT: u32 = 0x1414;
        for a in crate::core::providers::gpu::enumerate().into_iter().filter(|a| a.vendor_id != MICROSOFT) {
            let Some(mut m) = Meter::new(a.luid) else { continue };
            assert_eq!(m.load(), None);
            std::thread::sleep(Duration::from_millis(100));
            let (load, video) = m.load().unwrap_or_else(|| panic!("{a:?} doesn't answer"));
            assert!((0.0..=100.0).contains(&load) && (0.0..=load).contains(&video), "{}: {load} {video}", a.name);
            let (own, borrowed) = m.memory().unwrap();
            assert!(own + borrowed > 0.0 && own <= a.dedicated_bytes as f64, "{}: {own} {borrowed}", a.name);
        }
    }

    #[test]
    fn adapter_type_bits() {
        assert!(decode_kind(0b1000100).indirect);
        assert!(decode_kind(0b1000100).software);
        assert!(decode_kind(0b0010011).hybrid_discrete);
        assert!(!decode_kind(0b0010011).hybrid_integrated);
    }
}
