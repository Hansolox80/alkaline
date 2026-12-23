//! Sistema completo: Windows, placa-mãe, CPU, RAM, GPUs, monitores, rede e barramentos.

mod usb;

use crate::core::cpuinfo::{self, CpuInfo};
use crate::core::providers::sidecar::DimmTimings;
use crate::core::providers::{gpu::Adapter, net};
use crate::core::reg::{self, Hive};
use crate::core::smbios::{self, Smbios};
use crate::core::sys::storage::{self, PcieLink, PhysicalDisk, Volume};
use crate::core::sys::{devices, display};
use crate::core::win::{boot_time_ms, from_wide, uptime_ms};
use crate::core::wmi::Wmi;
use crate::core::{Ctx, Res};
use serde::Serialize;
use std::sync::{Arc, OnceLock};
use windows::Win32::Devices::Properties::*;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Os {
    pub name: String,
    pub version: Option<String>,
    pub build: String,
    pub arch: &'static str,
    pub hostname: String,
    pub username: String,
    pub install_ms: Option<u64>,
    pub boot_ms: u64,
    pub uptime_ms: u64,
    pub uefi: Option<bool>,
    pub secure_boot: Option<bool>,
    pub tpm: Option<&'static str>,
    /// Segurança baseada em virtualização em execução.
    pub vbs: Option<bool>,
    /// Integridade de memória (HVCI).
    pub hvci: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuBrief {
    pub id: String,
    pub name: String,
    pub integrated: bool,
    pub vram: u64,
    pub driver_version: Option<String>,
    pub driver_date_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Nic {
    pub name: String,
    pub description: String,
    pub mac: Option<String>,
    pub up: bool,
    /// Velocidade do enlace, em bits/s.
    pub link_bps: u64,
    pub kind: &'static str,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub total: u64,
    /// Soma dos módulos; maior que `total` porque inclui o reservado pelo hardware.
    pub installed: u64,
    pub kind: Option<&'static str>,
    pub configured: Option<u32>,
    pub channels: Option<u32>,
    pub timings: Vec<DimmTimings>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SystemInfo {
    pub os: Os,
    pub cpu: CpuInfo,
    pub smbios: Smbios,
    pub memory: Memory,
    pub gpus: Vec<GpuBrief>,
    pub monitors: Vec<display::Monitor>,
    pub disks: Vec<PhysicalDisk>,
    pub volumes: Vec<Volume>,
    pub nics: Vec<Nic>,
}

/// Dados que não mudam enquanto o Windows está ligado.
pub fn static_info() -> &'static (Smbios, CpuInfo) {
    static S: OnceLock<(Smbios, CpuInfo)> = OnceLock::new();
    S.get_or_init(|| (smbios::read(), cpuinfo::read()))
}

pub fn info(ctx: &Arc<Ctx>, _: ()) -> Res<SystemInfo> {
    let (sm, cpu) = static_info().clone();
    let gpus = ctx.hub.gpus.lock().adapters.iter().map(gpu_brief).collect();
    let timings = ctx.hub.sidecar.lock().timings();
    Ok(SystemInfo {
        os: os_info(&ctx.wmi),
        memory: memory(&sm, ctx.hub.latest().ram.total as u64, timings),
        smbios: sm,
        cpu,
        gpus,
        monitors: display::monitors(),
        disks: storage::physical_disks(),
        volumes: storage::volumes(),
        nics: nics(),
    })
}

pub fn gpu_brief(a: &Adapter) -> GpuBrief {
    let dev = a.instance_id.as_deref().and_then(devices::describe);
    GpuBrief {
        id: a.id.clone(),
        name: a.name.clone(),
        integrated: a.integrated,
        vram: a.dedicated_bytes,
        driver_version: dev.as_ref().and_then(|d| d.driver_version.clone()),
        driver_date_ms: dev.and_then(|d| d.driver_date_ms),
    }
}

fn memory(sm: &Smbios, total: u64, timings: Vec<DimmTimings>) -> Memory {
    let sticks: Vec<_> = sm.memory.iter().filter(|m| m.size.is_some()).collect();
    let mut ch: Vec<char> = sticks.iter().filter_map(|m| m.channel).collect();
    ch.sort_unstable();
    ch.dedup();
    Memory {
        total,
        installed: sticks.iter().filter_map(|m| m.size).sum(),
        kind: sticks.iter().find_map(|m| m.kind),
        configured: sticks.iter().filter_map(|m| m.configured.or(m.speed)).min(),
        // Só é informado quando todos os módulos têm o canal identificado pelo nome do slot.
        channels: (!sticks.is_empty() && sticks.iter().all(|m| m.channel.is_some())).then_some(ch.len() as u32),
        timings,
    }
}

const NT: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

pub fn os_info(wmi: &Wmi) -> Os {
    let s = |n: &str| reg::read_str(Hive::Hklm, NT, n);
    let build: u32 = s("CurrentBuildNumber").and_then(|b| b.parse().ok()).unwrap_or(0);
    let ubr = reg::read_u32(Hive::Hklm, NT, "UBR").unwrap_or(0);
    let env = |n: &str| std::env::var(n).unwrap_or_default();
    let (vbs, hvci) = device_guard(wmi);
    Os {
        name: os_name(&s("ProductName").unwrap_or_else(|| "Windows".into()), build),
        version: s("DisplayVersion").or_else(|| s("ReleaseId")),
        build: format!("{build}.{ubr}"),
        arch: if cfg!(target_arch = "x86_64") { "64 bits" } else { "ARM64" },
        hostname: env("COMPUTERNAME"),
        username: env("USERNAME"),
        install_ms: reg::read_u32(Hive::Hklm, NT, "InstallDate").map(|v| v as u64 * 1000),
        boot_ms: boot_time_ms(),
        uptime_ms: uptime_ms(),
        uefi: firmware_is_uefi(),
        secure_boot: reg::read_u32(
            Hive::Hklm,
            r"SYSTEM\CurrentControlSet\Control\SecureBoot\State",
            "UEFISecureBootEnabled",
        )
        .map(|v| v == 1),
        tpm: tpm_version(),
        vbs,
        hvci,
    }
}

/// O registro do Windows 11 ainda diz "Windows 10" em `ProductName`.
fn os_name(product: &str, build: u32) -> String {
    if build >= 22000 {
        product.replacen("Windows 10", "Windows 11", 1)
    } else {
        product.to_string()
    }
}

fn firmware_is_uefi() -> Option<bool> {
    use windows::Win32::System::SystemInformation::*;
    let mut t = FirmwareTypeUnknown;
    unsafe { GetFirmwareType(&mut t).ok()? };
    #[allow(non_upper_case_globals)]
    match t {
        FirmwareTypeUefi => Some(true),
        FirmwareTypeBios => Some(false),
        _ => None,
    }
}

fn tpm_version() -> Option<&'static str> {
    type Get = unsafe extern "system" fn(u32, *mut [u32; 4]) -> u32;
    unsafe {
        let lib = libloading::Library::new("tbs.dll").ok()?;
        let f: libloading::Symbol<Get> = lib.get(b"Tbsi_GetDeviceInfo\0").ok()?;
        let mut info = [1u32, 0, 0, 0];
        if f(16, &mut info) != 0 {
            return None;
        }
        match info[1] {
            1 => Some("1.2"),
            2 => Some("2.0"),
            _ => None,
        }
    }
}

fn device_guard(wmi: &Wmi) -> (Option<bool>, Option<bool>) {
    let q = "SELECT VirtualizationBasedSecurityStatus, SecurityServicesRunning FROM Win32_DeviceGuard";
    if let Ok(rows) = wmi.query(r"ROOT\Microsoft\Windows\DeviceGuard", q) {
        if let Some(r) = rows.first() {
            let vbs = r.get("VirtualizationBasedSecurityStatus").and_then(|v| v.as_i64()).map(|v| v == 2);
            let hvci = r
                .get("SecurityServicesRunning")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().any(|x| x.as_i64() == Some(2)));
            return (vbs, hvci);
        }
    }
    let k = r"SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity";
    (None, reg::read_u32(Hive::Hklm, k, "Enabled").map(|v| v == 1))
}

fn nics() -> Vec<Nic> {
    net::if_rows()
        .iter()
        .filter(|r| r.InterfaceAndOperStatusFlags._bitfield & 1 != 0)
        .map(|r| {
            let mac = &r.PhysicalAddress[..(r.PhysicalAddressLength as usize).min(6)];
            let speed = r.ReceiveLinkSpeed;
            Nic {
                name: from_wide(&r.Alias),
                description: from_wide(&r.Description),
                mac: (mac.len() == 6).then(|| mac.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")),
                up: r.OperStatus.0 == 1,
                link_bps: if speed == u64::MAX { 0 } else { speed },
                kind: match r.Type {
                    6 => "Cabo (Ethernet)",
                    71 => "Wi-Fi",
                    243 | 244 => "Rede móvel",
                    _ => "Outro",
                },
            }
        })
        .collect()
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PciDevice {
    pub instance_id: String,
    pub name: String,
    pub class: String,
    pub location: Option<String>,
    pub link: PcieLink,
    /// Largura negociada menor que a do próprio dispositivo.
    pub narrow: bool,
    /// Geração atual menor que a máxima; pode ser só economia de energia em repouso.
    pub slow: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Buses {
    pub pcie: Vec<PciDevice>,
    pub usb: Vec<usb::UsbDevice>,
}

pub fn buses(_: &Arc<Ctx>, _: ()) -> Res<Buses> {
    Ok(Buses { pcie: pcie_devices(), usb: usb::devices() })
}

pub fn pcie_devices() -> Vec<PciDevice> {
    let mut v: Vec<PciDevice> = devices::instance_ids(Some("PCI"), None, true)
        .into_iter()
        .filter_map(|id| {
            let dev = devices::locate(&id, false)?;
            let link = storage::pcie_link(dev)?;
            let d = devices::describe(&id)?;
            let location = devices::prop_str(dev, &DEVPKEY_Device_LocationInfo).map(|l| tidy_location(&l));
            // Funções secundárias (o áudio HDMI da GPU, por exemplo) usam o mesmo barramento da principal.
            let main = !location.as_deref().is_some_and(|l| l.contains('.') && !l.ends_with(".0"));
            Some(PciDevice {
                name: d.name,
                class: pci_class(&devices::prop_list(dev, &DEVPKEY_Device_CompatibleIds))
                    .map(String::from)
                    .unwrap_or_else(|| class_label(&d.class)),
                narrow: main && link.width < link.max_width,
                slow: main && link.gen < link.max_gen,
                location,
                link,
                instance_id: id,
            })
        })
        .collect();
    // Dispositivos antes das pontes e portas do chipset.
    v.sort_by_key(|d| (d.class == BRIDGE, d.name.to_lowercase()));
    v
}

const BRIDGE: &str = "Ponte ou porta PCIe";

/// Função do dispositivo pelo código de classe PCI ("PCI\\CC_0403"), que não depende do driver instalado.
fn pci_class(compatible: &[String]) -> Option<&'static str> {
    let code = compatible.iter().find_map(|c| {
        let i = c.find("CC_")?;
        u16::from_str_radix(c.get(i + 3..i + 7)?, 16).ok()
    })?;
    Some(match code {
        0x0604 | 0x0600 | 0x0601 | 0x0680 => BRIDGE,
        0x0401 | 0x0403 => "Áudio",
        _ => return None,
    })
}

fn class_label(c: &str) -> String {
    match c {
        "Display" => "Vídeo",
        "Net" => "Rede",
        "SCSIAdapter" | "HDC" => "Armazenamento",
        "MEDIA" | "HDAUDIO" => "Áudio",
        "USB" => "Controladora USB",
        "System" => "Sistema",
        "Bluetooth" => "Bluetooth",
        "SDHost" | "MTD" => "Leitor de cartões",
        "SecurityDevices" => "Segurança",
        other => other,
    }
    .into()
}

/// "PCI bus 1, device 0, function 0" ou a forma traduzida pelo Windows → "1:0.0".
fn tidy_location(l: &str) -> String {
    let n: Vec<&str> = l.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).collect();
    match n[..] {
        [b, d, f] => format!("{b}:{d}.{f}"),
        _ => l.to_string(),
    }
}

/// Valor bruto usado por módulos que precisam do modelo da placa-mãe.
pub fn board_name(s: &Smbios) -> String {
    let j = |a: &Option<String>, b: &Option<String>| {
        let v: Vec<&str> = [a, b].into_iter().filter_map(|x| x.as_deref()).collect();
        v.join(" ")
    };
    let b = j(&s.board_maker, &s.board_product);
    if b.is_empty() {
        j(&s.system_maker, &s.system_product)
    } else {
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::smbios::Dimm;

    #[test]
    fn nome_do_windows() {
        assert_eq!(os_name("Windows 10 Pro", 26100), "Windows 11 Pro");
        assert_eq!(os_name("Windows 10 Home", 19045), "Windows 10 Home");
    }

    #[test]
    fn classe_pci_pelo_codigo() {
        let ids = |s: &str| vec!["PCI\\VEN_10DE&DEV_228E".to_string(), format!("PCI\\VEN_10DE&{s}")];
        assert_eq!(pci_class(&ids("CC_040300")), Some("Áudio"));
        assert_eq!(pci_class(&ids("CC_0604")), Some(BRIDGE));
        assert_eq!(pci_class(&ids("CC_0300")), None);
        assert_eq!(pci_class(&[]), None);
    }

    #[test]
    fn localizacao_pci_em_qualquer_idioma() {
        assert_eq!(tidy_location("PCI bus 1, device 0, function 0"), "1:0.0");
        assert_eq!(tidy_location("Barramento PCI 3, dispositivo 0, função 1"), "3:0.1");
        assert_eq!(tidy_location("Porta interna"), "Porta interna");
    }

    #[test]
    fn canais_so_quando_todos_sao_conhecidos() {
        let d = |c| Dimm { size: Some(8 << 30), channel: c, configured: Some(3200), ..Default::default() };
        let mut s = Smbios { memory: vec![d(Some('A')), d(Some('B'))], ..Default::default() };
        assert_eq!(memory(&s, 16 << 30, vec![]).channels, Some(2));
        s.memory.push(d(None));
        let m = memory(&s, 16 << 30, vec![]);
        assert_eq!(m.channels, None);
        assert_eq!(m.installed, 24 << 30);
    }
}
