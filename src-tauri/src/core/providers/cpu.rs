//! CPU: carga por núcleo, clock efetivo, consumo (RAPL via Energy Meter) e zonas térmicas ACPI.

use super::Limit;
use crate::core::pdh::{Counter, Query};
use crate::core::reg::{self, Hive};
use crate::core::value::SensorValue;
use serde::Serialize;
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessorPerformanceInformation};
use windows::Win32::System::WindowsProgramming::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION as Perf;

const CPU_KEY: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuLive {
    pub name: String,
    pub load: SensorValue,
    pub cores: Vec<f32>,
    /// Núcleo lógico mais carregado.
    pub top_core: usize,
    /// Clock do núcleo mais rápido no intervalo.
    pub clock_mhz: SensorValue,
    pub clock_avg_mhz: SensorValue,
    pub core_clocks: Vec<f32>,
    pub power_w: SensorValue,
    pub temp: SensorValue,
    pub temp_source: Option<String>,
    pub limits: Vec<Limit>,
    /// `false` quando nenhuma fonte informa os motivos de limitação.
    pub limits_known: bool,
    /// % do desempenho máximo permitido pelo Windows/firmware (100 = sem limite).
    pub perf_limit: SensorValue,
    /// % do tempo gasto em DPCs e interrupções.
    pub dpc: f32,
    pub isr: f32,
}

impl Default for CpuLive {
    fn default() -> Self {
        Self {
            name: String::new(),
            load: SensorValue::unavailable("aguardando a primeira leitura"),
            cores: vec![],
            top_core: 0,
            clock_mhz: SensorValue::unavailable("aguardando a primeira leitura"),
            clock_avg_mhz: SensorValue::unavailable("aguardando a primeira leitura"),
            core_clocks: vec![],
            power_w: SensorValue::unavailable("aguardando a primeira leitura"),
            temp: SensorValue::unavailable("aguardando a primeira leitura"),
            temp_source: None,
            limits: vec![],
            limits_known: false,
            perf_limit: SensorValue::Unsupported,
            dpc: 0.0,
            isr: 0.0,
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Times {
    pub idle: i64,
    /// Inclui o tempo ocioso, como o Windows entrega.
    pub kernel: i64,
    pub user: i64,
    pub dpc: i64,
    pub isr: i64,
}

pub fn read_times() -> Vec<Times> {
    let mut buf = vec![Perf::default(); 256];
    let mut len = 0u32;
    let size = std::mem::size_of::<Perf>();
    let st = unsafe {
        NtQuerySystemInformation(
            SystemProcessorPerformanceInformation,
            buf.as_mut_ptr() as *mut _,
            (buf.len() * size) as u32,
            &mut len,
        )
    };
    if st.is_err() {
        return vec![];
    }
    buf.truncate(len as usize / size);
    buf.iter()
        .map(|p| Times {
            idle: p.IdleTime,
            kernel: p.KernelTime,
            user: p.UserTime,
            dpc: p.Reserved1[0],
            isr: p.Reserved1[1],
        })
        .collect()
}

/// (carga %, DPC %, ISR %) entre duas leituras do mesmo núcleo.
pub fn usage(a: &Times, b: &Times) -> (f64, f64, f64) {
    let total = (b.kernel - a.kernel) + (b.user - a.user);
    if total <= 0 {
        return (0.0, 0.0, 0.0);
    }
    let pct = |v: i64| (v as f64 / total as f64 * 100.0).clamp(0.0, 100.0);
    (100.0 - pct(b.idle - a.idle), pct(b.dpc - a.dpc), pct(b.isr - a.isr))
}

pub struct CpuSampler {
    pub name: String,
    base_mhz: f64,
    prev: Vec<Times>,
    pdh: Option<Query>,
    perf: Option<Counter>,
    limit: Option<Counter>,
    energy: Option<Counter>,
    zones: Option<Counter>,
}

impl Default for CpuSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuSampler {
    pub fn new() -> Self {
        let mut pdh = Query::new();
        let mut add = |p: &str| pdh.as_mut().and_then(|q| q.add(p));
        Self {
            name: cpu_name(),
            base_mhz: reg::read_u32(Hive::Hklm, CPU_KEY, "~MHz").unwrap_or(0) as f64,
            prev: read_times(),
            perf: add(r"\Processor Information(*)\% Processor Performance"),
            limit: add(r"\Processor Information(_Total)\% Performance Limit"),
            energy: add(r"\Energy Meter(*)\Power"),
            zones: add(r"\Thermal Zone Information(*)\High Precision Temperature"),
            pdh,
        }
    }

    pub fn sample(&mut self) -> CpuLive {
        let mut c = CpuLive { name: self.name.clone(), ..Default::default() };
        let now = read_times();
        if now.len() == self.prev.len() && !now.is_empty() {
            let u: Vec<_> = self.prev.iter().zip(&now).map(|(a, b)| usage(a, b)).collect();
            let n = u.len() as f64;
            c.load = SensorValue::of(u.iter().map(|x| x.0).sum::<f64>() / n);
            c.dpc = (u.iter().map(|x| x.1).sum::<f64>() / n) as f32;
            c.isr = (u.iter().map(|x| x.2).sum::<f64>() / n) as f32;
            c.cores = u.iter().map(|x| x.0 as f32).collect();
            c.top_core = c.cores.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|x| x.0).unwrap_or(0);
        }
        self.prev = now;

        let Some(q) = self.pdh.as_mut() else {
            let e = SensorValue::unavailable("contadores de desempenho do Windows desativados");
            c.clock_mhz = e.clone();
            c.clock_avg_mhz = e.clone();
            c.power_w = e.clone();
            c.temp = e;
            return c;
        };
        if !q.collect() {
            return c;
        }
        let perf = core_values(&q.array(self.perf));
        if perf.is_empty() || self.base_mhz <= 0.0 {
            c.clock_mhz = SensorValue::unavailable("o Windows não informa o clock efetivo");
            c.clock_avg_mhz = c.clock_mhz.clone();
        } else {
            let mhz: Vec<f64> = perf.iter().map(|p| p / 100.0 * self.base_mhz).collect();
            c.clock_mhz = SensorValue::of(mhz.iter().copied().fold(0.0, f64::max));
            c.clock_avg_mhz = SensorValue::of(mhz.iter().sum::<f64>() / mhz.len() as f64);
            c.core_clocks = mhz.iter().map(|v| *v as f32).collect();
        }
        c.power_w = match package_power(&q.array(self.energy)) {
            Some(w) => SensorValue::of(w),
            None => SensorValue::unavailable("o Windows não expõe o medidor de energia desta CPU"),
        };
        if let Some(l) = q.value(self.limit) {
            c.perf_limit = SensorValue::of(l);
        }
        // O Windows só informa *que* há limite; o motivo exato vem dos MSRs, pelo sidecar.
        if c.perf_limit.get().is_some_and(|l| l < 99.0) {
            c.limits.push(Limit::Policy);
        }
        let zones = q.array(self.zones);
        match hottest_zone(&zones) {
            Some((name, t)) => {
                c.temp = SensorValue::of(t);
                c.temp_source = Some(format!("Zona térmica ACPI ({name})"));
            }
            None => c.temp = SensorValue::Unsupported,
        }
        c
    }

    /// Medidores de energia do Windows: `(nome, watts)`.
    pub fn energy_rails(&self) -> Vec<(String, f64)> {
        self.pdh
            .as_ref()
            .map(|q| {
                q.array(self.energy)
                    .into_iter()
                    .filter(|(n, _)| n != "_Total")
                    .map(|(n, mw)| (n, mw / 1000.0))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn thermal_zones(&self) -> Vec<(String, f64)> {
        self.pdh
            .as_ref()
            .map(|q| q.array(self.zones).into_iter().filter_map(|(n, v)| zone_celsius(v).map(|c| (n, c))).collect())
            .unwrap_or_default()
    }
}

pub fn cpu_name() -> String {
    let raw = reg::read_str(Hive::Hklm, CPU_KEY, "ProcessorNameString").unwrap_or_default();
    clean_cpu_name(&raw)
}

/// "11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz" → "Intel Core i7-11800H"
pub fn clean_cpu_name(raw: &str) -> String {
    let mut s = raw.replace("(R)", "").replace("(TM)", "").replace("(tm)", "");
    if let Some(i) = s.find('@') {
        s.truncate(i);
    }
    let words: Vec<&str> = s.split_whitespace().filter(|w| !matches!(*w, "CPU" | "Processor")).collect();
    let mut s = words.join(" ");
    if let Some(i) = s.find("Gen Intel") {
        s = s[i + 4..].to_string();
    }
    // "AMD Ryzen 7 7800X3D 8-Core" → sem o sufixo de núcleos
    if let Some((head, tail)) = s.rsplit_once(' ') {
        if tail.ends_with("-Core") {
            s = head.to_string();
        }
    }
    if s.is_empty() {
        "Processador não identificado".into()
    } else {
        s
    }
}

/// Descarta totais ("0,_Total", "_Total") e ordena por grupo e núcleo.
fn core_values(items: &[(String, f64)]) -> Vec<f64> {
    let mut v: Vec<((u32, u32), f64)> = items
        .iter()
        .filter_map(|(n, x)| {
            let (g, c) = n.split_once(',')?;
            Some(((g.trim().parse().ok()?, c.trim().parse().ok()?), *x))
        })
        .collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

/// Soma os pacotes RAPL ("RAPL_Package0_PKG"). O contador vem em miliwatts.
fn package_power(items: &[(String, f64)]) -> Option<f64> {
    let pkg: Vec<f64> =
        items.iter().filter(|(n, v)| n.to_uppercase().ends_with("_PKG") && *v > 0.0).map(|x| x.1).collect();
    (!pkg.is_empty()).then(|| pkg.iter().sum::<f64>() / 1000.0)
}

/// Décimos de Kelvin → °C, descartando zonas sem leitura real.
fn zone_celsius(dk: f64) -> Option<f64> {
    let c = dk / 10.0 - 273.15;
    (5.0..125.0).contains(&c).then_some(c)
}

fn hottest_zone(items: &[(String, f64)]) -> Option<(String, f64)> {
    items
        .iter()
        .filter_map(|(n, v)| zone_celsius(*v).map(|c| (n.trim_start_matches(r"\_TZ.").to_string(), c)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carga_desconta_ocioso_do_kernel() {
        let a = Times::default();
        let b = Times { idle: 60, kernel: 70, user: 30, dpc: 2, isr: 1 };
        assert_eq!(usage(&a, &b), (40.0, 2.0, 1.0));
        assert_eq!(usage(&b, &b).0, 0.0);
    }

    #[test]
    fn nomes_de_cpu() {
        assert_eq!(clean_cpu_name("11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz"), "Intel Core i7-11800H");
        assert_eq!(clean_cpu_name("AMD Ryzen 7 7800X3D 8-Core Processor            "), "AMD Ryzen 7 7800X3D");
        assert_eq!(clean_cpu_name("Intel(R) Core(TM) i7-14700K"), "Intel Core i7-14700K");
        assert_eq!(clean_cpu_name(""), "Processador não identificado");
    }

    #[test]
    fn instancias_pdh() {
        let v = [("0,1", 90.0), ("0,_Total", 5.0), ("_Total", 5.0), ("0,0", 120.0), ("0,10", 70.0)]
            .map(|(n, x)| (n.to_string(), x));
        assert_eq!(core_values(&v), vec![120.0, 90.0, 70.0]);
        let e = [("RAPL_Package0_PKG", 45_000.0), ("RAPL_Package0_PP0", 30_000.0), ("_Total", 75_000.0)]
            .map(|(n, x)| (n.to_string(), x));
        assert_eq!(package_power(&e), Some(45.0));
        assert_eq!(package_power(&[]), None);
    }

    #[test]
    fn zonas_termicas_invalidas_sao_ignoradas() {
        let z = [(r"\_TZ.THM0", 3231.5), (r"\_TZ.BAD", 0.0), (r"\_TZ.HOT", 9999.0)].map(|(n, x)| (n.to_string(), x));
        let (n, t) = hottest_zone(&z).unwrap();
        assert_eq!(n, "THM0");
        assert!((t - 50.0).abs() < 0.01);
        assert!(hottest_zone(&z[1..]).is_none());
    }

    #[test]
    fn leitura_real_de_tempos() {
        assert!(!read_times().is_empty());
    }
}
