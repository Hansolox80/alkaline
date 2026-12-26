//! What matters in this PC for running AI: how much memory, how fast it is and what does the math. Everything comes from
//! Windows, from the drivers or from alkaline's own benchmarks, and each number says where it came from.

use super::gpus;
use crate::core::llm::{self, Room, DRIVER, GB, SYSTEM};
use crate::core::providers::gpu::{GpuHub, Vendor};
use crate::core::sys::storage::{self, PhysicalDisk};
use crate::core::{runtime, win, Ctx, Res};
use crate::i18n::{msg, Key, Text};
use crate::modules::{bench, system};
use parking_lot::Mutex;
use serde::Serialize;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What Windows keeps of the card even with everything closed, as a part of the total.
const RESERVED: f64 = 0.04;
/// RAM left alone when the question is "what fits now?".
const MARGIN: f64 = GB;
/// Memory taken by an integrated GPU in the BIOS from which it's worth treating it as a card of its own.
const LARGE_SHARE: f64 = 8.0 * GB;
/// Part of the theoretical speed of the RAM that a program reaches when it reads everything in order.
const RAM_REAL: f64 = 0.8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// By alkaline's benchmarks, on this PC.
    Measured,
    /// From the clock and the bus width that the driver or the BIOS report.
    Calculated,
    /// From the specifications of the model.
    Table,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Speed {
    /// GB/s for memories, MB/s for drives.
    pub value: f64,
    pub source: Source,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    pub id: String,
    pub name: String,
    pub vendor: Vendor,
    pub integrated: bool,
    pub asleep: bool,
    /// Its own memory, in bytes. On integrated graphics, what the BIOS set aside for them.
    pub total: f64,
    pub free: Option<f64>,
    pub speed: Option<Speed>,
    /// CUDA compute capability.
    pub compute: Option<(u32, u32)>,
    /// PCI Express: generation and lanes, in use and at most.
    pub link: Option<(u32, u32, u32, u32)>,
}

impl Gpu {
    /// Models live in its memory: a card, or an integrated GPU with a large part of the RAM reserved for it.
    pub fn holds_models(&self) -> bool {
        self.total >= if self.integrated { LARGE_SHARE } else { GB } && self.speed.is_some()
    }

    /// Its memory with every program closed: Windows always keeps a part.
    pub fn usable(&self) -> f64 {
        self.total * (1.0 - RESERVED)
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ram {
    pub total: f64,
    pub free: f64,
    pub speed: Option<Speed>,
    pub channels: Option<u32>,
    pub mts: Option<u32>,
    pub kind: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cpu {
    pub name: String,
    pub cores: u32,
    pub threads: u32,
    pub p_cores: u32,
    pub e_cores: u32,
    pub features: Vec<&'static str>,
    /// Best number of threads to write the answer and to read the prompt.
    pub best: u32,
    pub batch: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    pub letter: String,
    pub model: String,
    pub bus: String,
    /// `ssd`, `hdd` or `unknown`.
    pub media: &'static str,
    /// Sequential read, in MB/s.
    pub speed: Option<Speed>,
}

impl Drive {
    /// Time to read a file of this size.
    pub fn seconds(&self, bytes: f64) -> Option<f64> {
        self.speed.filter(|s| s.value > 0.0).map(|s| bytes / (s.value * 1e6))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    Vram,
    Bandwidth,
    Ram,
    Acceleration,
    Instructions,
    Storage,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Points {
    pub axis: Axis,
    /// From 0 to 100. `null` = there's no reading, and it doesn't count.
    pub points: Option<f64>,
    pub weight: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Excellent,
    Good,
    Basic,
    Limited,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Score {
    pub total: f64,
    pub tier: Tier,
    pub axes: Vec<Points>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    pub gpus: Vec<Gpu>,
    pub ram: Ram,
    pub cpu: Cpu,
    pub drive: Option<Drive>,
    pub portable: bool,
    pub vulkan: Option<String>,
    /// Bytes of the cards with every program closed. `null` = no card holds models.
    pub usable: Option<f64>,
    pub score: Score,
    /// Part of the model for each card that holds models, in the order of `gpus`. Only with more than one.
    pub split: Option<Vec<f64>>,
    pub notes: Vec<Text>,
    #[serde(skip)]
    pub room: Option<Room>,
    #[serde(skip)]
    pub room_now: Option<Room>,
    /// Bytes on the card of the model that alkaline has open. `room_now` counts them, because it leaves first.
    #[serde(skip)]
    pub open: f64,
}

fn scale(v: f64, low: f64, high: f64) -> f64 {
    ((v / low).ln() / (high / low).ln() * 100.0).clamp(0.0, 100.0)
}

/// Threads for a program like llama.cpp. The two threads of a core share the same math unit, and a slow core makes the
/// fast ones wait at every step: one thread for each performance core is the best number to write the answer.
pub fn threads(cores: u32, p_cores: u32) -> (u32, u32) {
    let all = cores.max(1);
    (if p_cores > 0 { p_cores } else { all }, all)
}

/// Memory of the cards that hold models, joined. The speed is the average weighted by the memory of each one.
fn join(rooms: &[Room]) -> Option<Room> {
    let bytes: f64 = rooms.iter().map(|r| r.bytes).sum();
    let time: f64 = rooms.iter().map(|r| r.bytes / r.gbps).sum();
    // Each extra card has its own copy of the driver.
    let extra = DRIVER * rooms.len().saturating_sub(1) as f64;
    (time > 0.0).then(|| Room { bytes: (bytes - extra).max(0.0), gbps: bytes / time })
}

pub fn score(gpus: &[Gpu], room: Option<Room>, ram: &Ram, cpu: &Cpu, drive: Option<&Drive>, vulkan: bool) -> Score {
    let card = gpus.iter().filter(|g| g.holds_models()).max_by(|a, b| a.total.total_cmp(&b.total));
    let has = |f: &str| cpu.features.contains(&f);
    let vram = card
        .map_or(0.0, |_| scale(gpus.iter().filter(|g| g.holds_models()).map(|g| g.total).sum::<f64>() / GB, 2.0, 32.0));
    let gbps = room.map(|r| r.gbps).or(ram.speed.map(reached));
    let acceleration = match card {
        Some(g) if g.vendor == Vendor::Nvidia => match g.compute {
            Some(c) if c < (5, 0) => 40.0,
            Some(c) if c < (7, 5) => 70.0,
            _ => 100.0,
        },
        // ROCm and Vulkan on AMD, Vulkan and SYCL on Intel.
        Some(g) if g.vendor == Vendor::Amd && !g.integrated => 80.0,
        Some(_) => 65.0,
        None if vulkan && gpus.iter().any(|g| g.integrated) => 35.0,
        None => 0.0,
    };
    let instructions: f64 = [("AVX2", 60.0), ("FMA3", 10.0), ("F16C", 10.0), ("AVX-512", 10.0), ("VNNI", 10.0)]
        .iter()
        .filter(|(f, _)| has(f))
        .map(|x| x.1)
        .sum();
    // The kind of drive doesn't say how fast this one is.
    let storage = drive.and_then(|d| d.speed).map(|s| scale(s.value, 100.0, 7000.0));
    let axes = vec![
        Points { axis: Axis::Vram, points: Some(vram), weight: 30.0 },
        Points { axis: Axis::Bandwidth, points: gbps.map(|v| scale(v, 20.0, 1000.0)), weight: 20.0 },
        Points { axis: Axis::Ram, points: Some(scale(ram.total / GB, 4.0, 64.0)), weight: 15.0 },
        Points { axis: Axis::Acceleration, points: Some(acceleration), weight: 15.0 },
        Points { axis: Axis::Instructions, points: Some(instructions), weight: 10.0 },
        Points { axis: Axis::Storage, points: storage, weight: 10.0 },
    ];
    let (sum, weight) = axes
        .iter()
        .filter_map(|a| a.points.map(|p| (p * a.weight, a.weight)))
        .fold((0.0, 0.0), |(s, w), (p, x)| (s + p, w + x));
    let total = (sum / f64::max(weight, 1.0)).round();
    let tier = match total {
        t if t >= 80.0 => Tier::Excellent,
        t if t >= 60.0 => Tier::Good,
        t if t >= 40.0 => Tier::Basic,
        _ => Tier::Limited,
    };
    Score { total, tier, axes }
}

fn room_of(holders: &[&Gpu], bytes: impl Fn(&Gpu) -> f64) -> Option<Room> {
    // The memory of an integrated GPU is the RAM.
    let gbps = |g: &Gpu, s: Speed| if g.integrated { reached(s) } else { s.value };
    let rooms = holders.iter().filter_map(|g| g.speed.map(|s| Room { bytes: bytes(g), gbps: gbps(g, s) }));
    join(&rooms.collect::<Vec<_>>())
}

/// What fits right now. `open`: bytes of the model that alkaline has open, which leaves before another one enters.
fn room_now(holders: &[&Gpu], open: f64) -> Option<Room> {
    let all: f64 = holders.iter().map(|g| g.total).sum();
    room_of(holders, |g| (g.free.unwrap_or(g.total) + open * g.total / all).min(g.usable()))
}

/// What changes only with new hardware or with a new benchmark. Kept for a few seconds, because the calculators ask for
/// it at every movement of a slider.
#[derive(Clone)]
struct Fixed {
    gpus: Vec<Card>,
    ram: Option<Speed>,
    drive: Option<Drive>,
    vulkan: Option<String>,
}

#[derive(Clone)]
struct Card {
    id: String,
    speed: Option<Speed>,
    compute: Option<(u32, u32)>,
}

/// CUDA compute capability and bandwidth of a card.
#[derive(Clone)]
struct Awake {
    id: String,
    compute: (u32, u32),
    gbps: f64,
}

static FIXED: Mutex<Option<(Instant, Fixed)>> = Mutex::new(None);
/// What each card answered while it was awake.
static KNOWN: Mutex<Vec<Awake>> = Mutex::new(vec![]);
const FRESH: Duration = Duration::from_secs(20);

/// A new benchmark or a new folder of models: the next reading starts over.
pub fn forget() {
    *FIXED.lock() = None;
}

/// Theoretical speed of the RAM, in GB/s: each channel carries 8 bytes at a time.
fn ram_limit() -> Option<f64> {
    let (sm, _) = system::static_info();
    let (mts, _) = sm.ram_speed()?;
    let channels = sm.ram_channels()?;
    Some(mts as f64 * 8.0 * channels as f64 / 1000.0)
}

/// What a program gets from the RAM: what the benchmark measured or, without it, the usual part of the theory.
fn reached(s: Speed) -> f64 {
    if s.source == Source::Measured {
        s.value
    } else {
        s.value * RAM_REAL
    }
}

fn metric(results: &[bench::Entry], id: bench::Bench, name: &str, same: impl Fn(&bench::Entry) -> bool) -> Option<f64> {
    let e =
        results.iter().rev().filter(|e| e.id == id && same(e)).find_map(|e| e.metrics.iter().find(|m| m.id == name));
    e.map(|m| m.value).filter(|v| *v > 0.0)
}

/// The best number there is for the memory of a card, in GB/s.
fn card_speed(results: &[bench::Entry], name: &str, calculated: Option<f64>, table: Option<f64>) -> Option<Speed> {
    let measured = |method: &str| {
        metric(results, bench::Bench::Ai, "vram", |e| {
            e.gpu.as_deref() == Some(name) && e.key.split('|').next() == Some(method)
        })
    };
    let of = |v: Option<f64>, source| v.map(|value| Speed { value, source });
    of(measured(bench::AI_READ), Source::Measured)
        .or(of(calculated, Source::Calculated))
        .or(of(table, Source::Table))
        .or(of(measured(bench::AI_COPY), Source::Measured))
}

fn fixed(ctx: &Arc<Ctx>) -> Fixed {
    if let Some((t, f)) = FIXED.lock().as_ref() {
        if t.elapsed() < FRESH {
            return f.clone();
        }
    }
    use bench::Bench;
    let results = bench::results(ctx, ()).unwrap_or_default();
    let snap = ctx.hub.latest();
    let portable = system::static_info().0.is_portable;
    let limit = ram_limit();
    let measured = metric(&results, Bench::Ai, "ram", |e| e.cpu == snap.cpu.name)
        .or(metric(&results, Bench::Memory, "read", |e| e.cpu == snap.cpu.name))
        // The modules were changed since then.
        .filter(|v| limit.is_none_or(|l| *v < l * 1.05 && *v > l * 0.35));
    let ram = measured
        .map(|value| Speed { value, source: Source::Measured })
        .or(limit.map(|value| Speed { value, source: Source::Calculated }));
    let hub = ctx.hub.cards();
    let gpus = hub.adapters.iter().map(|a| {
        // The driver only answers with the card awake, and asking would wake it up.
        if let (Some(n), Some(i), false) = (&hub.nvml, a.nvml, GpuHub::is_asleep(a)) {
            if let (Some(compute), Some(gbps)) = (n.cuda_compute(i), n.bandwidth(i)) {
                let mut known = KNOWN.lock();
                known.retain(|k| k.id != a.id);
                known.push(Awake { id: a.id.clone(), compute, gbps });
            }
        }
        let known = KNOWN.lock().iter().find(|k| k.id == a.id).cloned();
        let vram = a.dedicated_bytes as f64 / (1u64 << 30) as f64;
        let speed = if a.integrated {
            ram
        } else {
            let table = gpus::find(&a.name, vram, portable).map(|c| c.gbps);
            card_speed(&results, &a.name, known.as_ref().map(|k| k.gbps), table)
        };
        Card { id: a.id.clone(), speed, compute: known.map(|k| k.compute) }
    });
    let gpus = gpus.collect();
    drop(hub);
    let folder = super::settings::models_folder(ctx);
    let f = Fixed { gpus, ram, drive: drive_with(ctx, &results, &folder), vulkan: runtime::vulkan_version() };
    *FIXED.lock() = Some((Instant::now(), f.clone()));
    f
}

/// The drive where a path is, with the best speed known for it.
pub fn drive_of(ctx: &Arc<Ctx>, path: &std::path::Path) -> Option<Drive> {
    drive_with(ctx, &bench::results(ctx, ()).unwrap_or_default(), path)
}

fn drive_with(ctx: &Arc<Ctx>, results: &[bench::Entry], path: &std::path::Path) -> Option<Drive> {
    let text = path.to_string_lossy();
    let letter = text.get(..2).filter(|l| l.ends_with(':'))?.to_uppercase();
    let d: PhysicalDisk = storage::physical_disks().into_iter().find(|d| d.letters.contains(&letter))?;
    let prefix = format!("disk|{}|", d.model);
    // The test with a real model says more about the load than the benchmark of the drive.
    let speed = super::settings::read(ctx)
        .drives
        .get(&d.model)
        .copied()
        .or(metric(results, bench::Bench::Disk, "seq8.read", |e| e.key.starts_with(&prefix)))
        .map(|value| Speed { value, source: Source::Measured });
    Some(Drive { letter, model: d.model, bus: d.bus, media: d.media, speed })
}

pub fn read(ctx: &Arc<Ctx>) -> Hardware {
    #[cfg(debug_assertions)]
    if let Some(h) = example::hardware() {
        return h;
    }
    let f = fixed(ctx);
    let snap = ctx.hub.latest();
    let (sm, info) = system::static_info();
    let (total, free) = win::memory();
    let t = &info.topology;
    let (best, batch) = threads(t.cores, t.p_cores);
    let cpu = Cpu {
        name: info.name.clone(),
        cores: t.cores,
        threads: t.threads,
        p_cores: t.p_cores,
        e_cores: t.e_cores,
        features: info.features.clone(),
        best,
        batch,
    };
    let ram = Ram {
        total: total as f64,
        free: free as f64,
        speed: f.ram,
        channels: sm.ram_channels(),
        mts: sm.ram_speed().map(|s| s.0),
        kind: sm.memory.iter().find_map(|m| m.kind),
    };
    let hub = ctx.hub.cards();
    let gpus: Vec<Gpu> = hub
        .adapters
        .iter()
        .map(|a| {
            let live = snap.gpus.iter().find(|g| g.id == a.id);
            let asleep = GpuHub::is_asleep(a);
            let total = a.dedicated_bytes as f64;
            let used = if asleep { Some(0.0) } else { live.and_then(|g| g.vram_used.get()) };
            let of = f.gpus.iter().find(|g| g.id == a.id);
            Gpu {
                id: a.id.clone(),
                name: a.name.clone(),
                vendor: a.vendor,
                integrated: a.integrated,
                asleep,
                total,
                // An integrated GPU reports what it borrowed from the RAM, not its own part.
                free: used.filter(|_| !a.integrated).map(|u| (total - u).clamp(0.0, total)),
                speed: of.and_then(|g| g.speed),
                compute: of.and_then(|g| g.compute),
                link: hub.nvml.as_ref().zip(a.nvml).filter(|_| !asleep).and_then(|(n, i)| n.pcie(i)),
            }
        })
        .collect();
    drop(hub);
    let open = snap.ai.as_ref().and_then(|a| a.vram).unwrap_or(0.0);
    Hardware::of(gpus, ram, cpu, f.drive, open, sm.is_portable, f.vulkan)
}

impl Hardware {
    /// Everything that follows from the parts of a PC. `open`: bytes on the card of the model that alkaline has open.
    fn of(
        gpus: Vec<Gpu>,
        ram: Ram,
        cpu: Cpu,
        drive: Option<Drive>,
        open: f64,
        portable: bool,
        vulkan: Option<String>,
    ) -> Self {
        let holders: Vec<&Gpu> = gpus.iter().filter(|g| g.holds_models()).collect();
        let room = room_of(&holders, Gpu::usable);
        let room_now = room_now(&holders, open);
        let free: Vec<f64> = holders.iter().map(|g| g.free.unwrap_or(g.total)).collect();
        Self {
            split: (holders.len() > 1).then(|| llm::split(&free)),
            score: score(&gpus, room, &ram, &cpu, drive.as_ref(), vulkan.is_some()),
            notes: notes(&gpus),
            usable: room.map(|r| r.bytes),
            room,
            room_now,
            open,
            ram,
            cpu,
            drive,
            portable,
            vulkan,
            gpus,
        }
    }

    /// RAM for the models, with the other programs closed.
    pub fn ram_room(&self) -> Room {
        Room { bytes: (self.ram.total - SYSTEM).max(0.0), gbps: self.ram_gbps() }
    }

    pub fn ram_room_now(&self) -> Room {
        Room { bytes: (self.ram.free - MARGIN).max(0.0), gbps: self.ram_gbps() }
    }

    /// Zero when neither the BIOS nor a benchmark says it. The plans then come without a speed.
    fn ram_gbps(&self) -> f64 {
        self.ram.speed.map_or(0.0, reached)
    }
}

/// What to know about dividing a model between the graphics cards of this PC.
fn notes(gpus: &[Gpu]) -> Vec<Text> {
    let holders: Vec<&Gpu> = gpus.iter().filter(|g| g.holds_models()).collect();
    let mut out = vec![];
    match holders.len() {
        0 => out.push(msg::ai_split_none()),
        1 => out.push(msg::ai_split_one()),
        _ => {
            let speeds: Vec<f64> = holders.iter().filter_map(|g| g.speed.map(|s| s.value)).collect();
            let (low, high) = speeds.iter().fold((f64::MAX, 0.0f64), |(l, h), v| (l.min(*v), h.max(*v)));
            if high > low * 2.0 {
                out.push(msg::ai_split_uneven());
            }
            if holders.iter().any(|g| g.vendor != holders[0].vendor) {
                out.push(msg::ai_split_mixed());
            }
        }
    }
    if gpus.iter().any(|g| g.integrated && !g.holds_models()) && !holders.is_empty() {
        out.push(msg::ai_split_integrated());
    }
    for g in holders {
        // Below 8 GB/s (PCIe 3.0 x8, PCIe 4.0 x4), moving layers between the RAM and the card is slow.
        if let Some((_, _, gen, lanes)) = g.link.filter(|l| l.3 > 0 && lanes_gbps(l.2, l.3) < 7.5) {
            out.push(msg::ai_split_narrow(&g.name, gen, lanes));
        }
    }
    out
}

/// Real speed of a PCI Express link, in GB/s.
pub fn lanes_gbps(gen: u32, lanes: u32) -> f64 {
    let lane = [0.0, 0.25, 0.5, 0.985, 1.969, 3.938, 7.563].get(gen as usize).copied().unwrap_or(0.0);
    lane * lanes as f64
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Hardware> {
    Ok(read(ctx))
}

/// The hardware of another PC, so that the visual checks see the sums of an example PC and not the ones of the machine
/// that runs them. The development bridge receives it with the question. A release has neither: it always reads this PC.
#[cfg(debug_assertions)]
pub mod example {
    use super::*;
    use serde::Deserialize;
    use std::cell::RefCell;

    /// Sizes in GB of 1024³ bytes, speeds in GB/s.
    #[derive(Clone, Deserialize)]
    struct Card {
        name: String,
        gb: f64,
        free: f64,
        gbps: f64,
        #[serde(default)]
        integrated: bool,
    }

    #[derive(Clone, Deserialize)]
    struct Memory {
        gb: f64,
        free: f64,
        mts: u32,
        kind: String,
    }

    #[derive(Clone, Deserialize)]
    struct Processor {
        name: String,
        cores: u32,
        threads: u32,
        #[serde(default)]
        p: u32,
        #[serde(default)]
        e: u32,
        features: Vec<String>,
    }

    #[derive(Clone, Deserialize)]
    struct Disk {
        model: String,
        mbps: f64,
    }

    #[derive(Clone, Deserialize)]
    pub struct Pc {
        gpus: Vec<Card>,
        ram: Memory,
        cpu: Processor,
        drive: Disk,
        portable: bool,
    }

    thread_local!(static PC: RefCell<Option<Pc>> = const { RefCell::new(None) });

    /// Answers one question as if this were the PC. `None` = the real one.
    pub fn with<T>(pc: Option<Pc>, answer: impl FnOnce() -> T) -> T {
        PC.set(pc);
        let out = answer();
        PC.set(None);
        out
    }

    pub(super) fn hardware() -> Option<Hardware> {
        let pc = PC.with_borrow(Clone::clone)?;
        let bytes = |gb: f64| gb * (1u64 << 30) as f64;
        let known = |all: &[&'static str], x: &str| all.iter().copied().find(|k| *k == x);
        let speed = |value, source| Some(Speed { value, source });
        let gpus = pc.gpus.into_iter().map(|g| {
            let vendor = [("NVIDIA", Vendor::Nvidia), ("AMD", Vendor::Amd), ("Intel", Vendor::Intel)];
            let vendor = vendor.iter().find(|v| g.name.starts_with(v.0)).map_or(Vendor::Other, |v| v.1);
            Gpu {
                id: g.name.clone(),
                vendor,
                integrated: g.integrated,
                asleep: false,
                total: bytes(g.gb),
                free: (!g.integrated).then_some(bytes(g.free)),
                speed: speed(g.gbps, Source::Calculated),
                compute: (vendor == Vendor::Nvidia).then_some((8, 9)),
                link: Some((4, 16, 4, 16)),
                name: g.name,
            }
        });
        let ram = Ram {
            total: bytes(pc.ram.gb),
            free: bytes(pc.ram.free),
            speed: speed(pc.ram.mts as f64 * 16.0 / 1000.0, Source::Calculated),
            channels: Some(2),
            mts: Some(pc.ram.mts),
            kind: known(&["DDR4", "DDR5", "LPDDR5"], &pc.ram.kind),
        };
        let (best, batch) = threads(pc.cpu.cores, pc.cpu.p);
        let features = ["AVX", "AVX2", "FMA3", "F16C", "AVX-512", "VNNI"];
        let cpu = Cpu {
            features: features.into_iter().filter(|f| pc.cpu.features.iter().any(|x| x == f)).collect(),
            name: pc.cpu.name,
            cores: pc.cpu.cores,
            threads: pc.cpu.threads,
            p_cores: pc.cpu.p,
            e_cores: pc.cpu.e,
            best,
            batch,
        };
        let drive = Drive {
            letter: "C:".into(),
            model: pc.drive.model,
            bus: "NVMe".into(),
            media: "ssd",
            speed: speed(pc.drive.mbps, Source::Measured),
        };
        Some(Hardware::of(gpus.collect(), ram, cpu, Some(drive), 0.0, pc.portable, Some("1.4.341.0".into())))
    }
}

/// Names of the axes, for the report.
pub fn axis_name(a: Axis) -> Key {
    match a {
        Axis::Vram => Key::ai_axis_vram,
        Axis::Bandwidth => Key::ai_axis_bandwidth,
        Axis::Ram => Key::ai_axis_ram,
        Axis::Acceleration => Key::ai_axis_acceleration,
        Axis::Instructions => Key::ai_axis_instructions,
        Axis::Storage => Key::ai_axis_storage,
    }
}

#[cfg(test)]
pub mod sample {
    use super::*;

    pub fn gpu(name: &str, vendor: Vendor, gb: f64, gbps: f64) -> Gpu {
        Gpu {
            id: name.into(),
            name: name.into(),
            vendor,
            integrated: false,
            asleep: false,
            total: gb * GB,
            free: Some(gb * GB * 0.9),
            speed: Some(Speed { value: gbps, source: Source::Calculated }),
            compute: (vendor == Vendor::Nvidia).then_some((8, 6)),
            link: Some((4, 16, 4, 16)),
        }
    }

    /// The validation PC: RTX 3060 Laptop, i7-11800H, 16 GB in two channels and an NVMe SSD.
    pub fn laptop() -> Hardware {
        let gpus = vec![gpu("NVIDIA GeForce RTX 3060 Laptop GPU", Vendor::Nvidia, 6.44, 336.0)];
        let ram = Ram {
            total: 16.9 * GB,
            free: 8.0 * GB,
            speed: Some(Speed { value: 41.0, source: Source::Calculated }),
            channels: Some(2),
            mts: Some(3200),
            kind: Some("DDR4"),
        };
        let cpu = Cpu {
            name: "11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz".into(),
            cores: 8,
            threads: 16,
            p_cores: 0,
            e_cores: 0,
            features: vec!["AVX", "AVX2", "FMA3", "F16C", "AVX-512", "VNNI"],
            best: 8,
            batch: 8,
        };
        let drive = Drive { letter: "C:".into(), model: "SSD".into(), bus: "NVMe".into(), media: "ssd", speed: None };
        let h = Hardware::of(gpus, ram, cpu, Some(drive), 0.0, true, Some("1.4.341.0".into()));
        Hardware { room_now: h.room.map(|r| Room { bytes: r.bytes - 1.0 * GB, ..r }), ..h }
    }
}

#[cfg(test)]
mod tests {
    use super::sample::*;
    use super::*;
    use crate::core::llm::Model;

    #[test]
    fn the_score_follows_the_hardware() {
        let pc = laptop();
        assert_eq!(pc.score.tier, Tier::Good, "{:?}", pc.score);
        let of = |gpus: &[Gpu], ram_gb: f64| {
            let room =
                join(&gpus.iter().map(|g| Room { bytes: g.total, gbps: g.speed.unwrap().value }).collect::<Vec<_>>());
            score(gpus, room, &Ram { total: ram_gb * GB, ..pc.ram.clone() }, &pc.cpu, pc.drive.as_ref(), true)
        };
        let big = of(&[gpu("NVIDIA GeForce RTX 5090", Vendor::Nvidia, 32.0, 1792.0)], 64.0);
        assert_eq!(big.tier, Tier::Excellent);
        assert!(big.total > 95.0, "{big:?}");
        // Without a card, the RAM is what counts, and the score is low but never absurd.
        let none = of(&[], 16.0);
        assert!((10.0..45.0).contains(&none.total), "{none:?}");
        assert_eq!(none.axes[0].points, Some(0.0));
        // The same PC with more RAM never gets a lower score.
        assert!(of(&[], 32.0).total > none.total);
    }

    #[test]
    fn what_has_no_reading_does_not_count() {
        let pc = laptop();
        let with = |d: Option<&Drive>| score(&pc.gpus, pc.room, &pc.ram, &pc.cpu, d, true);
        let s = with(None);
        assert_eq!(s.axes.last().unwrap().points, None);
        // The other axes are worth the same as before.
        let expected: f64 = s.axes.iter().filter_map(|a| a.points.map(|p| p * a.weight)).sum::<f64>() / 90.0;
        assert_eq!(s.total, expected.round());
        // Being an NVMe SSD says nothing about the speed of this one: it only counts after a test.
        assert_eq!(with(pc.drive.as_ref()).axes.last().unwrap().points, None);
        let tested = |mbps: f64| {
            let speed = Some(Speed { value: mbps, source: Source::Measured });
            with(Some(&Drive { speed, ..pc.drive.clone().unwrap() })).total
        };
        assert!(tested(120.0) < s.total && s.total < tested(7000.0));
    }

    #[test]
    fn the_theory_of_the_ram_is_not_what_programs_get() {
        let of = |speed| Hardware { ram: Ram { speed, ..laptop().ram }, ..laptop() }.ram_room().gbps;
        let speed = |value, source| Some(Speed { value, source });
        // DDR4-3200 in two channels carries 51.2 GB/s in theory. A test already says what a program gets.
        assert!((of(speed(51.2, Source::Calculated)) - 40.96).abs() < 1e-9);
        assert_eq!(of(speed(45.0, Source::Measured)), 45.0);
        // Without a reading there is no speed to promise.
        assert_eq!(of(None), 0.0);
        let pc = Hardware { ram: Ram { speed: None, ..laptop().ram }, ..laptop() };
        let small = Model { params: 1e9, layers: 16, embd: 2048, heads: 32, keys: 16_384, ..Default::default() };
        let plan = |gpu| llm::plan(&small, 1e9, &Default::default(), gpu, pc.ram_room());
        assert_eq!((plan(None).fit, plan(None).tokens), (llm::Fit::Ram, None));
        assert!(plan(pc.room).tokens.is_some(), "whole on the card, the RAM doesn't matter");
        // What Windows borrows from the RAM for the integrated graphics has the speed of the RAM.
        let shared = Gpu {
            integrated: true,
            speed: speed(100.0, Source::Calculated),
            ..gpu("AMD Radeon 890M Graphics", Vendor::Amd, 16.0, 100.0)
        };
        assert_eq!(room_of(&[&shared], Gpu::usable).unwrap().gbps, 80.0);
    }

    #[test]
    fn a_copy_within_the_card_only_counts_without_anything_better() {
        let saved = |key: &str, gpu: &str, value: f64| bench::Entry {
            id: bench::Bench::Ai,
            key: format!("{key}|{gpu}"),
            gpu: Some(gpu.into()),
            metrics: vec![bench::Metric::new("vram", Key::bench_vram, value, "GB/s")],
            ..Default::default()
        };
        let speed = |v: f64, source| Some(Speed { value: v, source });
        let copy = saved(bench::AI_COPY, "RTX", 140.0);
        let results = [copy.clone(), saved(bench::AI_READ, "Other", 900.0)];
        // Copying gives less than half of what a model reaches on some cards.
        assert_eq!(card_speed(&results, "RTX", Some(336.0), Some(320.0)), speed(336.0, Source::Calculated));
        assert_eq!(card_speed(&results, "RTX", None, Some(320.0)), speed(320.0, Source::Table));
        assert_eq!(card_speed(&results, "RTX", None, None), speed(140.0, Source::Measured));
        let results = [saved(bench::AI_READ, "RTX", 310.0), copy];
        assert_eq!(card_speed(&results, "RTX", Some(336.0), Some(320.0)), speed(310.0, Source::Measured));
        assert_eq!(card_speed(&[], "RTX", None, None), None);
    }

    #[test]
    fn the_model_that_is_open_leaves_before_another_one_enters() {
        let card = Gpu { free: Some(2.6 * GB), ..gpu("RTX 3060", Vendor::Nvidia, 6.4, 336.0) };
        let bytes = |own: f64| room_now(&[&card], own * GB).unwrap().bytes / GB;
        assert_eq!(bytes(0.0), 2.6);
        assert!((bytes(3.3) - 5.9).abs() < 1e-9);
        assert_eq!(bytes(5.0) * GB, card.usable(), "Windows keeps its part");
        // With two cards, each one gets back the part that it holds.
        let other = Gpu { free: Some(6.4 * GB), ..gpu("RTX 3060", Vendor::Nvidia, 12.8, 336.0) };
        let both = |own: f64| room_now(&[&card, &other], own * GB).unwrap().bytes / GB;
        assert!((both(3.0) - both(0.0) - 3.0).abs() < 1e-9);
        assert_eq!(room_now(&[], GB), None);
    }

    #[test]
    fn two_cards_work_as_one() {
        let one = Room { bytes: 24.0 * GB, gbps: 936.0 };
        let two = join(&[one, one]).unwrap();
        assert!((two.gbps - 936.0).abs() < 1e-6 && (two.bytes - (48.0 * GB - DRIVER)).abs() < 1.0);
        // The slow one holds the fast one back, in proportion to what it holds.
        let mixed = join(&[one, Room { bytes: 8.0 * GB, gbps: 224.0 }]).unwrap();
        assert!((400.0..600.0).contains(&mixed.gbps), "{mixed:?}");
        assert_eq!(join(&[]), None);
    }

    #[test]
    fn notes_say_when_dividing_does_not_help() {
        let card = gpu("NVIDIA GeForce RTX 3090", Vendor::Nvidia, 24.0, 936.0);
        let text = |g: &[Gpu]| notes(g).iter().map(|t| t.to_string()).collect::<Vec<_>>();
        assert_eq!(text(std::slice::from_ref(&card)), [msg::ai_split_one().to_string()]);
        let igpu = Gpu { integrated: true, total: 0.1 * GB, ..gpu("Intel(R) UHD Graphics", Vendor::Intel, 0.1, 41.0) };
        assert!(text(&[card.clone(), igpu.clone()]).contains(&msg::ai_split_integrated().to_string()));
        assert_eq!(text(std::slice::from_ref(&igpu)), [msg::ai_split_none().to_string()]);
        let narrow = Gpu { link: Some((1, 4, 3, 4)), ..gpu("NVIDIA GeForce RTX 3060", Vendor::Nvidia, 12.0, 360.0) };
        let both = text(&[card, narrow]);
        assert!(
            both.iter().any(|t| t.contains("3.0 x4")) && both.contains(&msg::ai_split_uneven().to_string()),
            "{both:?}"
        );
    }

    #[test]
    fn threads_leave_the_slow_cores_out() {
        assert_eq!(threads(8, 0), (8, 8));
        assert_eq!(threads(24, 8), (8, 24));
        assert_eq!(threads(0, 0), (1, 1));
    }

    // The example PCs are only in a debug build.
    #[cfg(debug_assertions)]
    #[test]
    fn an_example_pc_goes_through_the_same_sums() {
        let ctx = Ctx::new(crate::core::paths::Paths::at(crate::core::paths::temp_dir("ai-example")));
        let asked = |cards: serde_json::Value| {
            let pc = serde_json::json!({
                "gpus": cards,
                "ram": { "gb": 16.0, "free": 7.0, "mts": 3200, "kind": "DDR4" },
                "cpu": { "name": "Example", "cores": 14, "threads": 20, "p": 6, "e": 8, "features": ["AVX2", "FMA3"] },
                "drive": { "model": "Example SSD", "mbps": 2104.0 },
                "portable": true,
            });
            example::with(Some(serde_json::from_value(pc).unwrap()), || read(&ctx))
        };
        let gib = (1u64 << 30) as f64;
        let card = |gb: f64| serde_json::json!({ "name": "NVIDIA Example", "gb": gb, "free": gb / 2.0, "gbps": 336.0 });
        let one = asked(serde_json::json!([card(6.0)]));
        assert_eq!((one.gpus[0].vendor, one.cpu.best, one.portable), (Vendor::Nvidia, 6, true));
        assert_eq!(one.usable, Some(6.0 * gib * (1.0 - RESERVED)));
        assert_eq!(one.room_now.unwrap().bytes, 3.0 * gib);
        assert!((one.ram_room().gbps - 40.96).abs() < 1e-9, "3200 MT/s in two channels");
        let two = asked(serde_json::json!([card(24.0), card(24.0)]));
        assert_eq!(two.split.as_ref().map(Vec::len), Some(2));
        assert!(two.score.total > one.score.total);
        let none = asked(serde_json::json!([]));
        assert_eq!((none.usable, none.notes.len()), (None, 1));
        // The next question is about this PC again.
        assert_ne!(read(&ctx).cpu.name, "Example");
    }

    #[test]
    fn reads_this_pc() {
        let ctx = Ctx::new(crate::core::paths::Paths::at(crate::core::paths::temp_dir("ai-hardware")));
        let h = read(&ctx);
        assert!(h.ram.total > 0.0 && h.cpu.cores > 0 && h.cpu.best <= h.cpu.batch);
        assert!((0.0..=100.0).contains(&h.score.total) && h.score.axes.len() == 6);
        assert!(h.room.is_none_or(|r| r.gbps > 0.0));
    }
}
