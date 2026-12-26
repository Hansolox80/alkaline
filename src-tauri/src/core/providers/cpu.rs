//! CPU: load per core, effective clock, power draw (RAPL through Energy Meter) and ACPI thermal zones.

use super::Limit;
use crate::core::cpuinfo;
use crate::core::pdh::{Counter, Query, Scratch};
use crate::core::reg::{self, Hive};
use crate::core::value::{SensorValue, WARMING_UP};
use crate::i18n::{msg, Text};
use serde::Serialize;
use windows::Wdk::System::SystemInformation::{
    NtQuerySystemInformation, SystemProcessorPerformanceInformation, SYSTEM_INFORMATION_CLASS,
};
use windows::Win32::Foundation::NTSTATUS;
use windows::Win32::System::Threading::GetActiveProcessorGroupCount;
use windows::Win32::System::WindowsProgramming::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION as Perf;

const CPU_KEY: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuLive {
    pub name: String,
    pub load: SensorValue,
    pub cores: Vec<f32>,
    /// Busiest logical core.
    pub top_core: usize,
    /// Clock of the fastest core in the interval.
    pub clock_mhz: SensorValue,
    pub clock_avg_mhz: SensorValue,
    pub core_clocks: Vec<f32>,
    /// How fast the cores run, in % of the base clock of each one.
    #[serde(skip)]
    pub pace: Option<f32>,
    pub power_w: SensorValue,
    pub temp: SensorValue,
    pub temp_source: Option<Text>,
    pub limits: Vec<Limit>,
    /// `false` when no source reports the throttling reasons.
    pub limits_known: bool,
    /// % of the maximum performance allowed by Windows/firmware (100 = no limit).
    pub perf_limit: SensorValue,
    /// % of the time spent on DPCs and interrupts.
    pub dpc: f32,
    pub isr: f32,
}

impl Default for CpuLive {
    fn default() -> Self {
        Self {
            name: String::new(),
            load: SensorValue::unavailable(WARMING_UP),
            cores: vec![],
            top_core: 0,
            clock_mhz: SensorValue::unavailable(WARMING_UP),
            clock_avg_mhz: SensorValue::unavailable(WARMING_UP),
            core_clocks: vec![],
            pace: None,
            power_w: SensorValue::unavailable(WARMING_UP),
            temp: SensorValue::unavailable(WARMING_UP),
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
    /// Includes the idle time, as Windows delivers it.
    pub kernel: i64,
    pub user: i64,
    pub dpc: i64,
    pub isr: i64,
}

windows::core::link!("ntdll.dll" "system" fn NtQuerySystemInformationEx(
    class: SYSTEM_INFORMATION_CLASS,
    input: *const u16,
    input_size: u32,
    output: *mut Perf,
    size: u32,
    used: *mut u32
) -> NTSTATUS);

/// Windows splits more than 64 logical processors into groups.
fn groups() -> u16 {
    unsafe { GetActiveProcessorGroupCount() }
}

/// Adds the processors of a group to `out`. Without `group`, it's the one of this thread, the only one on most PCs.
fn read_group(group: Option<u16>, raw: &mut Vec<Perf>, out: &mut Vec<Times>) -> bool {
    let one = std::mem::size_of::<Perf>();
    raw.resize(64, Perf::default());
    let (to, size, mut used) = (raw.as_mut_ptr(), (raw.len() * one) as u32, 0u32);
    let class = SystemProcessorPerformanceInformation;
    let st = unsafe {
        match group {
            Some(g) => NtQuerySystemInformationEx(class, &g, 2, to, size, &mut used),
            None => NtQuerySystemInformation(class, to as *mut _, size, &mut used),
        }
    };
    if st.is_err() {
        return false;
    }
    out.extend(raw.iter().take(used as usize / one).map(|p| Times {
        idle: p.IdleTime,
        kernel: p.KernelTime,
        user: p.UserTime,
        dpc: p.Reserved1[0],
        isr: p.Reserved1[1],
    }));
    true
}

/// What each logical processor has done since Windows started. `raw` is only memory to be used again.
fn read_times(raw: &mut Vec<Perf>, out: &mut Vec<Times>) {
    out.clear();
    let n = groups();
    if n > 1 && (0..n).all(|g| read_group(Some(g), raw, out)) {
        return;
    }
    out.clear();
    read_group(None, raw, out);
}

/// (load %, DPC %, ISR %) between two readings of the same core.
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
    /// Base clock of each logical processor, and the one that the registry gives for all of them.
    own_mhz: Vec<u32>,
    base_mhz: f64,
    prev: Vec<Times>,
    now: Vec<Times>,
    raw: Vec<Perf>,
    pdh: Option<Query>,
    perf: Option<Counter>,
    limit: Option<Counter>,
    energy: Option<Counter>,
    zones: Option<Counter>,
    scratch: Scratch,
    /// (group, core) and % of the base clock.
    clocks: Vec<((u32, u32), f64)>,
    /// Energy meters of Windows, in watts.
    pub rails: Named,
    /// ACPI zones, in °C. They are places on the motherboard, some with a fixed value, so they never stand in for the CPU
    /// temperature.
    pub thermal: Named,
}

/// Names with a value, in the memory of the last reading.
#[derive(Default)]
pub struct Named {
    list: Vec<(String, f64)>,
    used: usize,
}

impl Named {
    fn clear(&mut self) {
        self.used = 0;
    }

    fn put(&mut self, name: &str, v: f64) {
        match self.list.get_mut(self.used) {
            Some(x) => {
                if x.0 != name {
                    x.0.clear();
                    x.0.push_str(name);
                }
                x.1 = v;
            }
            None => self.list.push((name.to_string(), v)),
        }
        self.used += 1;
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, f64)> {
        self.list[..self.used].iter().map(|(n, v)| (n.as_str(), *v))
    }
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
        let (mut raw, mut prev) = (vec![], vec![]);
        read_times(&mut raw, &mut prev);
        Self {
            name: cpu_name(),
            own_mhz: cpuinfo::base_clocks(),
            base_mhz: cpuinfo::registry_mhz().unwrap_or(0) as f64,
            prev,
            now: vec![],
            raw,
            perf: add(r"\Processor Information(*)\% Processor Performance"),
            limit: add(r"\Processor Information(_Total)\% Performance Limit"),
            energy: add(r"\Energy Meter(*)\Power"),
            zones: add(r"\Thermal Zone Information(*)\High Precision Temperature"),
            pdh,
            scratch: Scratch::default(),
            clocks: vec![],
            rails: Named::default(),
            thermal: Named::default(),
        }
    }

    pub fn sample(&mut self) -> CpuLive {
        let mut c = CpuLive { name: self.name.clone(), ..Default::default() };
        read_times(&mut self.raw, &mut self.now);
        if self.now.len() == self.prev.len() && !self.now.is_empty() {
            let n = self.now.len() as f64;
            let (mut load, mut dpc, mut isr) = (0.0, 0.0, 0.0);
            c.cores.reserve_exact(self.now.len());
            for (a, b) in self.prev.iter().zip(&self.now) {
                let u = usage(a, b);
                (load, dpc, isr) = (load + u.0, dpc + u.1, isr + u.2);
                c.cores.push(u.0 as f32);
            }
            c.load = SensorValue::of(load / n);
            (c.dpc, c.isr) = ((dpc / n) as f32, (isr / n) as f32);
            c.top_core = c.cores.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|x| x.0).unwrap_or(0);
        }
        std::mem::swap(&mut self.prev, &mut self.now);
        self.rails.clear();
        self.thermal.clear();

        let Some(q) = self.pdh.as_mut() else {
            let e = SensorValue::unavailable(msg::cpu_no_counters());
            c.clock_mhz = e.clone();
            c.clock_avg_mhz = e.clone();
            c.power_w = e;
            return c;
        };
        if !q.collect() {
            return c;
        }
        self.clocks.clear();
        q.each(self.perf, &mut self.scratch, |n, v| self.clocks.extend(core_of(n).map(|c| (c, v))));
        self.clocks.sort_unstable_by_key(|x| x.0);
        if self.clocks.is_empty() || self.base_mhz <= 0.0 {
            c.clock_mhz = SensorValue::unavailable(msg::cpu_no_clock());
            c.clock_avg_mhz = c.clock_mhz.clone();
        } else {
            let mhz = || self.clocks.iter().map(|(core, p)| clock_of(*core, *p, &self.own_mhz, self.base_mhz));
            let n = self.clocks.len() as f64;
            c.clock_mhz = SensorValue::of(mhz().fold(0.0, f64::max));
            c.clock_avg_mhz = SensorValue::of(mhz().sum::<f64>() / n);
            c.pace = Some((self.clocks.iter().map(|x| x.1).sum::<f64>() / n) as f32);
            c.core_clocks = mhz().map(|v| v as f32).collect();
        }
        q.each(self.energy, &mut self.scratch, |n, mw| {
            if n != "_Total" {
                self.rails.put(n, mw / 1000.0);
            }
        });
        q.each(self.zones, &mut self.scratch, |n, v| {
            if let Some(v) = zone_celsius(v) {
                self.thermal.put(n, v);
            }
        });
        c.power_w = match package_power(self.rails.iter()) {
            Some(w) => SensorValue::of(w),
            None => SensorValue::unavailable(msg::cpu_no_power()),
        };
        if let Some(l) = q.value(self.limit) {
            c.perf_limit = SensorValue::of(l);
        }
        // Windows only tells *that* there is a limit; the exact reason comes from the MSRs, through the sidecar.
        if c.perf_limit.get().is_some_and(|l| l < 99.0) {
            c.limits.push(Limit::Policy);
        }
        c
    }
}

pub fn cpu_name() -> String {
    let raw = reg::read_str(Hive::Hklm, CPU_KEY, "ProcessorNameString").unwrap_or_default();
    clean_cpu_name(&raw)
}

/// "11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz" → "Intel Core i7-11800H"
pub fn clean_cpu_name(raw: &str) -> String {
    let mut s = raw.replace("(R)", "").replace("(TM)", "").replace("(tm)", "");
    // "@ 2.30GHz", and the graphics, which have a line of their own.
    for end in ["@", " with Radeon", " w/ Radeon"] {
        if let Some(i) = s.find(end) {
            s.truncate(i);
        }
    }
    let words: Vec<&str> = s.split_whitespace().filter(|w| !matches!(*w, "CPU" | "Processor")).collect();
    let mut s = words.join(" ");
    if let Some(i) = s.find("Gen Intel") {
        s = s[i + 4..].to_string();
    }
    // "AMD Ryzen 7 7800X3D 8-Core" → without the suffix with the cores
    if let Some((head, tail)) = s.rsplit_once(' ') {
        if tail.ends_with("-Core") {
            s = head.to_string();
        }
    }
    if s.is_empty() {
        msg::cpu_unknown().to_string()
    } else {
        s
    }
}

/// Clock of a core, from the counter that tells it in % of its base clock. On hybrid CPUs each kind of core has its own.
fn clock_of((_, core): (u32, u32), percent: f64, own: &[u32], whole: f64) -> f64 {
    let base = own.get(core as usize).filter(|mhz| **mhz > 0).map_or(whole, |mhz| f64::from(*mhz));
    percent / 100.0 * base
}

/// "0,3" → group 0, core 3. The totals ("0,_Total", "_Total") aren't cores.
fn core_of(name: &str) -> Option<(u32, u32)> {
    let (g, c) = name.split_once(',')?;
    Some((g.trim().parse().ok()?, c.trim().parse().ok()?))
}

/// Adds up the RAPL packages ("RAPL_Package0_PKG"), in watts.
fn package_power<'a>(rails: impl Iterator<Item = (&'a str, f64)>) -> Option<f64> {
    let is_package =
        |n: &str| n.len() >= 4 && n.is_char_boundary(n.len() - 4) && n[n.len() - 4..].eq_ignore_ascii_case("_PKG");
    rails.filter(|(n, v)| is_package(n) && *v > 0.0).map(|x| x.1).reduce(|a, b| a + b)
}

/// Tenths of a kelvin → °C, dropping zones without a real reading.
fn zone_celsius(dk: f64) -> Option<f64> {
    let c = dk / 10.0 - 273.15;
    (5.0..125.0).contains(&c).then_some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_load_subtracts_idle_from_kernel_time() {
        let a = Times::default();
        let b = Times { idle: 60, kernel: 70, user: 30, dpc: 2, isr: 1 };
        assert_eq!(usage(&a, &b), (40.0, 2.0, 1.0));
        assert_eq!(usage(&b, &b).0, 0.0);
    }

    #[test]
    fn cpu_names() {
        assert_eq!(clean_cpu_name("11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz"), "Intel Core i7-11800H");
        assert_eq!(clean_cpu_name("AMD Ryzen 7 7800X3D 8-Core Processor            "), "AMD Ryzen 7 7800X3D");
        assert_eq!(clean_cpu_name("Intel(R) Core(TM) i7-14700K"), "Intel Core i7-14700K");
        // The graphics have their own line in every screen.
        assert_eq!(clean_cpu_name("AMD Ryzen 7 5700G with Radeon Graphics         "), "AMD Ryzen 7 5700G");
        assert_eq!(clean_cpu_name("AMD Ryzen AI 9 HX 370 w/ Radeon 890M"), "AMD Ryzen AI 9 HX 370");
        assert_eq!(clean_cpu_name("AMD RYZEN AI MAX+ PRO 395 w/ Radeon 8060S"), "AMD RYZEN AI MAX+ PRO 395");
        assert_eq!(clean_cpu_name(""), "Unknown processor");
    }

    /// Core Ultra 7 155H: 12 threads of 1.4 GHz, 8 of 0.9 and 2 of 0.7. The registry says 2995 for all of them, and the fast ones
    /// looked like 5.85 GHz on a chip that stops at 4.8.
    #[test]
    fn each_kind_of_core_has_its_own_base_clock() {
        let own: Vec<u32> = [vec![1400; 12], vec![900; 8], vec![700; 2]].concat();
        let mhz = |core, percent| clock_of((0, core), percent, &own, 2995.0).round();
        assert_eq!((mhz(0, 343.0), mhz(12, 420.0), mhz(21, 100.0)), (4802.0, 3780.0, 700.0));
        // Without the list, the clock of the registry is what there is.
        assert_eq!(clock_of((0, 3), 200.0, &[], 2304.0), 4608.0);
        assert_eq!(clock_of((1, 80), 100.0, &[2900; 64], 2900.0), 2900.0);
    }

    #[test]
    fn pdh_instances() {
        assert_eq!(["0,1", "1, 10", "0,_Total", "_Total"].map(core_of), [Some((0, 1)), Some((1, 10)), None, None]);
        let e = [("RAPL_Package0_PKG", 45.0), ("rapl_package1_pkg", 5.0), ("RAPL_Package0_PP0", 30.0), ("é", 9.0)];
        assert_eq!(package_power(e.into_iter()), Some(50.0));
        assert_eq!(package_power([("RAPL_Package0_PKG", 0.0)].into_iter()), None);
    }

    #[test]
    fn names_take_the_memory_of_the_last_reading() {
        let mut n = Named::default();
        for (a, b) in [("PKG", "PP0"), ("PKG", "PP0"), ("DRAM", "PKG")] {
            n.clear();
            n.put(a, 1.0);
            n.put(b, 2.0);
            assert_eq!(n.iter().collect::<Vec<_>>(), [(a, 1.0), (b, 2.0)]);
        }
        n.clear();
        n.put("PKG", 3.0);
        assert_eq!(n.iter().collect::<Vec<_>>(), [("PKG", 3.0)]);
    }

    #[test]
    fn invalid_thermal_zones_are_ignored() {
        assert!((zone_celsius(3231.5).unwrap() - 50.0).abs() < 0.01);
        assert_eq!((zone_celsius(0.0), zone_celsius(9999.0)), (None, None));
    }

    #[test]
    fn real_reading_of_times() {
        let mut t = vec![Times::default(); 3];
        read_times(&mut vec![], &mut t);
        let (n, room) = (t.len(), t.capacity());
        assert!(n > 0);
        read_times(&mut vec![], &mut t);
        assert_eq!((t.len(), t.capacity()), (n, room), "the second reading uses the memory of the first");
    }

    /// Windows splits more than 64 logical processors into groups, and the ordinary question only tells about one.
    #[test]
    fn each_group_of_processors_is_read() {
        let mut all = vec![];
        read_times(&mut vec![], &mut all);
        let mut sum = 0;
        for g in 0..groups() {
            let mut one = vec![];
            // Wine doesn't know this question.
            if !read_group(Some(g), &mut vec![], &mut one) {
                return;
            }
            sum += one.len();
        }
        assert_eq!(sum, all.len());
        assert!(!read_group(Some(groups()), &mut vec![], &mut vec![]), "a group that doesn't exist");
    }
}
