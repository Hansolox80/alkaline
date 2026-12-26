//! FPS Estimate: crosses the GPU and the CPU with a local game database. Everything here is an estimate by hardware
//! range, and it's presented that way in the interface.

mod games;
mod hardware;

use crate::core::{http, smbios, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use games::{Game, Genre};
use hardware::{Cpu, Gpu};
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
    /// Middle of the estimate. It orders the list; what the screen shows is the range.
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
    cpu: Cpu,
}

fn estimate(g: &Game, m: &Machine, res: Resolution, quality: Quality) -> Estimate {
    let (r, q) = (res as usize, quality as usize);
    // Lower presets relieve the CPU only a little; on Ultra the multipliers are 1.
    let (gpu_scale, cpu_scale, vram_scale) =
        (g.scale.get(q).map_or(1.0, |s| *s as f64), [1.15, 1.08, 1.03, 1.0][q], [0.55, 0.7, 0.85, 1.0][q]);
    let need = g.vram[r] as f64 * vram_scale;
    let short = !m.gpu.integrated() && need > m.gpu.vram_gb * 1.02;
    let left = if short { shortage(m.gpu.vram_gb / need) } else { Left { usual: 1.0, worst: 1.0 } };
    let by_gpu = g.gpu[r] as f64 * gpu_scale * m.gpu.index / 100.0;
    let by_cpu = g.cpu as f64 * cpu_scale * m.cpu.index / 100.0;
    // The slowest part rules, but when the two are close the FPS drops a little below both.
    let together = |left: f64| ((by_gpu * left).powi(-6) + by_cpu.powi(-6)).powf(-1.0 / 6.0);
    // Laptops vary with the GPU's power limit; integrated graphics, with the speed of the RAM.
    let spread = match m.gpu {
        g if g.integrated() => 0.25,
        g if g.portable() => 0.20,
        _ => 0.15,
    } + if m.gpu.loose || m.cpu.loose { 0.10 } else { 0.0 };
    let (fps, low, high) =
        (together(left.usual), together(left.worst) * (1.0 - spread), together(1.0) * (1.0 + spread));
    let lock = g.lock.map_or(f64::INFINITY, f64::from);
    Estimate {
        id: g.id,
        name: g.title(),
        genre: g.genre,
        fps: fps.min(lock).round(),
        low: low.min(lock).round(),
        high: high.min(lock).round(),
        limit: match () {
            _ if low >= lock => LimitedBy::Game,
            _ if by_cpu < by_gpu * left.usual => LimitedBy::Cpu,
            _ => LimitedBy::Gpu,
        },
        vram: short,
        lock: g.lock,
    }
}

/// Part of the FPS that is left when video memory runs short.
struct Left {
    usual: f64,
    worst: f64,
}

/// `ratio` is the memory that the card has over the memory that the preset asks for. What happens depends on the game:
/// some load simpler textures and lose almost nothing, others swap with the RAM all the time and fall to a fraction. In
/// the published tests of cards with 4 and 6 GB there is everything from no loss to a sixth of the FPS.
fn shortage(ratio: f64) -> Left {
    const KNEE: f64 = 0.7;
    const CLIFF: f64 = 0.9;
    let usual = if ratio >= KNEE { ratio.powf(0.6) } else { KNEE.powf(0.6) * (ratio / KNEE).powf(1.5) };
    let worst = if ratio >= CLIFF { 1.0 - 6.5 * (1.0 - ratio) } else { 0.35 * (ratio / CLIFF).powf(2.2) };
    Left { usual, worst }
}

/// What was found on this PC and the equivalent model in the database.
#[derive(Clone, Debug, Serialize)]
pub struct Detected {
    /// Name as Windows shows it.
    name: String,
    /// `None` when the model isn't in the database.
    known: Option<&'static str>,
    /// The name doesn't tell the exact model, so the ranges are wider.
    loose: bool,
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
    machine: (Option<Cpu>, Option<Gpu>),
}

fn local(ctx: &Arc<Ctx>) -> Local {
    let s = ctx.hub.latest();
    let portable = smbios::read().is_portable;
    let cpu = hardware::cpu(&s.cpu.name);
    let live = s.gpu();
    // There are versions of the same card with more or less memory: the installed one counts.
    let gb = live.and_then(|g| g.vram_total.get()).unwrap_or(0.0) / (1u64 << 30) as f64;
    let gpu = live.and_then(|g| hardware::gpu(&g.name, portable, &s.cpu.name)).map(|g| g.with_memory(gb));
    Local {
        cpu: Detected {
            name: s.cpu.name.trim().into(),
            known: cpu.map(|c| c.name),
            loose: cpu.is_some_and(|c| c.loose),
        },
        gpu: Detected {
            name: live.map_or(String::new(), |g| g.name.clone()),
            known: gpu.map(|g| g.name),
            loose: gpu.is_some_and(|g| g.loose),
        },
        machine: (cpu, gpu),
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
        Some(n) => {
            hardware::CPUS.iter().find(|c| c.0 == n).map(|&(name, i)| Cpu { name, index: i as f64, loose: false })
        }
        None => l.machine.0,
    };
    let gpu = match gpu {
        Some(n) => hardware::GPUS.iter().find(|g| g.0 == n).map(|&(name, i, v)| Gpu {
            name,
            index: i as f64,
            vram_gb: v as f64,
            loose: false,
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
        let m = Machine { gpu: hardware::gpu(gpu, portable, cpu).unwrap(), cpu: hardware::cpu(cpu).unwrap() };
        estimate(&g, &m, r, q)
    }

    /// Averages of the laptops tested by Notebookcheck, without ray tracing and without upscaling.
    #[test]
    fn matches_published_measurements() {
        use {Quality::*, Resolution::*};
        const RTX_3060: &str = "NVIDIA GeForce RTX 3060 Laptop GPU";
        const RTX_3050: &str = "NVIDIA GeForce RTX 3050 Laptop GPU";
        let cases = [
            ("cp2077", RTX_3060, Hd, Low, 105.0),
            ("cp2077", RTX_3060, Hd, Medium, 89.0),
            ("cp2077", RTX_3060, Hd, High, 68.0),
            ("cp2077", RTX_3060, Hd, Ultra, 61.0),
            ("cp2077", RTX_3060, Qhd, Ultra, 37.0),
            ("cp2077", RTX_3060, Uhd, Ultra, 15.0),
            ("starfield", RTX_3060, Hd, High, 40.1),
            ("starfield", RTX_3060, Hd, Ultra, 35.3),
            ("starfield", RTX_3060, Qhd, Ultra, 28.6),
            ("starfield", RTX_3060, Uhd, Ultra, 18.8),
            ("f125", RTX_3060, Hd, Low, 186.8),
            ("f125", RTX_3060, Hd, Medium, 165.1),
            ("f125", RTX_3060, Hd, High, 126.5),
            ("gtav", RTX_3060, Hd, High, 154.0),
            ("gtav", RTX_3060, Hd, Ultra, 90.0),
            ("gtav", RTX_3060, Qhd, Ultra, 74.0),
            // The 6 GB aren't enough from the High preset on, and this game falls apart.
            ("stalker2", RTX_3060, Hd, Medium, 54.7),
            ("stalker2", RTX_3060, Hd, High, 16.1),
            ("stalker2", RTX_3060, Hd, Ultra, 11.6),
            ("stalker2", RTX_3060, Qhd, Ultra, 4.0),
            ("starfield", RTX_3050, Hd, Low, 41.4),
            ("starfield", RTX_3050, Hd, Medium, 34.0),
            ("starfield", RTX_3050, Hd, High, 25.7),
            ("starfield", RTX_3050, Hd, Ultra, 23.1),
            ("liesofp", RTX_3050, Hd, Low, 82.1),
            ("liesofp", RTX_3050, Hd, Medium, 72.9),
            ("liesofp", RTX_3050, Hd, High, 62.8),
            ("liesofp", RTX_3050, Hd, Ultra, 55.7),
            // Here the same lack of memory costs almost nothing: the game loads simpler textures.
            ("diablo4", RTX_3050, Hd, Low, 94.2),
            ("diablo4", RTX_3050, Hd, Medium, 75.2),
            ("diablo4", RTX_3050, Hd, High, 69.3),
            ("diablo4", RTX_3050, Hd, Ultra, 57.2),
            ("cp2077", "NVIDIA GeForce RTX 4050 Laptop GPU", Hd, Ultra, 65.0),
            ("cp2077", "NVIDIA GeForce RTX 4050 Laptop GPU", Qhd, Ultra, 32.0),
            ("cp2077", "NVIDIA GeForce RTX 3070 Ti Laptop GPU", Hd, Ultra, 79.2),
            ("cp2077", "NVIDIA GeForce RTX 3070 Ti Laptop GPU", Qhd, Ultra, 50.1),
            ("cp2077", "NVIDIA GeForce RTX 3080 Ti Laptop GPU", Hd, Ultra, 93.6),
            ("cp2077", "NVIDIA GeForce RTX 3080 Ti Laptop GPU", Qhd, Ultra, 55.4),
        ];
        let wrong: Vec<_> = cases
            .into_iter()
            .filter_map(|(game, gpu, r, q, real)| {
                let e = fps(game, "i7-11800H", gpu, true, r, q);
                let inside = (e.low..=e.high).contains(&real);
                (!inside).then(|| format!("{game} {r:?} {q:?} on {gpu}: {real} measured, {} to {} here", e.low, e.high))
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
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
                let gpu = Gpu { name, index: index as f64, vram_gb: 16.0, loose: false };
                let cpu = hardware::cpu("AMD Ryzen 5 5600 6-Core Processor").unwrap();
                let e = estimate(&g, &Machine { gpu, cpu }, Resolution::Hd, Quality::High);
                assert!(e.fps >= last, "{} on {}", name, g.name);
                assert!(e.low <= e.fps && e.fps <= e.high);
                last = e.fps;
            }
        }
    }

    #[test]
    fn lack_of_video_memory() {
        let (usual, worst) = (|r| shortage(r).usual, |r| shortage(r).worst);
        assert!((usual(1.0) - 1.0).abs() < 1e-9 && (worst(1.0) - 1.0).abs() < 1e-9);
        assert!(usual(0.9) > 0.9 && usual(0.5) < 0.55 && usual(0.3) < 0.3);
        // No step where the curves change.
        assert!((usual(0.7) - usual(0.6999)).abs() < 1e-3);
        assert!((worst(0.9) - worst(0.8999)).abs() < 1e-3);
        for r in (5..100).map(|r| r as f64 / 100.0) {
            assert!(worst(r) > 0.0 && worst(r) <= usual(r) && worst(r) < worst(r + 0.01), "{r}");
        }
    }

    /// Without enough memory nobody can say which of the two the game does, so the range covers both.
    #[test]
    fn the_range_opens_up_when_video_memory_runs_short() {
        use {Quality::*, Resolution::*};
        let laptop = "NVIDIA GeForce RTX 3060 Laptop GPU";
        let enough = fps("stalker2", "i7-11800H", laptop, true, Hd, Medium);
        let short = fps("stalker2", "i7-11800H", laptop, true, Hd, High);
        assert!(!enough.vram && short.vram);
        assert!(enough.high / enough.low < 1.6 && short.high / short.low > 3.0, "{enough:?} {short:?}");
    }

    #[test]
    fn a_match_that_is_only_approximate_has_a_wider_range() {
        use {Quality::*, Resolution::*};
        let width = |gpu: &str| {
            let e = fps("cs2", "i5-12400", gpu, true, Hd, High);
            (e.high - e.low) / e.fps
        };
        assert!(width("Intel(R) UHD Graphics") > width("Intel(R) UHD Graphics 770") + 0.1);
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
