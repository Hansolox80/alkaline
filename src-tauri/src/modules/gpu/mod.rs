//! Ficha técnica das placas de vídeo, no estilo do GPU-Z.

use crate::core::providers::d3dkmt;
use crate::core::providers::gpu::{Adapter, GpuHub, Vendor};
use crate::core::providers::nvml::{clock, PowerLimits};
use crate::core::sys::storage::{self, PcieLink};
use crate::core::sys::{devices, tweaks::Tweak};
use crate::core::{Ctx, Res};
use serde::Serialize;
use std::sync::Arc;

#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Clocks {
    pub base_mhz: Option<f64>,
    pub boost_mhz: Option<f64>,
    pub max_core_mhz: Option<f64>,
    pub mem_mhz: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub current_w: f64,
    pub default_w: Option<f64>,
    /// Menor e maior limite que o driver aceita.
    pub range_w: Option<(f64, f64)>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    pub id: String,
    pub name: String,
    pub vendor: Vendor,
    pub integrated: bool,
    /// Em repouso: campos que exigiriam acordar a GPU ficam vazios.
    pub asleep: bool,
    pub architecture: Option<String>,
    pub cores: Option<u32>,
    pub device_id: String,
    pub board_maker: Option<&'static str>,
    pub revision: String,
    pub vram_bytes: u64,
    pub shared_bytes: u64,
    pub vram_type: Option<&'static str>,
    pub bus_width: Option<u32>,
    /// Largura de banda teórica da VRAM em GB/s.
    pub bandwidth_gbs: Option<f64>,
    pub clocks: Clocks,
    pub driver_version: Option<String>,
    /// Numeração pública da NVIDIA ("581.42").
    pub driver_public: Option<String>,
    pub driver_date_ms: Option<u64>,
    pub wddm: Option<String>,
    pub feature_level: Option<&'static str>,
    pub vbios: Option<String>,
    pub link: Option<PcieLink>,
    pub rebar: Option<bool>,
    pub hags: Option<bool>,
    pub limits: Option<Limits>,
    pub temp_slowdown: Option<f64>,
    pub temp_shutdown: Option<f64>,
    pub instance_id: Option<String>,
}

pub fn list(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Sheet>> {
    Ok(sheets(ctx, true))
}

/// `full` inclui o nível de Direct3D, que carrega o driver de vídeo inteiro no processo. A auditoria não precisa dele.
pub fn sheets(ctx: &Arc<Ctx>, full: bool) -> Vec<Sheet> {
    let hags = Tweak::Hags.is_on().ok();
    // Copia os adaptadores para não segurar a trava durante as consultas ao Windows.
    let adapters = ctx.hub.gpus.lock().adapters.clone();
    adapters
        .iter()
        .map(|a| {
            let mut s = base_sheet(a);
            s.hags = hags;
            if !s.asleep {
                vendor_sheet(&ctx.hub.gpus.lock(), a, &mut s);
                s.feature_level = full.then(|| feature_level(a)).flatten();
            }
            s
        })
        .collect()
}

fn base_sheet(a: &Adapter) -> Sheet {
    let dev = a.instance_id.as_deref().and_then(devices::describe);
    let ver = dev.as_ref().and_then(|d| d.driver_version.clone());
    Sheet {
        id: a.id.clone(),
        name: a.name.clone(),
        vendor: a.vendor,
        integrated: a.integrated,
        asleep: GpuHub::is_asleep(a),
        architecture: None,
        cores: None,
        device_id: format!("{:04X}:{:04X}", a.vendor_id, a.device_id),
        board_maker: board_maker(a.subsys_id & 0xFFFF),
        revision: format!("{:02X}", a.revision),
        vram_bytes: a.dedicated_bytes,
        shared_bytes: a.shared_bytes,
        vram_type: None,
        bus_width: None,
        bandwidth_gbs: None,
        clocks: Clocks::default(),
        driver_public: ver.as_deref().filter(|_| a.vendor == Vendor::Nvidia).and_then(nvidia_public),
        driver_version: ver,
        driver_date_ms: dev.and_then(|d| d.driver_date_ms),
        wddm: d3dkmt::wddm(a.luid),
        feature_level: None,
        vbios: None,
        link: a.instance_id.as_deref().and_then(|id| devices::locate(id, false)).and_then(storage::pcie_link),
        rebar: devices::resizable_bar(a),
        hags: None,
        limits: None,
        temp_slowdown: None,
        temp_shutdown: None,
        instance_id: a.instance_id.clone(),
    }
}

fn vendor_sheet(h: &GpuHub, a: &Adapter, s: &mut Sheet) {
    if let (Some(n), Some(i)) = (&h.nvml, a.nvml) {
        s.architecture = n.architecture(i).map(String::from);
        s.cores = n.cores(i);
        s.bus_width = n.bus_width(i);
        s.vbios = n.vbios(i);
        s.clocks.max_core_mhz = n.max_clock(i, clock::GRAPHICS);
        s.clocks.mem_mhz = n.max_clock(i, clock::MEMORY);
        if let Some((g, w, mg, mw)) = n.pcie(i) {
            s.link = Some(PcieLink { gen: g, width: w, max_gen: mg, max_width: mw });
        }
        s.limits = n.power_limits(i).map(|p: PowerLimits| Limits {
            current_w: p.current_w,
            default_w: p.default_w,
            range_w: p.range_w,
        });
        // NVML_TEMPERATURE_THRESHOLD_SHUTDOWN = 0, SLOWDOWN = 1
        s.temp_shutdown = n.threshold(i, 0);
        s.temp_slowdown = n.threshold(i, 1);
        s.rebar = n.bar1_total(i).map(|b| b >= a.dedicated_bytes as f64 * 0.9).or(s.rebar);
        if let Some((_, total)) = n.memory(i) {
            s.vram_bytes = total as u64;
        }
    }
    if let (Some(n), Some(i)) = (&h.nvapi, a.nvapi) {
        s.vram_type = n.ram_type(i);
        s.clocks.base_mhz = n.reference_clock(i, 1);
        s.clocks.boost_mhz = n.reference_clock(i, 2);
    }
    s.bandwidth_gbs = match (s.clocks.mem_mhz, s.bus_width, s.vram_type) {
        (Some(m), Some(w), Some(t)) => bandwidth(m, w, t),
        _ => None,
    };
}

/// A NVML informa o clock da VRAM em MHz de barramento; a taxa por pino depende do tipo de memória.
fn bandwidth(mem_mhz: f64, bus_bits: u32, kind: &str) -> Option<f64> {
    let per_clock = match kind {
        "GDDR5" | "GDDR6" | "GDDR6X" | "GDDR7" | "GDDR5X" => 2.0,
        "HBM2" | "HBM" | "HBM3" | "DDR3" | "DDR4" => 2.0,
        _ => return None,
    };
    Some(mem_mhz * per_clock * bus_bits as f64 / 8.0 / 1000.0)
}

/// "32.0.15.8142" → "581.42": os cinco últimos dígitos formam a versão pública.
pub fn nvidia_public(v: &str) -> Option<String> {
    let d: String = v.chars().filter(char::is_ascii_digit).collect();
    let t = d.get(d.len().checked_sub(5)?..)?;
    Some(format!("{}.{}", t[..3].trim_start_matches('0'), &t[3..]))
}

fn board_maker(id: u32) -> Option<&'static str> {
    Some(match id {
        0x1002 | 0x1022 => "AMD",
        0x1025 => "Acer",
        0x1028 => "Dell / Alienware",
        0x103C => "HP",
        0x1043 => "ASUS",
        0x107D => "Leadtek",
        0x10B0 => "Gainward",
        0x10DE => "NVIDIA",
        0x144D => "Samsung",
        0x1458 => "Gigabyte",
        0x1462 => "MSI",
        0x148C => "PowerColor",
        0x1558 => "Clevo",
        0x1569 => "Palit",
        0x1682 | 0x1EAE => "XFX",
        0x174B | 0x1DA2 => "Sapphire",
        0x17AA => "Lenovo",
        0x1849 => "ASRock",
        0x196E => "PNY",
        0x19DA => "Zotac",
        0x1B4C => "Galax / KFA2",
        0x1D05 => "Tongfang",
        0x3842 => "EVGA",
        0x7377 => "Colorful",
        0x8086 => "Intel",
        _ => return None,
    })
}

/// Nível de recursos Direct3D. Cria um dispositivo temporário, por isso só roda com a GPU acordada.
fn feature_level(a: &Adapter) -> Option<&'static str> {
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::Direct3D::*;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::*;
    unsafe {
        let f = CreateDXGIFactory1::<IDXGIFactory1>().ok()?;
        let ad = (0..).map_while(|i| f.EnumAdapters1(i).ok()).find(|x| {
            x.GetDesc1()
                .is_ok_and(|d| (d.AdapterLuid.HighPart, d.AdapterLuid.LowPart) == (a.luid.HighPart, a.luid.LowPart))
        })?;
        let mut level = D3D_FEATURE_LEVEL::default();
        D3D11CreateDevice(
            &ad,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_FLAG(0),
            Some(&[
                D3D_FEATURE_LEVEL_12_1,
                D3D_FEATURE_LEVEL_12_0,
                D3D_FEATURE_LEVEL_11_1,
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_1,
                D3D_FEATURE_LEVEL_10_0,
            ]),
            D3D11_SDK_VERSION,
            None,
            Some(&mut level),
            None,
        )
        .ok()?;
        Some(match level {
            D3D_FEATURE_LEVEL_12_1 => "12_1",
            D3D_FEATURE_LEVEL_12_0 => "12_0",
            D3D_FEATURE_LEVEL_11_1 => "11_1",
            D3D_FEATURE_LEVEL_11_0 => "11_0",
            D3D_FEATURE_LEVEL_10_1 => "10_1",
            _ => "10_0",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versao_publica_nvidia() {
        assert_eq!(nvidia_public("32.0.15.8142").as_deref(), Some("581.42"));
        assert_eq!(nvidia_public("31.0.15.5222").as_deref(), Some("552.22"));
        assert_eq!(nvidia_public("9.1"), None);
    }

    #[test]
    fn largura_de_banda() {
        // RTX 3060 desktop: 15 Gb/s, 192 bits = 360 GB/s
        assert_eq!(bandwidth(7500.0, 192, "GDDR6"), Some(360.0));
        assert_eq!(bandwidth(7500.0, 192, "?"), None);
    }
}
