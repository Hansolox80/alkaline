//! FPS Estimado: cruza a GPU e a CPU com uma base local de jogos.
//! Tudo aqui é estimativa por faixa de hardware, e é apresentado assim na interface.

mod games;
mod hardware;

use crate::core::{http, smbios, ApiError, Ctx, Res};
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
    /// Limite do próprio jogo.
    Game,
}

#[derive(Clone, Debug, Serialize)]
pub struct Estimate {
    id: &'static str,
    name: &'static str,
    genre: Genre,
    fps: f64,
    /// Faixa provável.
    low: f64,
    high: f64,
    limit: LimitedBy,
    /// O preset pede mais memória de vídeo do que a placa tem.
    vram: bool,
    lock: Option<u16>,
}

struct Machine {
    gpu: Gpu,
    cpu: f64,
}

fn estimate(g: &Game, m: &Machine, res: Resolution, quality: Quality) -> Estimate {
    let (r, q) = (res as usize, quality as usize);
    // Presets menores aliviam pouco a CPU; no Ultra os multiplicadores são 1.
    let (gpu_scale, cpu_scale, vram_scale) =
        (g.scale.get(q).map_or(1.0, |s| *s as f64), [1.15, 1.08, 1.03, 1.0][q], [0.55, 0.7, 0.85, 1.0][q]);
    let need = g.vram[r] as f64 * vram_scale;
    let short = !m.gpu.integrated() && need > m.gpu.vram_gb * 1.02;
    let mut by_gpu = g.gpu[r] as f64 * gpu_scale * m.gpu.index / 100.0;
    if short {
        by_gpu *= shortage(m.gpu.vram_gb / need);
    }
    let by_cpu = g.cpu as f64 * cpu_scale * m.cpu / 100.0;
    // O componente mais lento manda, mas quando os dois ficam próximos o FPS cai um pouco abaixo de ambos.
    let free = (by_gpu.powi(-6) + by_cpu.powi(-6)).powf(-1.0 / 6.0);
    // Notebooks variam com o limite de energia da GPU; vídeo integrado, com a velocidade da RAM.
    let spread = match m.gpu {
        g if g.integrated() => 0.25,
        g if g.portable() => 0.20,
        _ => 0.15,
    };
    let lock = g.lock.map_or(f64::INFINITY, f64::from);
    Estimate {
        id: g.id,
        name: g.name,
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

/// Perda de FPS quando falta memória de vídeo: leve no começo, grande quando falta muito.
fn shortage(ratio: f64) -> f64 {
    const KNEE: f64 = 0.7;
    if ratio >= KNEE {
        ratio.powf(0.6)
    } else {
        KNEE.powf(0.6) * (ratio / KNEE).powf(1.5)
    }
}

/// O que foi encontrado neste PC e o modelo equivalente na base.
#[derive(Clone, Debug, Serialize)]
pub struct Detected {
    /// Nome como o Windows mostra.
    name: String,
    /// `None` quando o modelo não está na base.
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
        // Há versões da mesma placa com mais ou menos memória: vale a que está instalada.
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
    /// Modelo da base; ausente = o deste PC.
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
    let missing = |what| ApiError::invalid(format!("Este modelo de {what} não está na base. Escolha o mais parecido."));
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
    /// Identificador do jogo na base local.
    game: String,
    resolution: Resolution,
    quality: Quality,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Online {
    avg: f64,
    low1: Option<f64>,
}

/// Consulta opcional ao HowManyFPS, com a chave da pessoa e só quando ela clica.
/// O pedido leva apenas os modelos da CPU e da GPU, o jogo, a resolução e o preset.
pub fn online(ctx: &Arc<Ctx>, a: OnlineArgs) -> Res<Online> {
    let c = ctx.config();
    let (url, key) = (c.howmanyfps_url.trim(), c.howmanyfps_key.trim());
    if url.is_empty() || key.is_empty() {
        return Err(ApiError::invalid("Informe o endereço e a chave da API que o HowManyFPS enviou a você."));
    }
    if !url.starts_with("https://") {
        return Err(ApiError::invalid("O endereço da API precisa começar com https://."));
    }
    let game = games::all().find(|g| g.id == a.game).ok_or_else(|| ApiError::invalid("Jogo desconhecido."))?;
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
        // O serviço só tem três presets.
        "preset": match a.quality {
            Quality::Low => "Low",
            Quality::Medium => "Medium",
            Quality::High | Quality::Ultra => "High",
        },
    });
    let text = http::fetch("POST", url, &headers, body.to_string().as_bytes()).map_err(|e| e.context("HowManyFPS"))?;
    parse_online(&text)
}

fn auth_header(kind: &str, key: &str) -> Res<String> {
    // Uma quebra de linha na chave viraria outro cabeçalho.
    if key.chars().any(|c| c.is_control()) {
        return Err(ApiError::invalid("A chave da API contém caracteres inválidos."));
    }
    let auth = if kind == "x-api-key" { format!("X-API-Key: {key}") } else { format!("Authorization: Bearer {key}") };
    Ok(format!("Content-Type: application/json\r\nAccept: application/json\r\n{auth}\r\n"))
}

fn parse_online(text: &str) -> Res<Online> {
    let v: serde_json::Value =
        serde_json::from_str(text).map_err(|_| ApiError::new("O HowManyFPS devolveu uma resposta que não é JSON."))?;
    let find = |name: &str| {
        [&v, &v["data"], &v["result"]].into_iter().find_map(|x| x[name].as_f64()).filter(|x| x.is_finite() && *x > 0.0)
    };
    let avg = find("avgFps").ok_or_else(|| ApiError::new("O HowManyFPS não tem dados para esta combinação."))?;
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

    /// Medições da Notebookcheck em um notebook com RTX 3060 e i7-11800H.
    #[test]
    fn bate_com_medicoes_publicadas() {
        use {Quality::*, Resolution::*};
        let cases = [(Hd, Low, 105.0), (Hd, Medium, 89.0), (Hd, High, 68.0), (Hd, Ultra, 61.0), (Qhd, Ultra, 37.0)];
        for (r, q, real) in cases {
            let e = fps("cp2077", "i7-11800H", "NVIDIA GeForce RTX 3060 Laptop GPU", true, r, q);
            assert!((e.low..=e.high).contains(&real), "{r:?} {q:?}: {e:?} e a medição é {real}");
        }
    }

    #[test]
    fn aponta_quem_limita() {
        use {Quality::*, Resolution::*};
        let weak_cpu = fps("cs2", "Core i5-7400", "GeForce RTX 4090", false, Hd, Low);
        assert_eq!(weak_cpu.limit, LimitedBy::Cpu);
        let weak_gpu = fps("cp2077", "Ryzen 7 7800X3D", "GeForce GTX 1650", false, Uhd, Ultra);
        assert_eq!(weak_gpu.limit, LimitedBy::Gpu);
        assert!(weak_gpu.vram && weak_gpu.fps < 10.0);
        // O jogo trava em 60, mesmo com folga.
        let locked = fps("eldenring", "Ryzen 7 7800X3D", "GeForce RTX 4080", false, Hd, Ultra);
        assert_eq!((locked.fps, locked.limit), (60.0, LimitedBy::Game));
    }

    #[test]
    fn placa_melhor_nunca_rende_menos() {
        let mut gpus: Vec<_> = hardware::GPUS.iter().filter(|g| g.2 >= 8.0).collect();
        gpus.sort_by(|a, b| a.1.total_cmp(&b.1));
        for g in games::all() {
            let mut last = 0.0;
            for &&(name, index, _) in &gpus {
                // Mesma memória, para comparar só a força da placa.
                let gpu = Gpu { name, index: index as f64, vram_gb: 16.0 };
                let e = estimate(&g, &Machine { gpu, cpu: 100.0 }, Resolution::Hd, Quality::High);
                assert!(e.fps >= last, "{} em {}", name, g.name);
                assert!(e.low <= e.fps && e.fps <= e.high);
                last = e.fps;
            }
        }
    }

    #[test]
    fn falta_de_memoria_de_video() {
        assert!((shortage(1.0) - 1.0).abs() < 1e-9);
        assert!(shortage(0.9) > 0.9 && shortage(0.5) < 0.55 && shortage(0.3) < 0.3);
        // Sem degrau na mudança de curva.
        assert!((shortage(0.7) - shortage(0.6999)).abs() < 1e-3);
    }

    #[test]
    fn resposta_e_autenticacao_do_servico() {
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
