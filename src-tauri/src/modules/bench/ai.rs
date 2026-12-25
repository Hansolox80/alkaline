//! Local AI: measures the real speed of the memories a language model lives in (VRAM, PCI Express and RAM) and estimates
//! which models run well on this PC. The math is the same one of the Local AI pillar (`core::llm`).

use super::vram;
use crate::core::llm::{self, Model, Setup, SYSTEM};
pub use crate::core::llm::{Fit, Room};
use crate::core::providers::gpu::Adapter;
use crate::core::{ApiError, Res};
use crate::i18n::{msg, Key};
use serde::{Deserialize, Serialize};
use std::time::Instant;
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::*;

const GB: f64 = 1e9;

struct File {
    size: &'static str,
    quant: &'static str,
    bytes: u64,
    /// Layers, size of each one and attention heads.
    shape: (u32, u32, u32),
}

/// Sizes of the official GGUF files of Qwen3, which exists in the four most common sizes.
const FILES: [File; 8] = [
    File { size: "4B", quant: "Q4", bytes: 2_497_280_256, shape: (36, 2560, 32) },
    File { size: "4B", quant: "Q8", bytes: 4_280_404_704, shape: (36, 2560, 32) },
    File { size: "8B", quant: "Q4", bytes: 5_027_783_488, shape: (36, 4096, 32) },
    File { size: "8B", quant: "Q8", bytes: 8_709_518_112, shape: (36, 4096, 32) },
    File { size: "14B", quant: "Q4", bytes: 9_001_752_960, shape: (40, 5120, 40) },
    File { size: "14B", quant: "Q8", bytes: 15_698_533_728, shape: (40, 5120, 40) },
    File { size: "32B", quant: "Q4", bytes: 19_762_149_024, shape: (64, 5120, 64) },
    File { size: "32B", quant: "Q8", bytes: 34_817_718_912, shape: (64, 5120, 64) },
];

impl File {
    fn model(&self) -> Model {
        let (layers, embd, heads) = self.shape;
        // Key and value of 8 heads with 128 numbers, per layer.
        Model { layers, embd, heads, keys: layers as u64 * 2 * 8 * 128, ..Default::default() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub size: String,
    pub quant: String,
    /// Model file, in bytes.
    pub bytes: u64,
    /// Model, conversation and working memory.
    pub need: u64,
    pub fit: Fit,
    /// Part of the model that stays in VRAM, from 0 to 1.
    pub on_gpu: f64,
    /// Estimated range of tokens per second.
    pub tokens: Option<(f64, f64)>,
}

pub fn estimate(gpu: Option<Room>, ram_total: f64, ram_gbps: f64) -> Vec<Row> {
    let ram = Room { bytes: (ram_total - SYSTEM).max(0.0), gbps: ram_gbps };
    let row = |f: &File| {
        let (m, bytes, setup) = (f.model(), f.bytes as f64, Setup::default());
        let p = llm::plan(&m, bytes, &setup, gpu, ram);
        Row {
            size: f.size.into(),
            quant: f.quant.into(),
            bytes: f.bytes,
            need: m.need(bytes, &setup).total,
            fit: p.fit,
            on_gpu: if p.fit == Fit::No { 0.0 } else { p.share },
            tokens: p.tokens,
        }
    };
    FILES.iter().map(row).collect()
}

/// Speeds in GB/s.
#[derive(Clone, Copy, Debug, Default)]
pub struct Card {
    /// Reading the video memory. Where the shader doesn't run, copying within it, counting reads and writes.
    pub vram: f64,
    pub read: bool,
    /// From the RAM to the card and back, through the PCI Express bus.
    pub up: f64,
    pub down: f64,
    /// How much Windows sets aside today for a new program, in bytes.
    pub budget: u64,
}

/// What is measured, in the order it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    Vram,
    Up,
    Down,
}

/// Short batches: the driver doesn't report a hang and the screen keeps responding.
const BATCH: f64 = 0.06;

/// How many times the work goes in the next batch. The card speeds up along the test, and what was enough for it when it was
/// half asleep would leave it waiting.
fn paced(times: u32, took: f64) -> u32 {
    (f64::from(times) * (BATCH / took.max(1e-5)).clamp(0.25, 4.0)).round().clamp(2.0, 4000.0) as u32
}

/// Seconds of warm-up, in which the clocks rise, and of the whole measurement.
const VRAM_TIME: (f64, f64) = (1.5, 4.5);
const BUS_TIME: (f64, f64) = (0.4, 1.6);

/// Measures the memory of the card by reading large blocks, and the bus by copying them. `on` receives the path being
/// measured, the speed so far and the progress from 0 to 1. It cancels with `false`.
pub fn card(a: &Adapter, on: &mut dyn FnMut(Path, f64, f64) -> bool) -> Res<Option<Card>> {
    let err = |what: Key| move |e: windows::core::Error| ApiError::from(e).context(what);
    unsafe {
        let f = CreateDXGIFactory1::<IDXGIFactory1>().map_err(err(Key::ai_no_directx))?;
        let adapter = (0..)
            .map_while(|i| f.EnumAdapters1(i).ok())
            .find(|x| {
                x.GetDesc1()
                    .is_ok_and(|d| (d.AdapterLuid.LowPart, d.AdapterLuid.HighPart) == (a.luid.LowPart, a.luid.HighPart))
            })
            .ok_or_else(|| ApiError::new(msg::gpu_unavailable()))?;
        let d = vram::device(Some(&adapter))?;
        let (dev, ctx) = (&d.dev, &d.ctx);
        let budget = adapter
            .cast::<IDXGIAdapter3>()
            .and_then(|x| {
                let mut i = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                x.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut i)?;
                Ok(i.Budget)
            })
            .unwrap_or(a.dedicated_bytes / 10 * 9);
        let make = |size: u32, in_ram: bool| -> windows::core::Result<ID3D11Buffer> {
            let mut d = D3D11_BUFFER_DESC {
                ByteWidth: size,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                MiscFlags: D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS.0 as u32,
                ..Default::default()
            };
            if in_ram {
                // Buffers that the CPU can open stay in RAM, and the card reads and writes them through the bus.
                d.Usage = D3D11_USAGE_STAGING;
                (d.BindFlags, d.MiscFlags) = (0, 0);
                d.CPUAccessFlags = (D3D11_CPU_ACCESS_READ.0 | D3D11_CPU_ACCESS_WRITE.0) as u32;
            }
            let mut b = None;
            dev.CreateBuffer(&d, None, Some(&mut b))?;
            b.ok_or_else(windows::core::Error::empty)
        };
        let pair = |sizes: &[u32], in_ram: bool| {
            sizes.iter().find_map(|mb| Some((mb << 20, make(mb << 20, in_ram).ok()?, make(mb << 20, in_ram).ok()?)))
        };
        let clock = vram::Clock::new(&d)?;
        let total = VRAM_TIME.1 + 2.0 * BUS_TIME.1;
        let mut gone = 0.0;
        // Speed of one path, or `None` if it was cancelled. `bytes` is what crosses the path each time.
        let mut measure = |path: Path, work: &dyn Fn(u32), bytes: f64, (warm, time): (f64, f64)| {
            let start = Instant::now();
            let (mut all, mut times) = (vec![], 2);
            while start.elapsed().as_secs_f64() < time {
                let (card, wall) = clock.time(|| (0..times).for_each(work))?;
                // Drivers are free to make part of a copy to the RAM outside the card, where its clock doesn't see it.
                let took = if path == Path::Vram { card } else { wall };
                let v = bytes * f64::from(times) / took / GB;
                times = paced(times, wall);
                let t = start.elapsed().as_secs_f64();
                if t > warm {
                    all.push(v);
                }
                if !on(path, v, ((gone + t.min(time)) / total).min(1.0)) {
                    return Ok(None);
                }
            }
            gone += time;
            all.sort_by(f64::total_cmp);
            Ok::<_, ApiError>(Some(all.get(all.len() * 3 / 4).copied().unwrap_or(0.0)))
        };
        let mut out = Card { budget, ..Default::default() };
        let copy = |ways: [(&ID3D11Buffer, &ID3D11Buffer); 2], i: u32| {
            let (from, to) = ways[i as usize % 2];
            ctx.CopyResource(to, from);
        };
        // Larger than the cache of any card, and without pushing the other programs out of the memory.
        let sizes = [512u32, 256, 128, 64].map(|mb| mb << 20);
        let block = sizes.iter().filter(|b| **b as u64 <= budget / 4);
        if let Some((size, r)) = block.clone().find_map(|b| Some((*b, vram::Reader::new(&d, *b).ok()?))) {
            let Some(v) = measure(Path::Vram, &|_| r.pass(), size as f64, VRAM_TIME)? else { return Ok(None) };
            (out.vram, out.read) = (v, true);
        } else {
            let (size, x, y) = pair(&[256, 128, 64], false).ok_or_else(|| ApiError::new(msg::ai_no_vram()))?;
            let work = |i| copy([(&x, &y), (&y, &x)], i);
            let Some(v) = measure(Path::Vram, &work, 2.0 * size as f64, VRAM_TIME)? else { return Ok(None) };
            out.vram = v;
        }
        // Without room for these blocks the bus is left out: the VRAM was already measured.
        if let (Some((size, x, y)), Some((_, a, b))) = (pair(&[64], false), pair(&[64], true)) {
            let (up, down) = ([(&a, &x), (&b, &y)], [(&x, &a), (&y, &b)]);
            let Some(v) = measure(Path::Up, &|i| copy(up, i), size as f64, BUS_TIME)? else { return Ok(None) };
            out.up = v;
            let Some(v) = measure(Path::Down, &|i| copy(down, i), size as f64, BUS_TIME)? else { return Ok(None) };
            out.down = v;
        }
        Ok(Some(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of<'a>(r: &'a [Row], size: &str, quant: &str) -> &'a Row {
        r.iter().find(|r| r.size == size && r.quant == quant).unwrap()
    }

    #[test]
    fn laptop_with_6_gb_of_vram() {
        let r = estimate(Some(Room { bytes: 5.2 * GB, gbps: 280.0 }), 16.0 * GB, 42.0);
        let a = of(&r, "4B", "Q4");
        assert_eq!(a.fit, Fit::Gpu);
        let t = a.tokens.unwrap();
        assert!((54.0..58.0).contains(&t.0) && (88.0..92.0).contains(&t.1), "{t:?}");
        // 8B Q4 with the conversation needs 6.7 GB: it spills over into RAM and gets much slower.
        let b = of(&r, "8B", "Q4");
        assert_eq!(b.fit, Fit::Split);
        assert!(b.on_gpu > 0.6 && b.on_gpu < 0.9 && b.tokens.unwrap().1 < 25.0, "{b:?}");
        assert_eq!(of(&r, "32B", "Q4").fit, Fit::No);
        assert_eq!(of(&r, "32B", "Q4").tokens, None);
    }

    /// Prints the speeds of the real cards along the test: `cargo test --lib what_the_cards_reach -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn what_the_cards_reach() {
        for a in crate::core::providers::gpu::GpuHub::new().adapters.iter().filter(|a| !a.integrated) {
            let (began, mut last) = (Instant::now(), -1.0);
            let r = card(a, &mut |path, v, _| {
                let t = began.elapsed().as_secs_f64();
                if t - last > 0.25 {
                    println!("{:5.2} s  {path:?} {v:7.1} GB/s", t);
                    last = t;
                }
                true
            });
            println!("{}: {r:?}", a.name);
        }
    }

    /// The first batch runs with the card still half asleep. If its size stayed, the card would spend the test waiting.
    #[test]
    fn the_batches_grow_with_the_card() {
        let took = |times: u32, gbps: f64| f64::from(times) * 0.5 / gbps;
        let mut times = 2;
        for gbps in [18.0, 18.0, 110.0, 300.0, 300.0, 300.0, 300.0] {
            times = paced(times, took(times, gbps));
        }
        assert!((0.05..0.07).contains(&took(times, 300.0)), "{times} times");
        // A pause of the PC in the middle doesn't end the test, and a very slow card still has something to do.
        assert!(paced(times, 5.0) >= times / 4);
        assert_eq!(paced(2, 5.0), 2);
    }

    #[test]
    fn without_a_dedicated_card_it_uses_ram() {
        let r = estimate(None, 32.0 * GB, 60.0);
        assert!(r.iter().all(|x| matches!(x.fit, Fit::Ram | Fit::No)));
        assert_eq!(of(&r, "32B", "Q4").fit, Fit::Ram);
        assert_eq!(of(&r, "32B", "Q8").fit, Fit::No);
    }
}
