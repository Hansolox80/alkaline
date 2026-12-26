//! Fixed traits of the CPU: topology, caches, instructions and virtualization.

use super::reg::{self, Hive, RegValue};
use super::win::read_pod;
use serde::Serialize;
use windows::Win32::System::Power::{CallNtPowerInformation, ProcessorInformation, PROCESSOR_POWER_INFORMATION};
use windows::Win32::System::SystemInformation::{GetLogicalProcessorInformationEx, RelationAll};
use windows::Win32::System::Threading::{IsProcessorFeaturePresent, PF_VIRT_FIRMWARE_ENABLED};

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Topology {
    pub packages: u32,
    pub cores: u32,
    pub threads: u32,
    /// Performance and efficiency cores; zero when the CPU isn't hybrid.
    pub p_cores: u32,
    pub e_cores: u32,
    pub l1d: u64,
    pub l1i: u64,
    pub l2: u64,
    pub l3: u64,
    /// Efficiency class of each logical processor (higher = faster).
    #[serde(skip)]
    pub class_of: Vec<u8>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuInfo {
    pub name: String,
    pub vendor: String,
    pub family: u32,
    pub model: u32,
    pub stepping: u32,
    pub microcode: Option<String>,
    /// On hybrid CPUs, the one of the performance cores.
    pub base_mhz: Option<u32>,
    /// Base clock of the efficiency cores.
    pub e_base_mhz: Option<u32>,
    pub topology: Topology,
    pub features: Vec<&'static str>,
    /// Virtualization enabled in the BIOS.
    pub virtualization: bool,
    /// Windows already runs on top of the hypervisor (VBS, Hyper-V, WSL2).
    pub hypervisor: bool,
}

/// SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX list with every type.
fn relations() -> Vec<u8> {
    unsafe {
        let mut len = 0;
        let _ = GetLogicalProcessorInformationEx(RelationAll, None, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        if len == 0
            || GetLogicalProcessorInformationEx(RelationAll, Some(buf.as_mut_ptr() as *mut _), &mut len).is_err()
        {
            return vec![];
        }
        std::slice::from_raw_parts(buf.as_ptr() as *const u8, len as usize).to_vec()
    }
}

pub fn topology() -> Topology {
    parse_topology(&relations())
}

/// Size of the L1 data, L2 and L3 caches that serve a logical processor.
pub fn caches_of(group: u16, bit: u8) -> [u64; 3] {
    parse_caches(&relations(), group, bit)
}

fn parse_caches(b: &[u8], group: u16, bit: u8) -> [u64; 3] {
    let mut out = [0; 3];
    // RelationCache; type 1 is the instruction cache.
    for r in records(b).filter(|(kind, r)| *kind == 2 && read_pod::<u32>(r, 16) != Some(1)).map(|(_, r)| r) {
        let (mask, g) = (read_pod::<u64>(r, 40).unwrap_or(0), read_pod::<u16>(r, 48).unwrap_or(0));
        let level = read_pod::<u8>(r, 8).and_then(|level| out.get_mut(level.checked_sub(1)? as usize));
        if let Some(size) = level.filter(|_| g == group && mask & (1 << bit) != 0) {
            *size = read_pod::<u32>(r, 12).unwrap_or(0) as u64;
        }
    }
    out
}

/// Walks through SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX: what each record is about, and its bytes.
fn records(b: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    let mut o = 0;
    std::iter::from_fn(move || {
        let (kind, size) = (read_pod::<u32>(b, o)?, read_pod::<u32>(b, o + 4)? as usize);
        let r = b.get(o..o + size).filter(|r| r.len() >= 8)?;
        o += size;
        Some((kind, r))
    })
}

/// Logical processor where the single-thread tests run: of the fastest type and away from the first one, which handles
/// most of the interrupts.
pub fn best_cpu() -> (u16, u8) {
    let class = topology().class_of;
    let top = class.iter().copied().max().unwrap_or(0);
    let all = super::win::processors();
    let fast = |i: &usize| class.get(*i).is_none_or(|c| *c == top);
    let i = (0..all.len()).filter(fast).step_by(2).nth(1).or_else(|| (0..all.len()).find(fast)).unwrap_or(0);
    all.get(i).copied().unwrap_or((0, 0))
}

fn parse_topology(b: &[u8]) -> Topology {
    let mut t = Topology::default();
    let mut classes: Vec<(u8, u64, u16)> = vec![];
    for (kind, r) in records(b) {
        let byte = |at: usize| r.get(at).copied().unwrap_or(0);
        match kind {
            // RelationProcessorCore: Flags, EfficiencyClass, 20 reserved, GroupCount, GROUP_AFFINITY[]
            0 => {
                t.cores += 1;
                let mask = read_pod::<u64>(r, 32).unwrap_or(0);
                let group = read_pod::<u16>(r, 40).unwrap_or(0);
                t.threads += mask.count_ones();
                classes.push((byte(9), mask, group));
            }
            // RelationCache: Level, Associativity, LineSize, CacheSize, Type
            2 => {
                let size = read_pod::<u32>(r, 12).unwrap_or(0) as u64;
                match (byte(8), read_pod::<u32>(r, 16).unwrap_or(0)) {
                    (1, 1) => t.l1i += size,
                    (1, _) => t.l1d += size,
                    (2, _) => t.l2 += size,
                    (3, _) => t.l3 += size,
                    _ => {}
                }
            }
            3 => t.packages += 1,
            _ => {}
        }
    }
    t.class_of = vec![0; t.threads as usize];
    for (class, mask, group) in &classes {
        for bit in 0..64 {
            if mask & (1 << bit) != 0 {
                if let Some(c) = t.class_of.get_mut(*group as usize * 64 + bit) {
                    *c = *class;
                }
            }
        }
    }
    let top = classes.iter().map(|c| c.0).max().unwrap_or(0);
    let low = classes.iter().map(|c| c.0).min().unwrap_or(0);
    if top != low {
        t.p_cores = classes.iter().filter(|c| c.0 == top).count() as u32;
        t.e_cores = t.cores - t.p_cores;
    }
    t
}

const CPU_KEY: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";

/// Base clock of each logical processor, without the turbo. Empty when Windows doesn't answer.
///
/// The registry (`~MHz`) has the same number for all of them, and on hybrid CPUs it's the base clock of none: a Core Ultra 7
/// 155H says 2995 there, with cores of 1400, 900 and 700.
pub fn base_clocks() -> Vec<u32> {
    let mut all = vec![PROCESSOR_POWER_INFORMATION::default(); super::win::processors().len()];
    let size = std::mem::size_of_val(&all[..]) as u32;
    let st = unsafe { CallNtPowerInformation(ProcessorInformation, None, 0, Some(all.as_mut_ptr().cast()), size) };
    if st.is_err() {
        return vec![];
    }
    let mut out = vec![0; all.len()];
    for p in all {
        if let Some(mhz) = out.get_mut(p.Number as usize) {
            *mhz = p.MaxMhz;
        }
    }
    out
}

/// Base clock of the fast cores and, on hybrid CPUs, of the others, from the clock and the class of each thread.
fn bases(own: &[u32], class: &[u8], registry: Option<u32>) -> (Option<u32>, Option<u32>) {
    let top = class.iter().max();
    let of = |fast| own.iter().zip(class).filter(|(_, c)| (Some(*c) == top) == fast).map(|x| *x.0).max();
    match of(true).filter(|mhz| *mhz > 0) {
        Some(mhz) => (Some(mhz), of(false).filter(|mhz| *mhz > 0)),
        None => (registry, None),
    }
}

/// Base clock of the CPU, without the turbo. On hybrid CPUs, the one of the performance cores.
pub fn base_mhz() -> Option<u32> {
    bases(&base_clocks(), &topology().class_of, registry_mhz()).0
}

/// What Windows measured when it started, the same for every core.
pub fn registry_mhz() -> Option<u32> {
    reg::read_u32(Hive::Hklm, CPU_KEY, "~MHz")
}

/// The CPU raises its clock above the base by itself: Turbo Boost on Intel, Core Performance Boost on AMD. Off in the BIOS
/// counts as not having it.
pub fn has_turbo() -> bool {
    use std::arch::x86_64::__cpuid;
    let (intel, amd) = (__cpuid(0).eax >= 6, __cpuid(0x8000_0000).eax >= 0x8000_0007);
    (intel && __cpuid(6).eax & (1 << 1) != 0) || (amd && __cpuid(0x8000_0007).edx & (1 << 9) != 0)
}

/// Highest clock of a single core with the turbo. Intel CPUs declare it, and on the others the firmware does.
pub fn turbo_mhz(base: u32) -> Option<u32> {
    use std::arch::x86_64::__cpuid;
    let declared = std::thread::spawn(|| {
        // On hybrid CPUs each type of core answers for itself.
        let (group, bit) = best_cpu();
        super::load::pin(group, bit);
        (__cpuid(0).eax >= 0x16).then(|| __cpuid(0x16).ebx & 0xFFFF)
    });
    let own = declared.join().ok().flatten();
    own.and_then(|m| plausible(base, m)).or_else(|| plausible(base, super::smbios::read().cpu_max_mhz?))
}

/// The firmware of some boards has there the highest clock that the socket takes, such as 8300 MHz.
fn plausible(base: u32, turbo: u32) -> Option<u32> {
    (turbo > base && turbo <= base.saturating_mul(5).min(6500)).then_some(turbo)
}

pub fn read() -> CpuInfo {
    use std::arch::x86_64::__cpuid;
    let l0 = __cpuid(0);
    let vendor: Vec<u8> = [l0.ebx, l0.edx, l0.ecx].iter().flat_map(|v| v.to_le_bytes()).collect();
    let l1 = __cpuid(1);
    let (family, model, stepping) = signature(l1.eax);
    let hypervisor = l1.ecx & (1 << 31) != 0;
    let mut features = vec![];
    macro_rules! feat {
        ($($n:tt => $label:literal),* $(,)?) => { $( if std::is_x86_feature_detected!($n) { features.push($label); } )* };
    }
    feat!("sse4.2" => "SSE4.2", "aes" => "AES-NI", "avx" => "AVX", "avx2" => "AVX2", "fma" => "FMA3", "f16c" => "F16C", "avx512f" => "AVX-512", "sha" => "SHA");
    // Same operation with two encodings: the one of AVX-512 and the shorter one, for CPUs without it.
    if std::is_x86_feature_detected!("avx512vnni") || std::is_x86_feature_detected!("avxvnni") {
        features.push("VNNI");
    }
    let microcode = match reg::read(Hive::Hklm, CPU_KEY, "Update Revision") {
        // The 4 high bytes hold the revision.
        Ok(Some(RegValue::Binary(b))) => read_pod::<u32>(&b, if b.len() >= 8 { 4 } else { 0 })
            .filter(|v| *v != 0)
            .or_else(|| read_pod::<u32>(&b, 0))
            .map(|v| format!("0x{v:X}")),
        _ => None,
    };
    let topology = topology();
    let (base_mhz, e_base_mhz) = bases(&base_clocks(), &topology.class_of, registry_mhz());
    CpuInfo {
        name: super::providers::cpu::cpu_name(),
        vendor: String::from_utf8_lossy(&vendor).into_owned(),
        family,
        model,
        stepping,
        microcode,
        base_mhz,
        e_base_mhz,
        topology,
        features,
        virtualization: hypervisor || unsafe { IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED).as_bool() },
        hypervisor,
    }
}

fn signature(eax: u32) -> (u32, u32, u32) {
    let (base_f, base_m) = ((eax >> 8) & 0xF, (eax >> 4) & 0xF);
    let family = if base_f == 0xF { base_f + ((eax >> 20) & 0xFF) } else { base_f };
    let model = if base_f == 0x6 || base_f == 0xF { base_m | ((eax >> 12) & 0xF0) } else { base_m };
    (family, model, eax & 0xF)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::shake;

    #[test]
    fn the_turbo_is_above_the_base_or_unknown() {
        assert_eq!(plausible(2300, 4600), Some(4600));
        assert_eq!(plausible(1100, 4700), Some(4700));
        assert_eq!([plausible(3600, 3600), plausible(3600, 0), plausible(3600, 8300)], [None; 3]);
        if let Some(base) = base_mhz() {
            assert!(turbo_mhz(base).is_none_or(|t| t > base));
        }
    }

    #[test]
    fn cpuid_signature() {
        // i7-11800H (Tiger Lake-H) and Ryzen 7 5800X (Vermeer)
        assert_eq!(signature(0x0008_06D1), (6, 0x8D, 1));
        assert_eq!(signature(0x00A2_0F12), (0x19, 0x21, 2));
    }

    #[test]
    fn the_real_topology_makes_sense() {
        let t = topology();
        assert!(t.cores >= 1 && t.threads >= t.cores, "{t:?}");
        assert_eq!(t.class_of.len(), t.threads as usize);
    }

    #[test]
    fn hybrid_topology() {
        let core = |class: u8, mask: u64| {
            let mut r = vec![0u8; 48];
            r[4..8].copy_from_slice(&48u32.to_le_bytes());
            r[9] = class;
            r[30] = 1;
            r[32..40].copy_from_slice(&mask.to_le_bytes());
            r
        };
        let mut cache = vec![0u8; 52];
        for (at, value) in [(0, 2), (4, 52), (8, 2), (12, 2 << 20), (40, 0b11)] {
            cache[at..at + 4].copy_from_slice(&u32::to_le_bytes(value));
        }
        let b = [core(1, 0b11), core(0, 0b100), core(0, 0b1000), cache].concat();
        shake::bytes(&b, |b| drop(parse_topology(b)));
        shake::bytes(&b, |b| assert!(parse_caches(b, 0, 1)[0] < u64::MAX));
        assert_eq!((parse_caches(&b, 0, 1), parse_caches(&b, 0, 2)), ([0, 2 << 20, 0], [0; 3]));
        let t = parse_topology(&b);
        assert_eq!((t.cores, t.threads, t.p_cores, t.e_cores, t.l2), (3, 4, 1, 2, 2 << 20));
        assert_eq!(t.class_of, vec![1, 1, 0, 0]);
    }

    #[test]
    fn base_clocks_of_a_hybrid_cpu() {
        let own = [vec![1400; 12], vec![900; 8], vec![700; 2]].concat();
        let class = [vec![2; 12], vec![1; 8], vec![0; 2]].concat();
        assert_eq!(bases(&own, &class, Some(2995)), (Some(1400), Some(900)));
        // Without two kinds of core there is only one base clock, whatever each thread says.
        assert_eq!(bases(&[2304; 16], &[0; 16], Some(2304)), (Some(2304), None));
        // Windows didn't answer: the registry has the clock of the whole CPU.
        assert_eq!(bases(&[], &class, Some(2995)), (Some(2995), None));
        assert_eq!(bases(&[], &[], None), (None, None));
    }

    #[test]
    fn full_reading() {
        let c = read();
        assert!(!c.name.is_empty());
        assert!(c.family > 0);
    }
}
