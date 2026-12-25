//! Brings together every GPU source for each adapter: DXGI (list), NVML/NVAPI, ADL, D3DKMT and PDH.

use super::adl::Adl;
use super::nvapi::{ExtraTemps, Nvapi};
use super::nvml::{clock, reason, Nvml};
use super::{d3dkmt, Kind, Limit, ProviderState, ProviderStatus, Reading};
use crate::core::pdh::{Counter, Query};
use crate::core::sys::{devices, power};
use crate::core::value::SensorValue;
use crate::core::win::from_wide;
use crate::i18n::{msg, Key, Text};
use serde::Serialize;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::core::GUID;
use windows::Win32::Devices::Properties::{DEVPKEY_Device_Address, DEVPKEY_Device_BusNumber};
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};

const CLASS_DISPLAY: GUID = GUID::from_u128(0x4d36e968_e325_11ce_bfc1_08002be10318);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Vendor {
    Nvidia,
    Amd,
    Intel,
    Other,
}

impl Vendor {
    pub fn from_id(id: u32) -> Self {
        match id {
            0x10DE => Self::Nvidia,
            0x1002 | 0x1022 => Self::Amd,
            0x8086 => Self::Intel,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Adapter {
    pub id: String,
    pub luid: LUID,
    pub name: String,
    pub vendor: Vendor,
    pub vendor_id: u32,
    pub device_id: u32,
    pub subsys_id: u32,
    pub revision: u32,
    pub dedicated_bytes: u64,
    pub shared_bytes: u64,
    pub pci: Option<(u32, u32, u32)>,
    pub instance_id: Option<String>,
    pub integrated: bool,
    pub hybrid_discrete: bool,
    pub nvml: Option<usize>,
    pub nvapi: Option<usize>,
    pub adl: Option<usize>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuLive {
    pub id: String,
    pub name: String,
    pub vendor: Vendor,
    pub integrated: bool,
    /// Dedicated GPU asleep (D3), or with its readings paused so that it can sleep.
    pub asleep: bool,
    pub temp: SensorValue,
    pub hotspot: SensorValue,
    pub mem_temp: SensorValue,
    pub load: SensorValue,
    pub mem_load: SensorValue,
    pub video_load: SensorValue,
    pub core_mhz: SensorValue,
    pub mem_mhz: SensorValue,
    pub power_w: SensorValue,
    pub power_limit_w: SensorValue,
    pub voltage: SensorValue,
    pub fan_pct: SensorValue,
    pub fan_rpm: SensorValue,
    pub vram_used: SensorValue,
    pub vram_total: SensorValue,
    /// RAM in use by a dedicated card. It grows when the video memory runs out.
    pub vram_shared: SensorValue,
    pub limits: Vec<Limit>,
    pub limits_known: bool,
    /// The GPU is idle: a low clock here isn't throttling.
    pub idle: bool,
}

impl GpuLive {
    #[cfg(test)]
    pub fn for_test() -> Self {
        let a = Adapter {
            id: "teste".into(),
            luid: LUID::default(),
            name: "Test GPU".into(),
            vendor: Vendor::Nvidia,
            vendor_id: 0x10DE,
            device_id: 0,
            subsys_id: 0,
            revision: 0,
            dedicated_bytes: 0,
            shared_bytes: 0,
            pci: None,
            instance_id: None,
            integrated: false,
            hybrid_discrete: false,
            nvml: None,
            nvapi: None,
            adl: None,
        };
        Self::blank(&a, SensorValue::Unsupported)
    }

    fn blank(a: &Adapter, fill: SensorValue) -> Self {
        Self {
            id: a.id.clone(),
            name: a.name.clone(),
            vendor: a.vendor,
            integrated: a.integrated,
            asleep: false,
            temp: fill.clone(),
            hotspot: fill.clone(),
            mem_temp: fill.clone(),
            load: fill.clone(),
            mem_load: fill.clone(),
            video_load: fill.clone(),
            core_mhz: fill.clone(),
            mem_mhz: fill.clone(),
            power_w: fill.clone(),
            power_limit_w: fill.clone(),
            voltage: fill.clone(),
            fan_pct: fill.clone(),
            fan_rpm: fill.clone(),
            vram_used: fill.clone(),
            vram_shared: fill.clone(),
            vram_total: fill,
            limits: vec![],
            limits_known: false,
            idle: false,
        }
    }

    pub fn readings(&self) -> Vec<Reading> {
        let src = match self.vendor {
            Vendor::Nvidia => "NVML / NVAPI",
            Vendor::Amd => "ADL",
            _ => "Windows (WDDM)",
        };
        const GB: f64 = 1_073_741_824.0;
        let rows = [
            ("temp", Key::gpu_core, Kind::Temperature, self.temp.clone()),
            ("hotspot", Key::gpu_hotspot, Kind::Temperature, self.hotspot.clone()),
            ("memtemp", Key::gpu_vram_junction, Kind::Temperature, self.mem_temp.clone()),
            ("load", Key::gpu_core_load, Kind::Load, self.load.clone()),
            ("memload", Key::gpu_memory_controller, Kind::Load, self.mem_load.clone()),
            ("video", Key::gpu_video_engine, Kind::Load, self.video_load.clone()),
            ("core", Key::gpu_core_clock, Kind::Clock, self.core_mhz.clone()),
            ("mem", Key::gpu_memory_clock, Kind::Clock, self.mem_mhz.clone()),
            ("power", Key::gpu_board_power, Kind::Power, self.power_w.clone()),
            ("limit", Key::gpu_power_limit, Kind::Power, self.power_limit_w.clone()),
            ("volt", Key::gpu_core_voltage, Kind::Voltage, self.voltage.clone()),
            ("fanpct", Key::gpu_fan, Kind::Control, self.fan_pct.clone()),
            ("fan", Key::gpu_fan, Kind::Fan, self.fan_rpm.clone()),
            ("vram", Key::gpu_vram_used, Kind::Data, self.vram_used.clone().map(|b| b / GB)),
            ("vramtotal", Key::gpu_vram_total, Kind::Data, self.vram_total.clone().map(|b| b / GB)),
        ];
        rows.into_iter()
            // "Not supported" takes no row in the table; the other states show up with the reason.
            .filter(|r| r.3 != SensorValue::Unsupported)
            .map(|(k, n, kind, v)| Reading::new(format!("gpu/{}/{k}", self.id), &self.name, n, kind, v, src))
            .collect()
    }
}

/// Use of each engine and memory of each adapter, from the Windows counters.
struct GpuPdh {
    q: Query,
    engines: Option<Counter>,
    dedicated: Option<Counter>,
    shared: Option<Counter>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EngineUse {
    pub load: f64,
    pub video: f64,
    pub dedicated: f64,
    pub shared: f64,
}

pub fn luid_key(l: LUID) -> String {
    format!("0x{:08X}_0x{:08X}", l.HighPart as u32, l.LowPart)
}

/// "pid_10_luid_0x00000000_0x0000D3F4_phys_0_eng_3_engtype_3D" → (pid, luid, engine, type)
pub fn parse_engine(name: &str) -> Option<(u32, String, u32, String)> {
    let pid = name.strip_prefix("pid_")?.split('_').next()?.parse().ok()?;
    let rest = &name[name.find("luid_")? + 5..];
    let mut it = rest.split('_');
    let luid = format!("{}_{}", it.next()?, it.next()?);
    let eng = rest.split("_eng_").nth(1)?.split('_').next()?.parse().ok()?;
    let ty = rest.split("_engtype_").nth(1).unwrap_or("").to_string();
    Some((pid, luid, eng, ty))
}

fn same_luid(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Adds up the processes of each engine and uses the busiest engine, like Task Manager.
fn aggregate(items: &[(String, f64)], luid: &str) -> (f64, f64) {
    let mut by: HashMap<(u32, String), f64> = HashMap::new();
    for (n, v) in items {
        if let Some((_, l, e, t)) = parse_engine(n) {
            if same_luid(&l, luid) {
                *by.entry((e, t)).or_default() += v;
            }
        }
    }
    let max =
        |f: &dyn Fn(&str) -> bool| by.iter().filter(|((_, t), _)| f(t)).map(|(_, v)| *v).fold(0.0, f64::max).min(100.0);
    (max(&|_| true), max(&|t| t.starts_with("Video")))
}

impl GpuPdh {
    fn new() -> Option<Self> {
        let mut q = Query::new()?;
        Some(Self {
            engines: q.add(r"\GPU Engine(*)\Utilization Percentage"),
            dedicated: q.add(r"\GPU Adapter Memory(*)\Dedicated Usage"),
            shared: q.add(r"\GPU Adapter Memory(*)\Shared Usage"),
            q,
        })
    }

    fn sample(&mut self, luids: &[String]) -> HashMap<String, EngineUse> {
        if self.engines.is_none() || !self.q.collect() {
            return HashMap::new();
        }
        let (eng, ded, sh) = (self.q.array(self.engines), self.q.array(self.dedicated), self.q.array(self.shared));
        let mem = |v: &[(String, f64)], l: &str| {
            v.iter().filter(|(n, _)| n.to_lowercase().contains(&l.to_lowercase())).map(|x| x.1).sum::<f64>()
        };
        luids
            .iter()
            .map(|l| {
                let (load, video) = aggregate(&eng, l);
                (l.clone(), EngineUse { load, video, dedicated: mem(&ded, l), shared: mem(&sh, l) })
            })
            .collect()
    }
}

/// Lets the hybrid GPU sleep when the laptop is on battery.
#[derive(Default)]
struct Rest {
    idle_since: Option<Instant>,
    paused_until: Option<Instant>,
}

pub struct GpuHub {
    pub adapters: Vec<Adapter>,
    pub nvml: Option<Nvml>,
    pub nvapi: Option<Nvapi>,
    pub adl: Option<Adl>,
    pdh: Option<GpuPdh>,
    rest: HashMap<String, Rest>,
    pub wake_dgpu: bool,
}

impl Default for GpuHub {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuHub {
    pub fn new() -> Self {
        let mut h = Self {
            adapters: vec![],
            nvml: Nvml::load(),
            nvapi: Nvapi::load(),
            adl: Adl::load(),
            pdh: GpuPdh::new(),
            rest: HashMap::new(),
            wake_dgpu: false,
        };
        h.refresh();
        h
    }

    /// Reads the list of adapters again (driver change, dock, eGPU).
    pub fn refresh(&mut self) {
        self.adapters = enumerate();
        for a in &mut self.adapters {
            let Some((bus, _, _)) = a.pci else { continue };
            match a.vendor {
                Vendor::Nvidia => {
                    a.nvml = self.nvml.as_ref().and_then(|n| n.index_by_bus(bus));
                    a.nvapi = self.nvapi.as_ref().and_then(|n| n.index_by_bus(bus));
                }
                Vendor::Amd => a.adl = self.adl.as_ref().and_then(|n| n.index_by_bus(bus)),
                _ => {}
            }
        }
    }

    pub fn find(&self, id: &str) -> Option<&Adapter> {
        self.adapters.iter().find(|a| a.id == id)
    }

    /// Position of the main GPU: the dedicated one with the most memory; without a dedicated one, the integrated one.
    pub fn primary(list: &[GpuLive]) -> usize {
        list.iter()
            .enumerate()
            .max_by_key(|(_, g)| (!g.integrated, g.vram_total.get().unwrap_or(0.0) as u64))
            .map(|x| x.0)
            .unwrap_or(0)
    }

    pub fn is_asleep(a: &Adapter) -> bool {
        a.hybrid_discrete
            && a.instance_id
                .as_deref()
                .and_then(|i| devices::locate(i, false))
                .and_then(devices::power_state)
                .is_some_and(|s| s > 1)
    }

    pub fn sample(&mut self) -> Vec<GpuLive> {
        let luids: Vec<String> = self.adapters.iter().map(|a| luid_key(a.luid)).collect();
        let usage = self.pdh.as_mut().map(|p| p.sample(&luids)).unwrap_or_default();
        let on_battery = power::status().on_ac == Some(false);
        let list = self.adapters.clone();
        list.iter().zip(&luids).map(|(a, l)| self.sample_one(a, usage.get(l), on_battery)).collect()
    }

    fn sample_one(&mut self, a: &Adapter, u: Option<&EngineUse>, on_battery: bool) -> GpuLive {
        let total = SensorValue::of(if a.integrated { a.shared_bytes } else { a.dedicated_bytes } as f64);
        if !self.wake_dgpu && a.hybrid_discrete {
            let paused =
                on_battery && self.rest.get(&a.id).and_then(|r| r.paused_until).is_some_and(|t| t > Instant::now());
            if paused || Self::is_asleep(a) {
                let mut g = GpuLive::blank(a, SensorValue::unavailable(msg::gpu_asleep()));
                g.asleep = true;
                g.idle = true;
                g.vram_total = total;
                return g;
            }
        }
        let mut g = GpuLive::blank(a, SensorValue::Unsupported);
        g.vram_total = total;
        if let Some(u) = u {
            g.load = SensorValue::of(u.load);
            g.video_load = SensorValue::of(u.video);
            g.vram_used = SensorValue::of(if a.integrated { u.dedicated + u.shared } else { u.dedicated });
            if !a.integrated {
                g.vram_shared = SensorValue::of(u.shared);
            }
        }
        if let Some(p) = d3dkmt::perf(a.luid) {
            let set = |v: Option<f64>| SensorValue::from_opt(v, SensorValue::Unsupported);
            g.temp = set(p.temp);
            g.fan_rpm = set(p.fan_rpm);
            g.mem_mhz = set(p.mem_mhz);
        }
        if let (Some(n), Some(i)) = (&self.nvml, a.nvml) {
            fill_nvidia(&mut g, n, i);
            let extra = match (&mut self.nvapi, a.nvapi) {
                (Some(api), Some(k)) => {
                    g.voltage = SensorValue::from_opt(api.voltage(k), SensorValue::Unsupported);
                    api.temps(k, &a.name)
                }
                _ => ExtraTemps::default(),
            };
            g.hotspot = SensorValue::from_opt(extra.hotspot, SensorValue::Unsupported);
            g.mem_temp = SensorValue::from_opt(extra.memory, SensorValue::Unsupported);
        } else if let (Some(n), Some(i)) = (&self.adl, a.adl) {
            fill_amd(&mut g, n, i);
        }
        self.update_rest(a, &g, on_battery);
        g
    }

    fn update_rest(&mut self, a: &Adapter, g: &GpuLive, on_battery: bool) {
        if !a.hybrid_discrete || !on_battery {
            self.rest.remove(&a.id);
            return;
        }
        let r = self.rest.entry(a.id.clone()).or_default();
        r.paused_until = None;
        if g.load.get().unwrap_or(0.0) >= 1.0 {
            r.idle_since = None;
        } else {
            let since = *r.idle_since.get_or_insert_with(Instant::now);
            if since.elapsed() > Duration::from_secs(15) {
                r.paused_until = Some(Instant::now() + Duration::from_secs(20));
                r.idle_since = None;
            }
        }
    }

    pub fn statuses(&self) -> Vec<ProviderStatus> {
        let has = |v: Vendor| self.adapters.iter().any(|a| a.vendor == v);
        let st = |id, name: &str, ok: bool, vendor, on: Text, lacking: Text| ProviderStatus {
            id,
            name: Text::plain(name),
            state: match (ok, has(vendor)) {
                (true, _) => ProviderState::Active,
                (false, true) => ProviderState::Failed,
                _ => ProviderState::NotPresent,
            },
            detail: match (ok, has(vendor)) {
                (true, _) => on,
                (false, true) => lacking,
                _ => msg::gpu_no_vendor(),
            },
        };
        vec![
            st(
                "nvml",
                "NVIDIA (NVML)",
                self.nvml.as_ref().is_some_and(|n| n.count() > 0),
                Vendor::Nvidia,
                msg::gpu_nvidia_ok(),
                msg::gpu_nvidia_silent(),
            ),
            st("adl", "AMD (ADL)", self.adl.is_some(), Vendor::Amd, msg::gpu_amd_ok(), msg::gpu_amd_silent()),
        ]
    }
}

fn fill_nvidia(g: &mut GpuLive, n: &Nvml, i: usize) {
    let v = |x: Option<f64>| SensorValue::from_opt(x, SensorValue::Unsupported);
    g.temp = v(n.temperature(i)).or(g.temp.clone());
    if let Some((l, m)) = n.utilization(i) {
        g.load = SensorValue::of(l);
        g.mem_load = SensorValue::of(m);
    }
    if let Some((e, d)) = n.video_utilization(i) {
        g.video_load = SensorValue::of(e.max(d));
    }
    g.core_mhz = v(n.clock(i, clock::GRAPHICS));
    g.mem_mhz = v(n.clock(i, clock::MEMORY));
    g.power_w = v(n.power_w(i));
    g.power_limit_w = v(n.enforced_limit_w(i));
    if n.fan_count(i) > 0 {
        g.fan_pct = v(n.fan_percent(i, 0));
    }
    if let Some((u, t)) = n.memory(i) {
        g.vram_used = SensorValue::of(u);
        g.vram_total = SensorValue::of(t);
    }
    if let Some(r) = n.throttle_reasons(i) {
        g.limits_known = true;
        g.idle = r & reason::IDLE != 0;
        g.limits = nvidia_limits(r);
    }
}

pub fn nvidia_limits(r: u64) -> Vec<Limit> {
    let mut l = vec![];
    if r & (reason::SW_THERMAL | reason::HW_THERMAL) != 0 {
        l.push(Limit::Thermal);
    }
    if r & (reason::SW_POWER_CAP | reason::HW_POWER_BRAKE) != 0 {
        l.push(Limit::Power);
    }
    if r & reason::BOARD_LIMIT != 0 {
        l.push(Limit::Vrm);
    }
    if r & reason::RELIABILITY != 0 {
        l.push(Limit::Reliability);
    }
    // HW_SLOWDOWN without a detailed cause: electrical or thermal protection of the card.
    if r & reason::HW_SLOWDOWN != 0 && l.is_empty() {
        l.push(Limit::Current);
    }
    if r & (reason::APP_CLOCKS | reason::SYNC_BOOST | reason::DISPLAY_CLOCK) != 0 {
        l.push(Limit::Policy);
    }
    l
}

fn fill_amd(g: &mut GpuLive, n: &Adl, i: usize) {
    let Some(r) = n.read(i) else { return };
    let v = |x: Option<f64>| SensorValue::from_opt(x, SensorValue::Unsupported);
    g.temp = v(r.temp).or(g.temp.clone());
    g.hotspot = v(r.hotspot);
    g.mem_temp = v(r.mem_temp);
    g.load = v(r.load).or(g.load.clone());
    g.mem_load = v(r.mem_load);
    g.core_mhz = v(r.core_mhz);
    g.mem_mhz = v(r.mem_mhz).or(g.mem_mhz.clone());
    g.power_w = v(r.power_w);
    g.voltage = v(r.voltage);
    g.fan_rpm = v(r.fan_rpm).or(g.fan_rpm.clone());
    g.fan_pct = v(r.fan_pct);
    g.vram_used = v(n.vram_used(i)).or(g.vram_used.clone());
    g.idle = r.load.is_some_and(|l| l < 5.0);
    for (x, l) in [(r.limit_thermal, Limit::Thermal), (r.limit_power, Limit::Power), (r.limit_current, Limit::Current)]
    {
        if let Some(p) = x {
            g.limits_known = true;
            if p >= 99.0 {
                g.limits.push(l);
            }
        }
    }
}

pub fn enumerate() -> Vec<Adapter> {
    let displays: Vec<(String, u32, u32)> = devices::instance_ids(None, Some(&CLASS_DISPLAY), true)
        .into_iter()
        .filter_map(|id| {
            let d = devices::locate(&id, false)?;
            Some((id, devices::prop_u32(d, &DEVPKEY_Device_BusNumber)?, devices::prop_u32(d, &DEVPKEY_Device_Address)?))
        })
        .collect();
    let mut out: Vec<Adapter> = vec![];
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return out;
        };
        for i in 0.. {
            let Ok(a) = f.EnumAdapters1(i) else { break };
            let Ok(d) = a.GetDesc1() else { continue };
            let kind = d3dkmt::adapter_kind(d.AdapterLuid).unwrap_or_default();
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || kind.software || kind.indirect {
                continue;
            }
            let pci = d3dkmt::pci_address(d.AdapterLuid);
            let instance_id = pci.and_then(|(b, dv, f)| {
                displays.iter().find(|x| x.1 == b && x.2 == (dv << 16 | f)).map(|x| x.0.clone())
            });
            let vendor = Vendor::from_id(d.VendorId);
            let name = from_wide(&d.Description).trim().to_string();
            // The same card may show up more than once (virtual monitors render on it).
            if out.iter().any(|o| o.pci.is_some() && o.pci == pci && o.name == name) {
                continue;
            }
            out.push(Adapter {
                id: luid_key(d.AdapterLuid),
                luid: d.AdapterLuid,
                integrated: is_integrated(vendor, &name, d.DedicatedVideoMemory as u64, pci, kind.hybrid_integrated),
                hybrid_discrete: kind.hybrid_discrete,
                vendor,
                vendor_id: d.VendorId,
                device_id: d.DeviceId,
                subsys_id: d.SubSysId,
                revision: d.Revision,
                dedicated_bytes: d.DedicatedVideoMemory as u64,
                shared_bytes: d.SharedSystemMemory as u64,
                name,
                pci,
                instance_id,
                nvml: None,
                nvapi: None,
                adl: None,
            });
        }
    }
    out
}

fn is_integrated(v: Vendor, name: &str, dedicated: u64, pci: Option<(u32, u32, u32)>, hybrid: bool) -> bool {
    if hybrid {
        return true;
    }
    match v {
        Vendor::Nvidia => false,
        Vendor::Intel => !name.contains("Arc") || pci.is_some_and(|p| p.0 == 0),
        Vendor::Amd => {
            let n = name.trim_end();
            n.ends_with("Graphics") && !n.contains(" RX ") && !n.contains(" Pro W") || dedicated < 600 << 20
        }
        Vendor::Other => dedicated < 600 << 20,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_instance() {
        let n = "pid_8236_luid_0x00000000_0x00010F5C_phys_0_eng_3_engtype_VideoDecode";
        assert_eq!(parse_engine(n), Some((8236, "0x00000000_0x00010F5C".into(), 3, "VideoDecode".into())));
        assert_eq!(parse_engine("_Total"), None);
    }

    #[test]
    fn the_load_is_the_one_of_the_busiest_engine() {
        let l = "0x00000000_0x0000000A";
        let e = |pid: u32, luid: &str, eng: u32, ty: &str, v: f64| {
            (format!("pid_{pid}_luid_{luid}_phys_0_eng_{eng}_engtype_{ty}"), v)
        };
        let v = [
            e(1, l, 0, "3D", 30.0),
            e(2, l, 0, "3D", 25.0),
            e(1, l, 4, "VideoDecode", 12.0),
            e(1, "0x00000000_0x0000000B", 0, "3D", 99.0),
        ];
        assert_eq!(aggregate(&v, l), (55.0, 12.0));
        assert_eq!(aggregate(&v, "0x0_0x0"), (0.0, 0.0));
    }

    #[test]
    fn nvidia_reasons() {
        assert!(nvidia_limits(reason::IDLE).is_empty());
        assert_eq!(nvidia_limits(reason::SW_POWER_CAP), vec![Limit::Power]);
        assert_eq!(nvidia_limits(reason::HW_SLOWDOWN | reason::HW_THERMAL), vec![Limit::Thermal]);
        assert_eq!(nvidia_limits(reason::HW_SLOWDOWN), vec![Limit::Current]);
    }

    #[test]
    fn classifies_integrated_graphics() {
        let pci0 = Some((0, 2, 0));
        let pci1 = Some((1, 0, 0));
        assert!(is_integrated(Vendor::Intel, "Intel(R) UHD Graphics", 128 << 20, pci0, false));
        assert!(!is_integrated(Vendor::Intel, "Intel(R) Arc(TM) A770 Graphics", 16 << 30, pci1, false));
        assert!(is_integrated(Vendor::Intel, "Intel(R) Arc(TM) Graphics", 128 << 20, pci0, false));
        assert!(is_integrated(Vendor::Amd, "AMD Radeon(TM) Graphics", 512 << 20, pci1, false));
        assert!(!is_integrated(Vendor::Amd, "AMD Radeon RX 7800 XT", 16 << 30, pci1, false));
        assert!(!is_integrated(Vendor::Nvidia, "NVIDIA GeForce RTX 3060 Laptop GPU", 6 << 30, pci1, false));
    }
}
