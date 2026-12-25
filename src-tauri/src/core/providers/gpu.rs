//! Brings together every GPU source for each adapter: DXGI (list), NVML/NVAPI, ADL, D3DKMT and PDH.

use super::adl::Adl;
use super::nvapi::{ExtraTemps, Nvapi};
use super::nvml::{clock, reason, Nvml};
use super::{d3dkmt, Kind, Limit, ProviderState, ProviderStatus};
use crate::core::pdh::{Counter, Query, Scratch};
use crate::core::sys::{devices, power};
use crate::core::telemetry::SensorTable;
use crate::core::value::{SensorValue, WARMING_UP};
use crate::core::win::from_wide;
use crate::i18n::{msg, Key, Text};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::GUID;
use windows::Win32::Devices::Properties::{DEVPKEY_Device_Address, DEVPKEY_Device_BusNumber};
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};

const CLASS_DISPLAY: GUID = GUID::from_u128(0x4d36e968_e325_11ce_bfc1_08002be10318);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Vendor {
    Nvidia,
    Amd,
    Intel,
    #[default]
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

    /// "Not supported" takes no row in the table; the other states show up with the reason.
    pub fn rows(&self, t: &mut SensorTable) {
        let src = match self.vendor {
            Vendor::Nvidia => "NVML / NVAPI",
            Vendor::Amd => "ADL",
            _ => "Windows (WDDM)",
        };
        let mut put = |k: &str, n: Key, kind, v: SensorValue| {
            if v != SensorValue::Unsupported {
                t.put(format_args!("gpu/{}/{k}", self.id), &self.name, kind, v, src, || n.into());
            }
        };
        let gb = |v: &SensorValue| v.clone().map(|b| b / 1_073_741_824.0);
        put("temp", Key::gpu_core, Kind::Temperature, self.temp.clone());
        put("hotspot", Key::gpu_hotspot, Kind::Temperature, self.hotspot.clone());
        put("memtemp", Key::gpu_vram_junction, Kind::Temperature, self.mem_temp.clone());
        put("load", Key::gpu_core_load, Kind::Load, self.load.clone());
        put("memload", Key::gpu_memory_controller, Kind::Load, self.mem_load.clone());
        put("video", Key::gpu_video_engine, Kind::Load, self.video_load.clone());
        put("core", Key::gpu_core_clock, Kind::Clock, self.core_mhz.clone());
        put("mem", Key::gpu_memory_clock, Kind::Clock, self.mem_mhz.clone());
        put("power", Key::gpu_board_power, Kind::Power, self.power_w.clone());
        put("limit", Key::gpu_power_limit, Kind::Power, self.power_limit_w.clone());
        put("volt", Key::gpu_core_voltage, Kind::Voltage, self.voltage.clone());
        put("fanpct", Key::gpu_fan, Kind::Control, self.fan_pct.clone());
        put("fan", Key::gpu_fan, Kind::Fan, self.fan_rpm.clone());
        put("vram", Key::gpu_vram_used, Kind::Data, gb(&self.vram_used));
        put("vramtotal", Key::gpu_vram_total, Kind::Data, gb(&self.vram_total));
    }
}

/// Use of each engine and memory of each adapter, from the Windows counters. The engines have one instance for each
/// program, and are only read when some card doesn't tell its own load.
struct GpuPdh {
    memory: Query,
    dedicated: Option<Counter>,
    shared: Option<Counter>,
    engines: Option<(Query, Counter)>,
    sums: Engines,
    scratch: Scratch,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EngineUse {
    pub load: Option<f64>,
    pub video: Option<f64>,
    pub dedicated: f64,
    pub shared: f64,
}

pub fn luid_key(l: LUID) -> String {
    format!("0x{:08X}_0x{:08X}", l.HighPart as u32, l.LowPart)
}

/// "pid_10_luid_0x00000000_0x0000D3F4_phys_0_eng_3_engtype_3D" → (luid, engine, type)
fn parse_engine(name: &str) -> Option<(&str, u32, &str)> {
    let rest = &name[name.find("luid_")? + 5..];
    let luid = &rest[..rest.match_indices('_').nth(1)?.0];
    let eng = rest.split("_eng_").nth(1)?.split('_').next()?.parse().ok()?;
    Some((luid, eng, rest.split("_engtype_").nth(1).unwrap_or("")))
}

/// Adds up the programs of each engine and uses the busiest engine, like Task Manager.
#[derive(Default)]
struct Engines(Vec<Engine>);

struct Engine {
    card: usize,
    number: u32,
    video: bool,
    sum: f64,
}

impl Engines {
    fn add(&mut self, luids: &[String], name: &str, v: f64) {
        let Some((luid, number, kind)) = parse_engine(name) else { return };
        let Some(card) = luids.iter().position(|l| l.eq_ignore_ascii_case(luid)) else { return };
        let video = kind.starts_with("Video");
        match self.0.iter_mut().find(|e| e.card == card && e.number == number && e.video == video) {
            Some(e) => e.sum += v,
            None => self.0.push(Engine { card, number, video, sum: v }),
        }
    }

    /// (load, load of the video engines), in %.
    fn of(&self, card: usize) -> (f64, f64) {
        let top = |f: fn(&Engine) -> bool| {
            self.0.iter().filter(|e| e.card == card && f(e)).map(|e| e.sum).fold(0.0, f64::max).min(100.0)
        };
        (top(|_| true), top(|e| e.video))
    }
}

/// "luid_0x00000000_0x0000D3F4_phys_0" belongs to this card?
fn is_of(name: &str, luid: &str) -> bool {
    let at = name.strip_prefix("luid_").and_then(|n| n.get(..luid.len()));
    at.is_some_and(|n| n.eq_ignore_ascii_case(luid))
}

impl GpuPdh {
    fn new() -> Option<Self> {
        let mut q = Query::new()?;
        Some(Self {
            dedicated: q.add(r"\GPU Adapter Memory(*)\Dedicated Usage"),
            shared: q.add(r"\GPU Adapter Memory(*)\Shared Usage"),
            memory: q,
            engines: None,
            sums: Engines::default(),
            scratch: Scratch::default(),
        })
    }

    /// One answer for each card; empty while there is no reading. `engines` = some card needs the load from here.
    fn sample(&mut self, luids: &[String], engines: bool) -> Vec<EngineUse> {
        if !self.memory.collect() || self.dedicated.is_none() {
            return vec![];
        }
        let mut out = vec![EngineUse::default(); luids.len()];
        let mut add = |c, at: fn(&mut EngineUse) -> &mut f64| {
            self.memory.each(c, &mut self.scratch, |n, v| {
                if let Some(i) = luids.iter().position(|l| is_of(n, l)) {
                    *at(&mut out[i]) += v;
                }
            })
        };
        add(self.dedicated, |u| &mut u.dedicated);
        add(self.shared, |u| &mut u.shared);
        if !engines {
            self.engines = None;
            return out;
        }
        if self.engines.is_none() {
            self.engines = Query::new().and_then(|mut q| {
                let c = q.add(r"\GPU Engine(*)\Utilization Percentage")?;
                Some((q, c))
            });
        }
        let Some((q, c)) = self.engines.as_mut() else { return out };
        if q.collect() {
            self.sums.0.clear();
            q.each(Some(*c), &mut self.scratch, |n, v| self.sums.add(luids, n, v));
            for (i, u) in out.iter_mut().enumerate() {
                let (load, video) = self.sums.of(i);
                (u.load, u.video) = (Some(load), Some(video));
            }
        }
        out
    }
}

/// Lets the hybrid GPU sleep when the laptop is on battery.
#[derive(Default)]
struct Rest {
    idle_since: Option<Instant>,
    paused_until: Option<Instant>,
}

/// Tells when a card, or its driver, came or went.
struct Watch(IDXGIFactory1);

// SAFETY: the objects of DXGI can be used from any thread, and the hub's Mutex lets one in at a time.
unsafe impl Send for Watch {}

impl Watch {
    fn new() -> Option<Self> {
        unsafe { CreateDXGIFactory1() }.ok().map(Self)
    }

    fn changed(&self) -> bool {
        !unsafe { self.0.IsCurrent() }.as_bool()
    }
}

/// How often it looks for a new list of cards.
const RELOOK: Duration = Duration::from_secs(5);

pub struct GpuHub {
    pub adapters: Arc<Vec<Adapter>>,
    pub nvml: Option<Nvml>,
    pub nvapi: Option<Nvapi>,
    pub adl: Option<Adl>,
    /// The libraries of NVIDIA and AMD that were already looked for.
    tried: [bool; 2],
    watch: Option<Watch>,
    looked: Instant,
    pdh: Option<GpuPdh>,
    /// The name of each card in the Windows counters.
    luids: Vec<String>,
    /// Cards that told their own load in the last reading.
    own: Vec<bool>,
    rest: HashMap<String, Rest>,
    pub wake_dgpu: bool,
}

impl Default for GpuHub {
    fn default() -> Self {
        Self::new()
    }
}

/// Which libraries can be loaded now, NVIDIA's and AMD's, from the cards as `(maker, is it asleep)`. Loading one wakes up
/// every card of that maker.
fn to_load(cards: impl Iterator<Item = (Vendor, bool)> + Clone) -> [bool; 2] {
    [Vendor::Nvidia, Vendor::Amd].map(|v| {
        let mut mine = cards.clone().filter(|c| c.0 == v).peekable();
        mine.peek().is_some() && mine.all(|c| !c.1)
    })
}

impl GpuHub {
    /// Finds the cards. The libraries of the makers come with the first reading.
    pub fn new() -> Self {
        let mut h = Self {
            adapters: Arc::default(),
            nvml: None,
            nvapi: None,
            adl: None,
            tried: [false; 2],
            watch: None,
            looked: Instant::now(),
            pdh: GpuPdh::new(),
            luids: vec![],
            own: vec![],
            rest: HashMap::new(),
            wake_dgpu: false,
        };
        h.renew();
        h
    }

    /// Starts over with the cards and drivers of this moment. After a driver update, or when an external card arrives, the
    /// old ones no longer answer.
    fn renew(&mut self) {
        (self.nvml, self.nvapi, self.adl, self.tried) = (None, None, None, [false; 2]);
        self.rest.clear();
        self.own.clear();
        self.watch = Watch::new();
        self.adapters = Arc::new(enumerate());
        self.luids = self.adapters.iter().map(|a| luid_key(a.luid)).collect();
    }

    /// Loads the libraries that are still missing, only for cards that are awake.
    pub fn load(&mut self) {
        if self.tried == [true; 2] {
            return;
        }
        let list = self.adapters.clone();
        let cards = list.iter().map(|a| (a.vendor, !self.wake_dgpu && Self::is_asleep(a)));
        let [nvidia, amd] = to_load(cards);
        let mut new = false;
        if nvidia && !std::mem::replace(&mut self.tried[0], true) {
            (self.nvml, self.nvapi, new) = (Nvml::load(), Nvapi::load(), true);
        }
        if amd && !std::mem::replace(&mut self.tried[1], true) {
            (self.adl, new) = (Adl::load(), true);
        }
        // Without a card of a maker there is nothing to look for.
        for (i, v) in [Vendor::Nvidia, Vendor::Amd].into_iter().enumerate() {
            self.tried[i] |= !list.iter().any(|a| a.vendor == v);
        }
        if new {
            self.link();
        }
    }

    /// Position of each card inside the library of its maker.
    fn link(&mut self) {
        let mut l = self.adapters.to_vec();
        for a in &mut l {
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
        self.adapters = Arc::new(l);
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
        if self.looked.elapsed() >= RELOOK {
            self.looked = Instant::now();
            if self.watch.as_ref().is_some_and(Watch::changed) {
                self.renew();
            }
        }
        self.load();
        let list = self.adapters.clone();
        // NVIDIA's library tells the load. Without that, or on the other cards, it comes from the Windows counters.
        let own = |(i, a): (usize, &Adapter)| self.own.get(i).copied().unwrap_or(a.nvml.is_some());
        let engines = !list.iter().enumerate().all(own);
        let usage = self.pdh.as_mut().map(|p| p.sample(&self.luids, engines)).unwrap_or_default();
        let on_battery = power::status().on_ac == Some(false);
        self.own.clear();
        let mut out = Vec::with_capacity(list.len());
        for (i, a) in list.iter().enumerate() {
            let (g, own) = self.sample_one(a, usage.get(i), on_battery);
            self.own.push(own);
            out.push(g);
        }
        out
    }

    /// The readings of a card, and whether they came without the engine counters of Windows.
    fn sample_one(&mut self, a: &Adapter, u: Option<&EngineUse>, on_battery: bool) -> (GpuLive, bool) {
        let total = SensorValue::of(if a.integrated { a.shared_bytes } else { a.dedicated_bytes } as f64);
        if !self.wake_dgpu && a.hybrid_discrete {
            let paused =
                on_battery && self.rest.get(&a.id).and_then(|r| r.paused_until).is_some_and(|t| t > Instant::now());
            if paused || Self::is_asleep(a) {
                let mut g = GpuLive::blank(a, SensorValue::unavailable(msg::gpu_asleep()));
                g.asleep = true;
                g.idle = true;
                g.vram_total = total;
                return (g, true);
            }
        }
        let mut g = GpuLive::blank(a, SensorValue::Unsupported);
        g.vram_total = total;
        if let Some(u) = u {
            g.load = SensorValue::from_opt(u.load, SensorValue::unavailable(WARMING_UP));
            g.video_load = SensorValue::from_opt(u.video, SensorValue::unavailable(WARMING_UP));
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
        let mut own = false;
        if let (Some(n), Some(i)) = (&self.nvml, a.nvml) {
            own = fill_nvidia(&mut g, n, i);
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
        (g, own)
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
        let st = |id, name: &str, ok: bool, vendor, on: Text, lacking: Text| {
            // The library of a card that has slept since the app opened wasn't loaded: that would wake it up.
            let waiting = !self.tried[usize::from(vendor == Vendor::Amd)];
            let (state, detail) = if ok {
                (ProviderState::Active, on)
            } else if !self.adapters.iter().any(|a| a.vendor == vendor) {
                (ProviderState::NotPresent, msg::gpu_no_vendor())
            } else if waiting {
                (ProviderState::Active, msg::gpu_asleep())
            } else {
                (ProviderState::Failed, lacking)
            };
            ProviderStatus { id, name: Text::plain(name), state, detail }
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

/// `true` when NVIDIA's library told the load of the core and of the video engines.
fn fill_nvidia(g: &mut GpuLive, n: &Nvml, i: usize) -> bool {
    let v = |x: Option<f64>| SensorValue::from_opt(x, SensorValue::Unsupported);
    g.temp = v(n.temperature(i)).or(g.temp.clone());
    let (load, video) = (n.utilization(i), n.video_utilization(i));
    if let Some((l, m)) = load {
        g.load = SensorValue::of(l);
        g.mem_load = SensorValue::of(m);
    }
    if let Some((e, d)) = video {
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
    load.is_some() && video.is_some()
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
    fn a_sleeping_card_is_never_asked_for() {
        let card = |vendor, asleep| (vendor, asleep);
        let want = |l: &[(Vendor, bool)]| to_load(l.iter().copied());
        assert_eq!(want(&[card(Vendor::Intel, false), card(Vendor::Nvidia, true)]), [false, false]);
        assert_eq!(want(&[card(Vendor::Intel, false), card(Vendor::Nvidia, false)]), [true, false]);
        assert_eq!(want(&[card(Vendor::Amd, false)]), [false, true]);
        // Loading the library wakes up every card of that maker.
        assert_eq!(want(&[card(Vendor::Amd, false), card(Vendor::Amd, true)]), [false, false]);
    }

    #[test]
    fn a_new_driver_starts_the_list_over() {
        let mut h = GpuHub::new();
        h.tried = [true, true];
        h.rest.insert("old".into(), Rest::default());
        h.renew();
        assert_eq!(h.tried, [false, false], "the libraries of the old driver no longer answer");
        assert!(h.rest.is_empty() && h.nvml.is_none() && h.nvapi.is_none() && h.adl.is_none());
        assert_eq!(h.adapters.len(), enumerate().len());
    }

    #[test]
    fn engine_instance() {
        let n = "pid_8236_luid_0x00000000_0x00010F5C_phys_0_eng_3_engtype_VideoDecode";
        assert_eq!(parse_engine(n), Some(("0x00000000_0x00010F5C", 3, "VideoDecode")));
        assert_eq!(
            parse_engine("pid_1_luid_0x00000000_0x00010F5C_phys_0_eng_7"),
            Some(("0x00000000_0x00010F5C", 7, ""))
        );
        assert_eq!(parse_engine("_Total"), None);
        assert_eq!(parse_engine("pid_1_luid_0x0"), None);
    }

    #[test]
    fn the_load_is_the_one_of_the_busiest_engine() {
        let cards = ["0x00000000_0x0000000A", "0x00000000_0x0000000B", "0x0_0x0"].map(String::from);
        let mut e = Engines::default();
        let mut add = |pid: u32, card: &str, eng: u32, ty: &str, v: f64| {
            e.add(&cards, &format!("pid_{pid}_luid_{card}_phys_0_eng_{eng}_engtype_{ty}"), v)
        };
        add(1, "0x00000000_0x0000000a", 0, "3D", 30.0);
        add(2, "0x00000000_0x0000000A", 0, "3D", 25.0);
        add(1, "0x00000000_0x0000000A", 4, "VideoDecode", 12.0);
        add(1, "0x00000000_0x0000000B", 0, "3D", 99.0);
        add(2, "0x00000000_0x0000000B", 0, "3D", 9.0);
        add(1, "0x00000000_0x0000000C", 0, "3D", 80.0);
        assert_eq!([e.of(0), e.of(1), e.of(2)], [(55.0, 12.0), (100.0, 0.0), (0.0, 0.0)]);
    }

    #[test]
    fn memory_of_each_card() {
        assert!(is_of("luid_0x00000000_0x0000d3f4_phys_0", "0x00000000_0x0000D3F4"));
        assert!(!is_of("luid_0x00000000_0x0000D3F5_phys_0", "0x00000000_0x0000D3F4"));
        assert!(!is_of("_Total", "0x00000000_0x0000D3F4") && !is_of("luid_é", "0x00000000_0x0000D3F4"));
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

    #[test]
    #[ignore = "prints the numbers of this PC"]
    fn what_each_question_costs() {
        use crate::core::heap::cost;
        let mut h = GpuHub { wake_dgpu: true, ..GpuHub::new() };
        h.load();
        let list = h.adapters.clone();
        let watch = Watch::new().unwrap();
        cost("list changed", || _ = watch.changed());
        for a in list.iter() {
            println!("{}", a.name);
            cost("  asleep", || _ = GpuHub::is_asleep(a));
            cost("  Windows", || _ = d3dkmt::perf(a.luid));
            if let (Some(n), Some(i)) = (&h.nvml, a.nvml) {
                cost("  NVML temperature", || _ = n.temperature(i));
                cost("  NVML load", || _ = n.utilization(i));
                cost("  NVML video", || _ = n.video_utilization(i));
                cost("  NVML clocks", || _ = (n.clock(i, clock::GRAPHICS), n.clock(i, clock::MEMORY)));
                cost("  NVML power", || _ = n.power_w(i));
                cost("  NVML limit", || _ = n.enforced_limit_w(i));
                cost("  NVML fans", || _ = (n.fan_count(i), n.fan_percent(i, 0)));
                cost("  NVML memory", || _ = n.memory(i));
                cost("  NVML reasons", || _ = n.throttle_reasons(i));
            }
            if let (Some(n), Some(i)) = (&mut h.nvapi, a.nvapi) {
                cost("  NVAPI temperatures", || _ = n.temps(i, &a.name));
                cost("  NVAPI voltage", || _ = n.voltage(i));
            }
            if let (Some(n), Some(i)) = (&h.adl, a.adl) {
                cost("  ADL", || _ = n.read(i));
            }
        }
    }
}
