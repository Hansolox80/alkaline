//! FPS Estimate: crosses the GPU and the CPU with a local game database. Everything here is an estimate by hardware
//! range, and it's presented that way in the interface.

mod games;
mod hardware;

use crate::core::{http, smbios, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use games::{Game, Genre};
use hardware::Gpu;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Resolution {
    #[serde(rename = "1080p")]
    Hd,
    #[serde(rename = "1440p")]
    Qhd,
    #[serde(rename = "4k")]
    Uhd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Low,
    Medium,
    High,
    Ultra,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LimitedBy {
    Gpu,
    Cpu,
    /// The game's own cap.
    Game,
}

#[derive(Clone, Debug, Serialize)]
pub struct Estimate {
    id: &'static str,
    name: Text,
    genre: Genre,
    fps: f64,
    /// Likely range.
    low: f64,
    high: f64,
    limit: LimitedBy,
    /// The preset asks for more video memory than the card has.
    vram: bool,
    lock: Option<u16>,
}

/// The name of a card in the table of this module, from the name that Windows shows.
pub fn card_name(name: &str, portable: bool) -> Option<&'static str> {
    hardware::gpu(name, portable, "").map(|g| g.name)
}

/// Strength of a card compared with the RTX 3060, which is 100, from the name that Windows shows.
pub fn card_index(name: &str, portable: bool) -> Option<f64> {
    hardware::gpu(name, portable, "").map(|g| g.index)
}

struct Machine {
    gpu: Gpu,
    cpu: f64,
}

fn estimate(g: &Game, m: &Machine, res: Resolution, quality: Quality) -> Estimate {
    let (r, q) = (res as usize, quality as usize);
    // Lower presets relieve the CPU only a little; on Ultra the multipliers are 1.
    let (gpu_scale, cpu_scale, vram_scale) =
        (g.scale.get(q).map_or(1.0, |s| *s as f64), [1.15, 1.08, 1.03, 1.0][q], [0.55, 0.7, 0.85, 1.0][q]);
    let need = g.vram[r] as f64 * vram_scale;
    let short = !m.gpu.integrated() && need > m.gpu.vram_gb * 1.02;
    let mut by_gpu = g.gpu[r] as f64 * gpu_scale * m.gpu.index / 100.0;
    if short {
        by_gpu *= shortage(m.gpu.vram_gb / need);
    }
    let by_cpu = g.cpu as f64 * cpu_scale * m.cpu / 100.0;
    // The slowest part rules, but when the two are close the FPS drops a little below both.
    let free = (by_gpu.powi(-6) + by_cpu.powi(-6)).powf(-1.0 / 6.0);
    // Laptops vary with the GPU's power limit; integrated graphics, with the speed of the RAM.
    let spread = match m.gpu {
        g if g.integrated() => 0.25,
        g if g.portable() => 0.20,
        _ => 0.15,
    };
    let lock = g.lock.map_or(f64::INFINITY, f64::from);
    Estimate {
        id: g.id,
        name: g.title(),
        genre: g.genre,
        fps: free.min(lock).round(),
        low: (free * (1.0 - spread)).min(lock).round(),
        high: (free * (1.0 + spread)).min(lock).round(),
        limit: match () {
            _ if free * (1.0 - spread) >= lock => LimitedBy::Game,
            _ if by_cpu < by_gpu => LimitedBy::Cpu,
            _ => LimitedBy::Gpu,
        },
        vram: short,
        lock: g.lock,
    }
}

/// FPS loss when video memory runs short: slight at first, large when a lot is missing.
fn shortage(ratio: f64) -> f64 {
    const KNEE: f64 = 0.7;
    if ratio >= KNEE {
        ratio.powf(0.6)
    } else {
        KNEE.powf(0.6) * (ratio / KNEE).powf(1.5)
    }
}

/// What was found on this PC and the equivalent model in the database.
#[derive(Clone, Debug, Serialize)]
pub struct Detected {
    /// Name as Windows shows it.
    name: String,
    /// `None` when the model isn't in the database.
    known: Option<&'static str>,
}

#[derive(Serialize)]
pub struct Options {
    cpu: Detected,
    gpu: Detected,
    cpus: Vec<&'static str>,
    gpus: Vec<&'static str>,
}

struct Local {
    cpu: Detected,
    gpu: Detected,
    machine: (Option<f64>, Option<Gpu>),
}

fn local(ctx: &Arc<Ctx>) -> Local {
    let s = ctx.hub.latest();
    let portable = smbios::read().is_portable;
    let cpu = hardware::cpu(&s.cpu.name);
    let live = s.gpu();
    let gpu = live.and_then(|g| hardware::gpu(&g.name, portable, &s.cpu.name)).map(|mut g| {
        // There are versions of the same card with more or less memory: the installed one counts.
        let bytes = live.and_then(|l| l.vram_total.get()).unwrap_or(0.0);
        if !g.integrated() && bytes > 0.0 {
            g.vram_gb = bytes / (1u64 << 30) as f64;
        }
        g
    });
    Local {
        cpu: Detected { name: s.cpu.name.trim().into(), known: cpu.map(|c| c.0) },
        gpu: Detected { name: live.map_or(String::new(), |g| g.name.clone()), known: gpu.map(|g| g.name) },
        machine: (cpu.map(|c| c.1), gpu),
    }
}

pub fn options(ctx: &Arc<Ctx>, _: ()) -> Res<Options> {
    let l = local(ctx);
    Ok(Options {
        cpu: l.cpu,
        gpu: l.gpu,
        cpus: hardware::CPUS.iter().map(|c| c.0).collect(),
        gpus: hardware::GPUS.iter().map(|g| g.0).collect(),
    })
}

#[derive(Deserialize)]
pub struct TableArgs {
    /// Model of the database; missing = this PC's.
    cpu: Option<String>,
    gpu: Option<String>,
    resolution: Resolution,
    quality: Quality,
}

fn machine(ctx: &Arc<Ctx>, cpu: Option<&str>, gpu: Option<&str>) -> Res<Machine> {
    let l = local(ctx);
    let cpu = match cpu {
        Some(n) => hardware::CPUS.iter().find(|c| c.0 == n).map(|c| c.1 as f64),
        None => l.machine.0,
    };
    let gpu = match gpu {
        Some(n) => hardware::GPUS.iter().find(|g| g.0 == n).map(|&(name, i, v)| Gpu {
            name,
            index: i as f64,
            vram_gb: v as f64,
        }),
        None => l.machine.1,
    };
    let missing = |what| ApiError::invalid(msg::estimate_no_model(what));
    Ok(Machine { gpu: gpu.ok_or_else(|| missing("GPU"))?, cpu: cpu.ok_or_else(|| missing("CPU"))? })
}

pub fn table(ctx: &Arc<Ctx>, a: TableArgs) -> Res<Vec<Estimate>> {
    let m = machine(ctx, a.cpu.as_deref(), a.gpu.as_deref())?;
    Ok(games::all().map(|g| estimate(&g, &m, a.resolution, a.quality)).collect())
}

#[derive(Deserialize)]
pub struct OnlineArgs {
    cpu: String,
    gpu: String,
    /// Identifier of the game in the local database.
    game: String,
    resolution: Resolution,
    quality: Quality,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Online {
    avg: f64,
    low1: Option<f64>,
}

/// Optional query to HowManyFPS, with the person's key and only when they click. The request carries only the CPU and
/// GPU models, the game, the resolution and the preset.
pub fn online(ctx: &Arc<Ctx>, a: OnlineArgs) -> Res<Online> {
    let c = ctx.config();
    let (url, key) = (c.howmanyfps_url.trim(), c.howmanyfps_key.trim());
    if url.is_empty() || key.is_empty() {
        return Err(ApiError::invalid(msg::estimate_no_key()));
    }
    if !url.starts_with("https://") {
        return Err(ApiError::invalid(msg::estimate_https()));
    }
    let game = games::all().find(|g| g.id == a.game).ok_or_else(|| ApiError::invalid(msg::estimate_no_game()))?;
    let headers = auth_header(&c.howmanyfps_auth, key)?;
    let body = serde_json::json!({
        "cpu": a.cpu,
        "gpu": a.gpu,
        "game": game.name,
        "resolution": match a.resolution {
            Resolution::Hd => "1920x1080",
            Resolution::Qhd => "2560x1440",
            Resolution::Uhd => "3840x2160",
        },
        // The service has only three presets.
        "preset": match a.quality {
            Quality::Low => "Low",
            Quality::Medium => "Medium",
            Quality::High | Quality::Ultra => "High",
        },
    });
    let text = http::fetch("POST", url, &headers, body.to_string().as_bytes())
        .map_err(|e| e.context(Text::plain("HowManyFPS")))?;
    parse_online(&text)
}

fn auth_header(kind: &str, key: &str) -> Res<String> {
    // A line break in the key would become another header.
    if key.chars().any(|c| c.is_control()) {
        return Err(ApiError::invalid(msg::estimate_bad_key()));
    }
    let auth = if kind == "x-api-key" { format!("X-API-Key: {key}") } else { format!("Authorization: Bearer {key}") };
    Ok(format!("Content-Type: application/json\r\nAccept: application/json\r\n{auth}\r\n"))
}

fn parse_online(text: &str) -> Res<Online> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|_| ApiError::new(msg::estimate_not_json()))?;
    let find = |name: &str| {
        [&v, &v["data"], &v["result"]].into_iter().find_map(|x| x[name].as_f64()).filter(|x| x.is_finite() && *x > 0.0)
    };
    let avg = find("avgFps").ok_or_else(|| ApiError::new(msg::estimate_no_data()))?;
    Ok(Online { avg, low1: find("min1Fps") })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fps(game: &str, cpu: &str, gpu: &str, portable: bool, r: Resolution, q: Quality) -> Estimate {
        let g = games::all().find(|g| g.id == game).unwrap();
        let m = Machine { gpu: hardware::gpu(gpu, portable, cpu).unwrap(), cpu: hardware::cpu(cpu).unwrap().1 };
        estimate(&g, &m, r, q)
    }

    /// Notebookcheck measurements on a laptop with an RTX 3060 and an i7-11800H.
    #[test]
    fn matches_published_measurements() {
        use {Quality::*, Resolution::*};
        let cases = [(Hd, Low, 105.0), (Hd, Medium, 89.0), (Hd, High, 68.0), (Hd, Ultra, 61.0), (Qhd, Ultra, 37.0)];
        for (r, q, real) in cases {
            let e = fps("cp2077", "i7-11800H", "NVIDIA GeForce RTX 3060 Laptop GPU", true, r, q);
            assert!((e.low..=e.high).contains(&real), "{r:?} {q:?}: {e:?} and the measurement is {real}");
        }
    }

    #[test]
    fn points_out_what_limits() {
        use {Quality::*, Resolution::*};
        let weak_cpu = fps("cs2", "Core i5-7400", "GeForce RTX 4090", false, Hd, Low);
        assert_eq!(weak_cpu.limit, LimitedBy::Cpu);
        let weak_gpu = fps("cp2077", "Ryzen 7 7800X3D", "GeForce GTX 1650", false, Uhd, Ultra);
        assert_eq!(weak_gpu.limit, LimitedBy::Gpu);
        assert!(weak_gpu.vram && weak_gpu.fps < 10.0);
        // The game locks at 60, even with headroom.
        let locked = fps("eldenring", "Ryzen 7 7800X3D", "GeForce RTX 4080", false, Hd, Ultra);
        assert_eq!((locked.fps, locked.limit), (60.0, LimitedBy::Game));
    }

    #[test]
    fn a_better_card_never_does_worse() {
        let mut gpus: Vec<_> = hardware::GPUS.iter().filter(|g| g.2 >= 8.0).collect();
        gpus.sort_by(|a, b| a.1.total_cmp(&b.1));
        for g in games::all() {
            let mut last = 0.0;
            for &&(name, index, _) in &gpus {
                // Same memory, to compare only the strength of the card.
                let gpu = Gpu { name, index: index as f64, vram_gb: 16.0 };
                let e = estimate(&g, &Machine { gpu, cpu: 100.0 }, Resolution::Hd, Quality::High);
                assert!(e.fps >= last, "{} on {}", name, g.name);
                assert!(e.low <= e.fps && e.fps <= e.high);
                last = e.fps;
            }
        }
    }

    #[test]
    fn lack_of_video_memory() {
        assert!((shortage(1.0) - 1.0).abs() < 1e-9);
        assert!(shortage(0.9) > 0.9 && shortage(0.5) < 0.55 && shortage(0.3) < 0.3);
        // No step where the curve changes.
        assert!((shortage(0.7) - shortage(0.6999)).abs() < 1e-3);
    }

    #[test]
    fn answer_and_authentication_of_the_service() {
        let ok = Online { avg: 87.5, low1: Some(61.0) };
        assert_eq!(parse_online(r#"{"avgFps":87.5,"min1Fps":61}"#).unwrap(), ok);
        assert_eq!(parse_online(r#"{"data":{"avgFps":87.5,"min1Fps":61}}"#).unwrap(), ok);
        assert!(parse_online(r#"{"error":"not found"}"#).is_err());
        assert!(parse_online("<html>").is_err());
        assert!(auth_header("bearer", "abc").unwrap().contains("Authorization: Bearer abc\r\n"));
        assert!(auth_header("x-api-key", "abc").unwrap().contains("X-API-Key: abc\r\n"));
        assert!(auth_header("bearer", "a\r\nHost: x").is_err());
    }
}
