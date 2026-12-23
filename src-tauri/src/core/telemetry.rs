//! Laço único de telemetria. Todos os consumidores (UI, Caixa-Preta, overlay, painel remoto...) leem daqui.

use super::config::Config;
use super::pdh::{Counter, Query};
use super::providers::battery::{self, Battery};
use super::providers::cpu::{CpuLive, CpuSampler};
use super::providers::gpu::{GpuHub, GpuLive};
use super::providers::net::{self, Rate};
use super::providers::sidecar::Sidecar;
use super::providers::vendor::Vendor;
use super::providers::{HardwareSensorProvider, Kind, ProviderState, ProviderStatus, Reading};
use super::sys::power;
use super::value::{SensorValue, WARMING_UP};
use super::win::{self, now_ms};
use super::wmi::Wmi;
use parking_lot::{Mutex, RwLock};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const HISTORY: usize = 900;
const SENSOR_HISTORY: usize = 300;
const GB: f64 = 1_073_741_824.0;
const MIN_INTERVAL: u64 = 500;
const STEADY_INTERVAL: u64 = 1000;

#[derive(Clone, Debug, Serialize, Default)]
pub struct Ram {
    pub used: f64,
    pub total: f64,
    pub load: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Io {
    /// Bytes/s recebidos ou lidos.
    pub down: SensorValue,
    /// Bytes/s enviados ou gravados.
    pub up: SensorValue,
}

impl Default for Io {
    fn default() -> Self {
        let w = SensorValue::unavailable(WARMING_UP);
        Self { down: w.clone(), up: w }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Power {
    /// Soma do que tem sensor: CPU, GPUs dedicadas. Na bateria, é a descarga medida.
    pub measured_w: SensorValue,
    /// `battery` (medição do PC inteiro) ou `components` (soma + valor base).
    pub source: &'static str,
    /// Consumo na tomada, já considerando o restante do PC e a eficiência da fonte.
    pub wall_w: SensorValue,
    /// Componentes sem leitura de consumo neste PC.
    pub missing: Vec<&'static str>,
    pub cost_hour: SensorValue,
    pub cost_month: SensorValue,
}

impl Default for Power {
    fn default() -> Self {
        let w = SensorValue::unavailable(WARMING_UP);
        Self {
            measured_w: w.clone(),
            source: "components",
            wall_w: w.clone(),
            missing: vec![],
            cost_hour: w.clone(),
            cost_month: w,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fps {
    pub process: String,
    pub pid: u32,
    pub fps: f64,
    pub frametime_ms: f64,
    pub low1: Option<f64>,
    pub low01: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub ts: u64,
    pub cpu: CpuLive,
    pub gpus: Vec<GpuLive>,
    pub primary_gpu: usize,
    pub ram: Ram,
    pub net: Io,
    pub disk: Io,
    pub disk_active: SensorValue,
    pub power: Power,
    pub battery_percent: Option<u8>,
    pub on_ac: Option<bool>,
    pub fps: Option<Fps>,
}

impl Snapshot {
    pub fn gpu(&self) -> Option<&GpuLive> {
        self.gpus.get(self.primary_gpu)
    }
}

/// Ponto compacto do histórico usado nos gráficos principais.
#[derive(Clone, Copy, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub ts: u64,
    pub cpu_temp: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub gpu_hotspot: Option<f32>,
    pub cpu_load: Option<f32>,
    pub gpu_load: Option<f32>,
    pub ram_load: f32,
    pub wall_w: Option<f32>,
}

impl Point {
    fn of(s: &Snapshot) -> Self {
        let f = |v: &SensorValue| v.get().map(|x| x as f32);
        let g = s.gpu();
        Self {
            ts: s.ts,
            cpu_temp: f(&s.cpu.temp),
            gpu_temp: g.and_then(|g| f(&g.temp)),
            gpu_hotspot: g.and_then(|g| f(&g.hotspot)),
            cpu_load: f(&s.cpu.load),
            gpu_load: g.and_then(|g| f(&g.load)),
            ram_load: s.ram.load as f32,
            wall_w: f(&s.power.wall_w),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct SensorRow {
    #[serde(flatten)]
    pub reading: Reading,
    pub unit: &'static str,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

#[derive(Default)]
struct Track {
    min: f64,
    max: f64,
    hist: VecDeque<f32>,
}

/// Mínimos, máximos e histórico curto de cada sensor desde a abertura (ou desde o último "zerar").
#[derive(Default)]
pub struct SensorTable {
    rows: Vec<Reading>,
    tracks: HashMap<String, Track>,
}

impl SensorTable {
    fn update(&mut self, rows: Vec<Reading>) {
        for r in &rows {
            let v = r.value.get();
            match self.tracks.get_mut(&r.id) {
                Some(t) => {
                    if let Some(v) = v {
                        t.min = t.min.min(v);
                        t.max = t.max.max(v);
                    }
                    if t.hist.len() == SENSOR_HISTORY {
                        t.hist.pop_front();
                    }
                    t.hist.push_back(v.map(|x| x as f32).unwrap_or(f32::NAN));
                }
                None => {
                    if let Some(v) = v {
                        self.tracks.insert(r.id.clone(), Track { min: v, max: v, hist: VecDeque::from([v as f32]) });
                    }
                }
            }
        }
        self.rows = rows;
    }

    pub fn list(&self) -> Vec<SensorRow> {
        self.rows
            .iter()
            .map(|r| {
                let t = self.tracks.get(&r.id);
                SensorRow { unit: r.kind.unit(), min: t.map(|t| t.min), max: t.map(|t| t.max), reading: r.clone() }
            })
            .collect()
    }

    /// Leitura atual de um sensor.
    pub fn value(&self, id: &str) -> Option<f64> {
        self.rows.iter().find(|r| r.id == id).and_then(|r| r.value.get())
    }

    pub fn of_kind(&self, kind: Kind) -> Vec<Reading> {
        self.rows.iter().filter(|r| r.kind == kind).cloned().collect()
    }

    pub fn reset(&mut self) {
        self.tracks.clear();
    }

    pub fn history(&self, id: &str) -> Vec<Option<f32>> {
        self.tracks.get(id).map(|t| t.hist.iter().map(|v| v.is_finite().then_some(*v)).collect()).unwrap_or_default()
    }
}

type Subscriber = Box<dyn Fn(&Arc<Snapshot>) + Send + Sync>;

pub struct Hub {
    latest: RwLock<Arc<Snapshot>>,
    history: Mutex<VecDeque<Point>>,
    pub table: Mutex<SensorTable>,
    pub gpus: Mutex<GpuHub>,
    pub sidecar: Mutex<Sidecar>,
    pub vendor: Mutex<Vendor>,
    batteries: RwLock<Vec<Battery>>,
    /// Preenchido pelo rastreador de quadros quando ele está ativo.
    pub fps: RwLock<Option<Fps>>,
    subscribers: RwLock<Vec<Subscriber>>,
    interval_ms: AtomicU64,
    /// Quantos testes pedem leituras no ritmo mais rápido agora.
    fast: AtomicUsize,
    /// Quantos controles precisam de uma leitura por segundo, mesmo que a pessoa tenha escolhido um ritmo lento.
    steady: AtomicUsize,
    stop: AtomicBool,
    running: AtomicBool,
}

impl Hub {
    pub fn new(wmi: Arc<Wmi>, cfg: &Config, elevated: bool) -> Self {
        let mut gpus = GpuHub::new();
        gpus.wake_dgpu = cfg.wake_dgpu;
        Self {
            latest: RwLock::default(),
            history: Mutex::default(),
            table: Mutex::default(),
            gpus: Mutex::new(gpus),
            sidecar: Mutex::new(Sidecar::start(elevated)),
            vendor: Mutex::new(Vendor::start(wmi, elevated)),
            batteries: RwLock::default(),
            fps: RwLock::default(),
            subscribers: RwLock::default(),
            interval_ms: AtomicU64::new(cfg.interval_ms),
            fast: AtomicUsize::new(0),
            steady: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            running: AtomicBool::new(false),
        }
    }

    pub fn latest(&self) -> Arc<Snapshot> {
        self.latest.read().clone()
    }

    pub fn history(&self) -> Vec<Point> {
        self.history.lock().iter().copied().collect()
    }

    pub fn batteries(&self) -> Vec<Battery> {
        self.batteries.read().clone()
    }

    /// Registra um consumidor. O retorno de chamada roda na thread de telemetria e precisa ser rápido.
    pub fn subscribe(&self, f: impl Fn(&Arc<Snapshot>) + Send + Sync + 'static) {
        self.subscribers.write().push(Box::new(f));
    }

    pub fn set_interval(&self, ms: u64) {
        self.interval_ms.store(ms.clamp(MIN_INTERVAL, 10_000), Ordering::Relaxed);
        self.apply_interval();
    }

    fn interval(&self) -> u64 {
        if self.fast.load(Ordering::Relaxed) > 0 {
            return MIN_INTERVAL;
        }
        let ms = self.interval_ms.load(Ordering::Relaxed);
        if self.steady.load(Ordering::Relaxed) > 0 {
            ms.min(STEADY_INTERVAL)
        } else {
            ms
        }
    }

    fn apply_interval(&self) {
        let ms = self.interval();
        self.sidecar.lock().set_interval(ms);
        self.vendor.lock().set_interval(ms * 2);
    }

    /// Lê no ritmo mais rápido enquanto o retorno existir. Um corte térmico não pode esperar 10 s pela leitura.
    pub fn fast(self: &Arc<Self>) -> Fast {
        self.fast.fetch_add(1, Ordering::Relaxed);
        self.apply_interval();
        Fast(self.clone())
    }

    /// Garante uma leitura por segundo enquanto o retorno existir.
    pub fn steady(self: &Arc<Self>) -> Steady {
        self.steady.fetch_add(1, Ordering::Relaxed);
        self.apply_interval();
        Steady(self.clone())
    }

    pub fn statuses(&self) -> Vec<ProviderStatus> {
        let mut v = vec![ProviderStatus {
            id: "windows",
            name: "Windows (NT, PDH e WDDM)",
            state: ProviderState::Active,
            detail: "Carga, clock, memória, rede, disco e zonas térmicas.".into(),
        }];
        v.extend(self.gpus.lock().statuses());
        v.push(self.vendor.lock().status());
        v.push(self.sidecar.lock().status());
        v
    }

    pub fn start(self: &Arc<Self>, config: impl Fn() -> Config + Send + 'static) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let hub = self.clone();
        std::thread::Builder::new()
            .name("telemetria".into())
            .spawn(move || {
                let mut s = Sampler::new();
                let mut next = Instant::now();
                while !hub.stop.load(Ordering::Relaxed) {
                    // Uma falha em uma fonte não pode calar todas as outras nem cegar os cortes térmicos.
                    let done = catch_unwind(AssertUnwindSafe(|| {
                        let snap = Arc::new(s.tick(&hub, &config()));
                        *hub.latest.write() = snap.clone();
                        {
                            let mut h = hub.history.lock();
                            if h.len() == HISTORY {
                                h.pop_front();
                            }
                            h.push_back(Point::of(&snap));
                        }
                        for f in hub.subscribers.read().iter() {
                            f(&snap);
                        }
                    }));
                    if done.is_err() {
                        s = Sampler::new();
                    }
                    next += Duration::from_millis(hub.interval());
                    let now = Instant::now();
                    if next <= now {
                        // O PC suspendeu ou uma fonte atrasou: retoma o ritmo sem disparar leituras em rajada.
                        next = now + Duration::from_millis(100);
                    }
                    while Instant::now() < next && !hub.stop.load(Ordering::Relaxed) {
                        let left = next.saturating_duration_since(Instant::now());
                        std::thread::sleep(left.min(Duration::from_millis(200)));
                    }
                }
            })
            .expect("thread de telemetria");
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Ver [`Hub::fast`].
pub struct Fast(Arc<Hub>);

/// Ver [`Hub::steady`].
pub struct Steady(Arc<Hub>);

impl Drop for Steady {
    fn drop(&mut self) {
        self.0.steady.fetch_sub(1, Ordering::Relaxed);
        self.0.apply_interval();
    }
}

impl Drop for Fast {
    fn drop(&mut self) {
        self.0.fast.fetch_sub(1, Ordering::Relaxed);
        self.0.apply_interval();
    }
}

struct Sampler {
    cpu: CpuSampler,
    net: Rate,
    disk: Option<Query>,
    c_read: Option<Counter>,
    c_write: Option<Counter>,
    c_idle: Option<Counter>,
    slow_at: Option<Instant>,
}

impl Sampler {
    fn new() -> Self {
        let mut disk = Query::new();
        let mut add = |p: &str| disk.as_mut().and_then(|q| q.add(p));
        Self {
            cpu: CpuSampler::new(),
            net: Rate::default(),
            c_read: add(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec"),
            c_write: add(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec"),
            c_idle: add(r"\PhysicalDisk(_Total)\% Idle Time"),
            disk,
            slow_at: None,
        }
    }

    fn tick(&mut self, hub: &Hub, cfg: &Config) -> Snapshot {
        if self.slow_at.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            self.slow_at = Some(Instant::now());
            *hub.batteries.write() = battery::read_all();
        }
        let mut s = Snapshot {
            ts: now_ms(),
            cpu: self.cpu.sample(),
            ram: ram(),
            fps: hub.fps.read().clone(),
            ..Default::default()
        };
        let mut extra: Vec<Reading> = vec![];
        {
            let mut side = hub.sidecar.lock();
            let mut vendor = hub.vendor.lock();
            side.poll(&mut extra);
            vendor.poll(&mut extra);
            merge_cpu(&mut s.cpu, &side, &vendor, cfg);
        }
        {
            let mut g = hub.gpus.lock();
            g.wake_dgpu = cfg.wake_dgpu;
            s.gpus = g.sample();
            s.primary_gpu = GpuHub::primary(&s.gpus);
        }
        let (down, up) = net::totals();
        if let Some((d, u)) = self.net.update(down, up) {
            s.net = Io { down: SensorValue::of(d), up: SensorValue::of(u) };
        }
        if let Some(q) = self.disk.as_mut() {
            if q.collect() {
                let v = |c| SensorValue::from_opt(q.value(c), SensorValue::unavailable("contador de disco desativado"));
                s.disk = Io { down: v(self.c_read), up: v(self.c_write) };
                s.disk_active = v(self.c_idle).map(|i| (100.0 - i).clamp(0.0, 100.0));
            }
        }
        let ps = power::status();
        s.on_ac = ps.on_ac;
        s.battery_percent = ps.battery_percent;
        let bats = hub.batteries.read().clone();
        s.power = estimate_power(&s, &bats, cfg);

        let mut rows = native_rows(&s, &self.cpu, &bats);
        rows.extend(extra);
        hub.table.lock().update(rows);
        s
    }
}

/// Escolhe a melhor temperatura de CPU: sidecar (núcleo) → firmware do fabricante → zona ACPI.
fn merge_cpu(c: &mut CpuLive, side: &Sidecar, vendor: &Vendor, _cfg: &Config) {
    if let Some(t) = side.cpu_temp() {
        c.temp = SensorValue::of(t);
        c.temp_source = Some("Sensor interno da CPU".into());
    } else if let Some(t) = vendor.cpu_temp() {
        c.temp = SensorValue::of(t);
        c.temp_source = Some("Firmware Alienware".into());
    } else if !c.temp.is_available() {
        c.temp = match side.status().state {
            ProviderState::RequiresAdmin => SensorValue::RequiresAdmin,
            ProviderState::MissingComponent => SensorValue::unavailable("falta o driver PawnIO"),
            _ => SensorValue::unavailable("nenhuma fonte informa a temperatura"),
        };
    }
    if let Some(w) = side.cpu_power() {
        c.power_w = SensorValue::of(w);
    }
    if let Some(l) = side.cpu_limits() {
        c.limits_known = true;
        c.limits = l;
    }
}

fn ram() -> Ram {
    let (total, free) = win::memory();
    if total == 0 {
        return Ram::default();
    }
    let (total, used) = (total as f64, (total - free) as f64);
    Ram { used, total, load: used / total * 100.0 }
}

/// Consumo e custo. Só soma o que foi medido; o restante do PC entra pelo valor base configurável.
pub fn estimate_power(s: &Snapshot, bats: &[Battery], cfg: &Config) -> Power {
    let discharge: f64 = bats.iter().filter_map(|b| b.rate_w.get()).filter(|r| *r < 0.0).map(|r| -r).sum();
    let on_battery = s.on_ac == Some(false) && discharge > 0.5;
    let mut p = Power::default();
    let wall = if on_battery {
        p.source = "battery";
        p.measured_w = SensorValue::of(discharge);
        // Ao recarregar, essa energia passa pela eficiência da fonte.
        discharge / (cfg.psu_efficiency / 100.0)
    } else {
        // Sem a primeira leitura da CPU a soma ficaria abaixo do real.
        if s.cpu.power_w == SensorValue::unavailable(WARMING_UP) {
            return p;
        }
        let mut sum = 0.0;
        let mut any = false;
        match s.cpu.power_w.get() {
            Some(w) => {
                sum += w;
                any = true;
            }
            None => p.missing.push("CPU"),
        }
        for g in s.gpus.iter().filter(|g| !g.integrated && !g.asleep) {
            match g.power_w.get() {
                Some(w) => {
                    sum += w;
                    any = true;
                }
                None => p.missing.push("GPU"),
            }
        }
        if !any {
            p.measured_w = SensorValue::unavailable("nenhum componente informa consumo neste PC");
            p.wall_w = p.measured_w.clone();
            p.cost_hour = p.measured_w.clone();
            p.cost_month = p.measured_w.clone();
            return p;
        }
        p.measured_w = SensorValue::of(sum);
        (sum + cfg.base_watts()) / (cfg.psu_efficiency / 100.0)
    };
    p.wall_w = SensorValue::of(wall);
    let hour = cost_per_hour(wall, cfg.kwh_price);
    p.cost_hour = SensorValue::of(hour);
    p.cost_month = SensorValue::of(hour * cfg.hours_per_day * 30.0);
    p
}

pub fn cost_per_hour(watts: f64, kwh_price: f64) -> f64 {
    watts / 1000.0 * kwh_price
}

fn native_rows(s: &Snapshot, cpu: &CpuSampler, bats: &[Battery]) -> Vec<Reading> {
    const W: &str = "Windows";
    let mut v = vec![];
    let c = &s.cpu;
    let hw = c.name.as_str();
    v.push(Reading::new(
        "cpu/temp",
        hw,
        "CPU",
        Kind::Temperature,
        c.temp.clone(),
        if c.temp_source.as_deref().is_some_and(|x| x.starts_with("Zona")) { "ACPI" } else { W },
    ));
    v.push(Reading::new("cpu/load", hw, "Uso total", Kind::Load, c.load.clone(), W));
    v.push(Reading::new("cpu/clock", hw, "Clock máximo entre núcleos", Kind::Clock, c.clock_mhz.clone(), W));
    v.push(Reading::new("cpu/clockavg", hw, "Clock médio", Kind::Clock, c.clock_avg_mhz.clone(), W));
    v.push(Reading::new("cpu/power", hw, "Pacote da CPU", Kind::Power, c.power_w.clone(), W));
    for (i, l) in c.cores.iter().enumerate() {
        v.push(Reading::new(
            format!("cpu/load/{i}"),
            hw,
            format!("Núcleo lógico {i}"),
            Kind::Load,
            SensorValue::of(*l as f64),
            W,
        ));
    }
    for (i, m) in c.core_clocks.iter().enumerate() {
        v.push(Reading::new(
            format!("cpu/clock/{i}"),
            hw,
            format!("Núcleo lógico {i}"),
            Kind::Clock,
            SensorValue::of(*m as f64),
            W,
        ));
    }
    for (n, w) in cpu.energy_rails() {
        v.push(Reading::new(format!("cpu/rail/{n}"), hw, rail_name(&n), Kind::Power, rail_power(&n, w), W));
    }
    for (n, t) in cpu.thermal_zones() {
        let short = n.trim_start_matches(r"\_TZ.").to_string();
        v.push(Reading::new(
            format!("acpi/{short}"),
            "Zonas térmicas ACPI",
            short,
            Kind::Temperature,
            SensorValue::of(t),
            "ACPI",
        ));
    }
    for g in &s.gpus {
        v.extend(g.readings());
    }
    v.push(Reading::new("ram/used", "Memória RAM", "Em uso", Kind::Data, SensorValue::of(s.ram.used / GB), W));
    v.push(Reading::new("ram/load", "Memória RAM", "Ocupação", Kind::Load, SensorValue::of(s.ram.load), W));
    let mb = |x: &SensorValue| x.clone().map(|b| b / 1e6);
    v.push(Reading::new("net/down", "Rede", "Recebendo", Kind::Throughput, mb(&s.net.down), W));
    v.push(Reading::new("net/up", "Rede", "Enviando", Kind::Throughput, mb(&s.net.up), W));
    v.push(Reading::new("disk/read", "Discos", "Leitura", Kind::Throughput, mb(&s.disk.down), W));
    v.push(Reading::new("disk/write", "Discos", "Gravação", Kind::Throughput, mb(&s.disk.up), W));
    v.push(Reading::new("disk/active", "Discos", "Tempo ativo", Kind::Load, s.disk_active.clone(), W));
    for (i, b) in bats.iter().enumerate() {
        v.push(Reading::new(
            format!("bat/{i}/rate"),
            &b.name,
            "Carga (+) / descarga (−)",
            Kind::Power,
            b.rate_w.clone(),
            W,
        ));
        v.push(Reading::new(format!("bat/{i}/volt"), &b.name, "Tensão", Kind::Voltage, b.voltage_v.clone(), W));
    }
    v
}

/// Memória ligada sempre gasta energia: zero quer dizer que o processador não mede esse canal.
fn rail_power(n: &str, w: f64) -> SensorValue {
    if w == 0.0 && n.to_uppercase().ends_with("_DRAM") {
        SensorValue::Unsupported
    } else {
        SensorValue::of(w)
    }
}

fn rail_name(n: &str) -> String {
    let u = n.to_uppercase();
    let s = u.rsplit('_').next().unwrap_or(&u);
    match s {
        "PKG" => "RAPL: pacote".into(),
        "PP0" => "RAPL: núcleos".into(),
        "PP1" => "RAPL: gráficos integrados".into(),
        "DRAM" => "RAPL: memória".into(),
        "PSYS" => "RAPL: plataforma".into(),
        _ => n.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(cpu: Option<f64>) -> Snapshot {
        let mut s = Snapshot::default();
        s.cpu.power_w = SensorValue::from_opt(cpu, SensorValue::Unsupported);
        s
    }

    #[test]
    fn canal_de_memoria_sem_medicao_nao_vira_zero_watt() {
        assert!(matches!(rail_power("RAPL_Package0_DRAM", 0.0), SensorValue::Unsupported));
        assert_eq!(rail_power("RAPL_Package0_DRAM", 2.5).get(), Some(2.5));
        // Vídeo integrado desligado gasta zero de verdade.
        assert_eq!(rail_power("RAPL_Package0_PP1", 0.0).get(), Some(0.0));
    }

    #[test]
    fn custo_da_referencia() {
        // 275 W a R$ 0,85/kWh ≈ R$ 0,23 por hora
        assert!((cost_per_hour(275.0, 0.85) - 0.23375).abs() < 1e-9);
    }

    #[test]
    fn consumo_soma_base_e_aplica_eficiencia() {
        let cfg = Config {
            other_watts: Some(40.0),
            psu_efficiency: 80.0,
            kwh_price: 1.0,
            hours_per_day: 10.0,
            ..Default::default()
        };
        let p = estimate_power(&snap(Some(60.0)), &[], &cfg);
        assert_eq!(p.wall_w, SensorValue::of(125.0));
        assert_eq!(p.cost_hour, SensorValue::of(0.125));
        assert_eq!(p.cost_month, SensorValue::of(37.5));
        assert!(p.missing.is_empty());
    }

    #[test]
    fn sem_sensor_de_consumo_nao_inventa_numero() {
        let p = estimate_power(&snap(None), &[], &Config::default());
        assert!(!p.wall_w.is_available());
        assert!(!p.cost_hour.is_available());
        assert_eq!(p.missing, vec!["CPU"]);
    }

    #[test]
    fn min_max_e_historico() {
        let mut t = SensorTable::default();
        let r = |v: SensorValue| vec![Reading::new("a", "h", "n", Kind::Load, v, "t")];
        t.update(r(SensorValue::RequiresAdmin));
        assert_eq!(t.list()[0].min, None);
        for v in [5.0, 9.0, 1.0] {
            t.update(r(SensorValue::of(v)));
        }
        t.update(r(SensorValue::Unsupported));
        let l = &t.list()[0];
        assert_eq!((l.min, l.max), (Some(1.0), Some(9.0)));
        assert_eq!(t.history("a"), vec![Some(5.0), Some(9.0), Some(1.0), None]);
        t.reset();
        assert_eq!(t.list()[0].max, None);
    }
}
