//! IA Local: mede a velocidade real da memória e estima quais modelos de linguagem rodam bem neste PC.
//!
//! Gerar um token exige ler o modelo inteiro da memória uma vez. Por isso a velocidade máxima é a banda dividida
//! pelo tamanho do modelo, e programas reais alcançam de 55% a 85% desse valor.

use crate::core::providers::gpu::Adapter;
use crate::core::win::system_dll;
use crate::core::{ApiError, Res};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::*;

const GB: f64 = 1e9;
/// Parte da banda que programas como o llama.cpp aproveitam na prática.
const EFFICIENCY: (f64, f64) = (0.55, 0.85);
/// Contexto considerado: cerca de 12 páginas de texto.
pub const CONTEXT: u64 = 8192;
/// Memória de trabalho do programa, fora o modelo.
const OVERHEAD: f64 = 0.6 * GB;
/// RAM que fica para o Windows e os outros programas.
const SYSTEM: f64 = 4.0 * GB;

struct Model {
    size: &'static str,
    quant: &'static str,
    bytes: u64,
    layers: u64,
}

/// Tamanhos dos arquivos GGUF oficiais do Qwen3, que existe nas quatro medidas mais comuns.
const MODELS: [Model; 8] = [
    Model { size: "4B", quant: "Q4", bytes: 2_497_280_256, layers: 36 },
    Model { size: "4B", quant: "Q8", bytes: 4_280_404_704, layers: 36 },
    Model { size: "8B", quant: "Q4", bytes: 5_027_783_488, layers: 36 },
    Model { size: "8B", quant: "Q8", bytes: 8_709_518_112, layers: 36 },
    Model { size: "14B", quant: "Q4", bytes: 9_001_752_960, layers: 40 },
    Model { size: "14B", quant: "Q8", bytes: 15_698_533_728, layers: 40 },
    Model { size: "32B", quant: "Q4", bytes: 19_762_149_024, layers: 64 },
    Model { size: "32B", quant: "Q8", bytes: 34_817_718_912, layers: 64 },
];

impl Model {
    /// Memória da conversa: chave e valor de 8 cabeças com 128 números de 16 bits, por camada e por token.
    fn context(&self) -> f64 {
        (self.layers * 2 * 8 * 128 * 2 * CONTEXT) as f64
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// Cabe inteiro na VRAM.
    Gpu,
    /// Parte na VRAM, parte na RAM.
    Split,
    /// Só na RAM, calculado pela CPU ou pela GPU integrada.
    Ram,
    No,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub size: String,
    pub quant: String,
    /// Arquivo do modelo, em bytes.
    pub bytes: u64,
    /// Modelo, contexto e memória de trabalho.
    pub need: u64,
    pub fit: Fit,
    /// Parte do modelo que fica na VRAM, de 0 a 1.
    pub on_gpu: f64,
    /// Faixa estimada de tokens por segundo.
    pub tokens: Option<(f64, f64)>,
}

/// Memória disponível, em bytes, e banda, em GB/s.
#[derive(Clone, Copy, Debug)]
pub struct Room {
    pub bytes: f64,
    pub gbps: f64,
}

pub fn estimate(gpu: Option<Room>, ram_total: f64, ram_gbps: f64) -> Vec<Row> {
    let ram_room = (ram_total - SYSTEM).max(0.0);
    let row = |m: &Model| {
        let (w, need) = (m.bytes as f64, m.bytes as f64 + m.context() + OVERHEAD);
        let layer = (w + m.context()) / m.layers as f64;
        let on_gpu =
            gpu.map_or(0.0, |g| ((g.bytes - OVERHEAD).max(0.0) / layer).floor().min(m.layers as f64) / m.layers as f64);
        let rest = (w + m.context()) * (1.0 - on_gpu) + if on_gpu < 1.0 { OVERHEAD } else { 0.0 };
        let fit = match on_gpu {
            x if x >= 1.0 => Fit::Gpu,
            _ if rest > ram_room => Fit::No,
            x if x > 0.0 => Fit::Split,
            _ => Fit::Ram,
        };
        let tokens = (fit != Fit::No).then(|| {
            let time = gpu.map_or(0.0, |g| w * on_gpu / (g.gbps * GB)) + w * (1.0 - on_gpu) / (ram_gbps * GB);
            (EFFICIENCY.0 / time, EFFICIENCY.1 / time)
        });
        let on_gpu = if fit == Fit::No { 0.0 } else { on_gpu };
        Row { size: m.size.into(), quant: m.quant.into(), bytes: m.bytes, need: need as u64, fit, on_gpu, tokens }
    };
    MODELS.iter().map(row).collect()
}

type CreateDevice = unsafe extern "system" fn(
    *mut std::ffi::c_void,
    D3D_DRIVER_TYPE,
    HMODULE,
    u32,
    *const D3D_FEATURE_LEVEL,
    u32,
    u32,
    *mut *mut std::ffi::c_void,
    *mut D3D_FEATURE_LEVEL,
    *mut *mut std::ffi::c_void,
) -> windows::core::HRESULT;

pub struct Vram {
    /// GB/s copiando dentro da própria memória de vídeo, contando leitura e gravação.
    pub gbps: f64,
    /// Quanto o Windows reserva hoje para um programa novo, em bytes.
    pub budget: u64,
}

/// Mede a banda da VRAM copiando blocos grandes. `on` recebe a banda parcial e o andamento, e cancela com `false`.
pub fn vram(a: &Adapter, on: &mut dyn FnMut(f64, f64) -> bool) -> Res<Option<Vram>> {
    let err = |what: &'static str| move |e: windows::core::Error| ApiError::from(e).context(what);
    unsafe {
        let f = CreateDXGIFactory1::<IDXGIFactory1>().map_err(err("O DirectX não respondeu"))?;
        let adapter = (0..)
            .map_while(|i| f.EnumAdapters1(i).ok())
            .find(|x| {
                x.GetDesc1()
                    .is_ok_and(|d| (d.AdapterLuid.LowPart, d.AdapterLuid.HighPart) == (a.luid.LowPart, a.luid.HighPart))
            })
            .ok_or_else(|| ApiError::new("A placa de vídeo não está mais disponível."))?;
        // Carregada só aqui: o app não gasta memória com o Direct3D fora deste teste.
        let lib =
            system_dll("d3d11.dll").ok_or_else(|| ApiError::unsupported("Este Windows não tem o Direct3D 11."))?;
        let create: libloading::os::windows::Symbol<CreateDevice> =
            lib.get(b"D3D11CreateDevice\0").map_err(|e| ApiError::unsupported(e.to_string()))?;
        let (mut dev, mut ctx) = (std::ptr::null_mut(), std::ptr::null_mut());
        create(
            adapter.as_raw(),
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            0,
            std::ptr::null(),
            0,
            D3D11_SDK_VERSION,
            &mut dev,
            std::ptr::null_mut(),
            &mut ctx,
        )
        .ok()
        .map_err(err("O driver de vídeo recusou o teste"))?;
        let (dev, ctx) = (ID3D11Device::from_raw(dev), ID3D11DeviceContext::from_raw(ctx));
        let budget = adapter
            .cast::<IDXGIAdapter3>()
            .and_then(|x| {
                let mut i = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                x.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut i)?;
                Ok(i.Budget)
            })
            .unwrap_or(a.dedicated_bytes / 10 * 9);
        let make = |size: u32| -> windows::core::Result<ID3D11Buffer> {
            let d = D3D11_BUFFER_DESC {
                ByteWidth: size,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                MiscFlags: D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS.0 as u32,
                ..Default::default()
            };
            let mut b = None;
            dev.CreateBuffer(&d, None, Some(&mut b))?;
            b.ok_or_else(windows::core::Error::empty)
        };
        let (size, x, y) = [256u32, 128, 64]
            .iter()
            .find_map(|mb| Some((mb << 20, make(mb << 20).ok()?, make(mb << 20).ok()?)))
            .ok_or_else(|| ApiError::new("Não há memória de vídeo livre para o teste."))?;
        let mut done = None;
        dev.CreateQuery(&D3D11_QUERY_DESC { Query: D3D11_QUERY_EVENT, MiscFlags: 0 }, Some(&mut done))
            .map_err(err("O driver de vídeo recusou o teste"))?;
        let done = done.ok_or_else(|| ApiError::new("O driver de vídeo recusou o teste."))?;

        // Cópias em lotes curtos: o driver não acusa travamento e a tela continua respondendo.
        let batch = |copies: u32| -> Res<f64> {
            let t = Instant::now();
            for i in 0..copies {
                if i % 2 == 0 {
                    ctx.CopyResource(&y, &x);
                } else {
                    ctx.CopyResource(&x, &y);
                }
            }
            ctx.End(&done);
            ctx.Flush();
            loop {
                let mut ok = windows::core::BOOL(0);
                ctx.GetData(&done, Some(&mut ok as *mut _ as *mut _), 4, 0)
                    .map_err(err("A placa de vídeo parou de responder"))?;
                if ok.as_bool() {
                    break;
                }
                if t.elapsed() > Duration::from_secs(10) {
                    return Err(ApiError::new("A placa de vídeo demorou demais para responder."));
                }
                if t.elapsed() > Duration::from_millis(2) {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            Ok(t.elapsed().as_secs_f64())
        };
        let first = batch(2)?.max(1e-5);
        let copies = ((0.06 / first * 2.0) as u32).clamp(2, 4000);
        // O clock da memória leva cerca de um segundo para subir.
        let (warm, total) = (1.5, 4.5);
        let start = Instant::now();
        let mut all = vec![];
        while start.elapsed().as_secs_f64() < total {
            let v = 2.0 * size as f64 * copies as f64 / batch(copies)? / GB;
            let t = start.elapsed().as_secs_f64();
            if t > warm {
                all.push(v);
            }
            if !on(v, (t / total).min(1.0)) {
                return Ok(None);
            }
        }
        all.sort_by(f64::total_cmp);
        let gbps = all.get(all.len() * 3 / 4).copied().unwrap_or(0.0);
        Ok(Some(Vram { gbps, budget }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of<'a>(r: &'a [Row], size: &str, quant: &str) -> &'a Row {
        r.iter().find(|r| r.size == size && r.quant == quant).unwrap()
    }

    #[test]
    fn notebook_com_6_gb_de_vram() {
        let r = estimate(Some(Room { bytes: 5.2 * GB, gbps: 280.0 }), 16.0 * GB, 42.0);
        let a = of(&r, "4B", "Q4");
        assert_eq!(a.fit, Fit::Gpu);
        let t = a.tokens.unwrap();
        assert!((60.0..65.0).contains(&t.0) && (93.0..98.0).contains(&t.1), "{t:?}");
        // 8B Q4 com contexto precisa de 6,8 GB: transborda para a RAM e fica bem mais lento.
        let b = of(&r, "8B", "Q4");
        assert_eq!(b.fit, Fit::Split);
        assert!(b.on_gpu > 0.6 && b.on_gpu < 0.9 && b.tokens.unwrap().1 < 25.0, "{b:?}");
        assert_eq!(of(&r, "32B", "Q4").fit, Fit::No);
        assert_eq!(of(&r, "32B", "Q4").tokens, None);
    }

    #[test]
    fn sem_placa_dedicada_usa_a_ram() {
        let r = estimate(None, 32.0 * GB, 60.0);
        assert!(r.iter().all(|x| matches!(x.fit, Fit::Ram | Fit::No)));
        assert_eq!(of(&r, "32B", "Q4").fit, Fit::Ram);
        assert_eq!(of(&r, "32B", "Q8").fit, Fit::No);
    }
}
