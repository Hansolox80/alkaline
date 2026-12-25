//! Whole system: Windows, motherboard, CPU, RAM, GPUs, monitors, network and buses.

mod usb;

use crate::core::cpuinfo::{self, CpuInfo};
use crate::core::providers::sidecar::DimmTimings;
use crate::core::providers::{gpu::Adapter, net};
use crate::core::reg::{self, Hive};
use crate::core::smbios::{self, RamMode, Smbios};
use crate::core::sys::storage::{self, PcieLink, PhysicalDisk, Volume};
use crate::core::sys::{devices, display, firmware, power};
use crate::core::win::{boot_time_ms, from_wide, system_dll, uptime_ms};
use crate::core::wmi::Wmi;
use crate::core::{Ctx, Res};
use crate::i18n::{msg, Key, Text};
use serde::Serialize;
use std::sync::{Arc, OnceLock};
use windows::Win32::Devices::Properties::*;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Os {
    pub name: String,
    pub version: Option<String>,
    pub build: String,
    pub arch: Text,
    pub hostname: String,
    pub username: String,
    pub install_ms: Option<u64>,
    pub boot_ms: u64,
    pub uptime_ms: u64,
    pub uefi: Option<bool>,
    pub secure_boot: Option<bool>,
    pub tpm: Option<&'static str>,
    /// Virtualization-based security running.
    pub vbs: Option<bool>,
    /// Memory integrity (HVCI).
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
    /// Link speed, in bits/s.
    pub link_bps: u64,
    pub kind: Key,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub total: u64,
    /// Sum of the modules; larger than `total` because it includes what the hardware reserves.
    pub installed: u64,
    pub kind: Option<&'static str>,
    pub configured: Option<u32>,
    pub channels: Option<u32>,
    pub mode: Option<RamMode>,
    /// From the SPD of each module: the standard timings, which are the ones in use only at the standard speed.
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

/// Data that doesn't change while Windows is on.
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
    Memory {
        total,
        installed: sticks.iter().filter_map(|m| m.size).sum(),
        kind: sticks.iter().find_map(|m| m.kind),
        configured: sticks.iter().filter_map(|m| m.configured.or(m.speed)).min(),
        channels: sm.ram_channels(),
        mode: sm.ram_mode(),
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
        arch: if cfg!(target_arch = "x86_64") { msg::arch_64() } else { Text::plain("ARM64") },
        hostname: env("COMPUTERNAME"),
        username: env("USERNAME"),
        install_ms: reg::read_u32(Hive::Hklm, NT, "InstallDate").map(|v| v as u64 * 1000),
        boot_ms: boot_time_ms(),
        uptime_ms: uptime_ms(),
        uefi: firmware::is_uefi(),
        secure_boot: firmware::secure_boot(),
        tpm: tpm_version(),
        vbs,
        hvci,
    }
}

/// The registry of Windows 11 still says "Windows 10" in `ProductName`.
fn os_name(product: &str, build: u32) -> String {
    if build >= 22000 {
        product.replacen("Windows 10", "Windows 11", 1)
    } else {
        product.to_string()
    }
}

impl Os {
    /// Such as "Windows 11 Pro 25H2 (26200.1)".
    pub fn label(&self) -> String {
        os_label(&self.name, self.version.as_deref(), &self.build)
    }
}

fn os_label(name: &str, version: Option<&str>, build: &str) -> String {
    match version.filter(|v| !v.is_empty()) {
        Some(v) => format!("{name} {v} ({build})"),
        None => format!("{name} ({build})"),
    }
}

fn tpm_version() -> Option<&'static str> {
    type Get = unsafe extern "system" fn(u32, *mut [u32; 4]) -> u32;
    unsafe {
        let lib = system_dll("tbs.dll")?;
        let f: libloading::os::windows::Symbol<Get> = lib.get(b"Tbsi_GetDeviceInfo\0").ok()?;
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
                    6 => Key::link_cable,
                    71 => Key::link_wifi,
                    243 | 244 => Key::link_mobile,
                    _ => Key::other,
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
    pub class: Text,
    pub location: Option<String>,
    pub link: PcieLink,
    pub state: LinkState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkState {
    Max,
    /// Current generation lower than the maximum; may be just power saving at idle.
    Saving,
    /// Fewer lanes than the device supports: worth checking the slot.
    Narrow,
    /// Fewer lanes on the graphics card of a laptop: that is how the manufacturer wired it.
    Laptop,
    /// Another function of the same device, such as the HDMI audio of the GPU: there is only one link.
    Shared,
    /// A port or bridge: the width comes from what is connected to it.
    Port,
}

impl LinkState {
    fn of(l: &PcieLink, bridge: bool, gpu: bool, shared: bool, notebook: bool) -> Self {
        let narrow = l.width < l.max_width;
        match () {
            _ if shared => Self::Shared,
            _ if bridge && narrow => Self::Port,
            _ if narrow && gpu && notebook => Self::Laptop,
            _ if narrow => Self::Narrow,
            _ if l.gen < l.max_gen => Self::Saving,
            _ => Self::Max,
        }
    }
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
    let notebook = static_info().0.is_portable || power::status().has_battery;
    let mut gpus = vec![];
    let mut v: Vec<PciDevice> = devices::instance_ids(Some("PCI"), None, true)
        .into_iter()
        .filter_map(|id| {
            let dev = devices::locate(&id, false)?;
            let link = storage::pcie_link(dev)?;
            let d = devices::describe(&id)?;
            let location = devices::prop_str(dev, &DEVPKEY_Device_LocationInfo).map(|l| tidy_location(&l));
            if d.class == "Display" {
                gpus.push(id.clone());
            }
            Some(PciDevice {
                name: d.name,
                class: pci_class(&devices::prop_list(dev, &DEVPKEY_Device_CompatibleIds))
                    .map(Text::from)
                    .unwrap_or_else(|| class_label(&d.class)),
                state: LinkState::Max,
                location,
                link,
                instance_id: id,
            })
        })
        .collect();
    let mains: Vec<String> = v
        .iter()
        .filter(|d| !d.class.is(BRIDGE))
        .filter_map(|d| Some(slot(d.location.as_deref()?, true)?.into()))
        .collect();
    for d in &mut v {
        let bridge = d.class.is(BRIDGE);
        let other = d.location.as_deref().and_then(|l| slot(l, false));
        let shared = !bridge && other.is_some_and(|s| mains.iter().any(|m| m == s));
        d.state = LinkState::of(&d.link, bridge, gpus.contains(&d.instance_id), shared, notebook);
    }
    // Devices before the bridges and ports of the chipset.
    v.sort_by_key(|d| (d.class.is(BRIDGE), d.name.to_lowercase()));
    v
}

const BRIDGE: Key = Key::class_bridge;

/// "1:0.1" -> "1:0", either for the main function (0) or for the others.
fn slot(location: &str, main: bool) -> Option<&str> {
    let (slot, function) = location.rsplit_once('.')?;
    ((function == "0") == main).then_some(slot)
}

/// Function of the device from the PCI class code ("PCI\\CC_0403"), which doesn't depend on the installed driver.
fn pci_class(compatible: &[String]) -> Option<Key> {
    let code = compatible.iter().find_map(|c| {
        let i = c.find("CC_")?;
        u16::from_str_radix(c.get(i + 3..i + 7)?, 16).ok()
    })?;
    Some(match code {
        0x0604 | 0x0600 | 0x0601 | 0x0680 => BRIDGE,
        0x0401 | 0x0403 => Key::class_audio,
        _ => return None,
    })
}

fn class_label(c: &str) -> Text {
    let key = match c {
        "Display" => Key::class_video,
        "Net" => Key::class_network,
        "SCSIAdapter" | "HDC" => Key::class_storage,
        "MEDIA" | "HDAUDIO" => Key::class_audio,
        "USB" => Key::class_usb,
        "System" => Key::class_system,
        "Bluetooth" => Key::kind_bluetooth,
        "SDHost" | "MTD" => Key::class_cards,
        "SecurityDevices" => Key::class_security,
        other => return Text::plain(other),
    };
    key.into()
}

/// "PCI bus 1, device 0, function 0" or the form translated by Windows → "1:0.0".
fn tidy_location(l: &str) -> String {
    let n: Vec<&str> = l.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).collect();
    match n[..] {
        [b, d, f] => format!("{b}:{d}.{f}"),
        _ => l.to_string(),
    }
}

/// Raw value used by modules that need the model of the motherboard.
pub fn board_name(s: &Smbios) -> String {
    let board = smbios::full_name(&s.board_maker, &s.board_product);
    board.or_else(|| smbios::full_name(&s.system_maker, &s.system_product)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::smbios::Dimm;

    #[test]
    fn windows_name() {
        assert_eq!(os_name("Windows 10 Pro", 26100), "Windows 11 Pro");
        assert_eq!(os_name("Windows 10 Home", 19045), "Windows 10 Home");
    }

    #[test]
    fn windows_label_without_a_version_has_no_gap() {
        assert_eq!(os_label("Windows 10 Pro", Some("22H2"), "19045.1"), "Windows 10 Pro 22H2 (19045.1)");
        assert_eq!(os_label("Windows 10 Pro", Some(""), "19045.1"), "Windows 10 Pro (19045.1)");
        assert_eq!(os_label("Windows 10 Pro", None, "10240.0"), "Windows 10 Pro (10240.0)");
    }

    #[test]
    fn pci_class_from_the_code() {
        let ids = |s: &str| vec!["PCI\\VEN_10DE&DEV_228E".to_string(), format!("PCI\\VEN_10DE&{s}")];
        assert_eq!(pci_class(&ids("CC_040300")), Some(Key::class_audio));
        assert_eq!(pci_class(&ids("CC_0604")), Some(BRIDGE));
        assert_eq!(pci_class(&ids("CC_0300")), None);
        assert_eq!(pci_class(&[]), None);
    }

    #[test]
    fn pci_location_in_any_language() {
        assert_eq!(tidy_location("PCI bus 1, device 0, function 0"), "1:0.0");
        assert_eq!(tidy_location("PCI-Bus 3, Gerät 0, Funktion 1"), "3:0.1");
        assert_eq!(tidy_location("Internal slot"), "Internal slot");
    }

    #[test]
    fn state_of_each_pcie_link() {
        let l = |gen, width| PcieLink { gen, width, max_gen: 4, max_width: 16 };
        let of = |l: PcieLink, bridge, gpu, notebook| LinkState::of(&l, bridge, gpu, false, notebook);
        assert_eq!(of(l(4, 16), false, true, false), LinkState::Max);
        assert_eq!(of(l(1, 16), false, true, false), LinkState::Saving);
        assert_eq!(of(l(4, 8), false, true, false), LinkState::Narrow);
        // The same answer as the audit: on a laptop nobody can move the card to another slot.
        assert_eq!(of(l(1, 8), false, true, true), LinkState::Laptop);
        assert_eq!(of(l(4, 8), false, false, true), LinkState::Narrow);
        assert_eq!(of(l(4, 8), true, false, false), LinkState::Port);
        assert_eq!(LinkState::of(&l(4, 8), false, false, true, true), LinkState::Shared);
        assert_eq!((slot("1:0.0", true), slot("1:0.1", true)), (Some("1:0"), None));
        assert_eq!((slot("1:0.1", false), slot("1:0.0", false)), (Some("1:0"), None));
        assert_eq!(slot("Internal slot", false), None);
    }

    #[test]
    fn channels_only_when_all_are_known() {
        let d = |c| Dimm { size: Some(8 << 30), channel: c, configured: Some(3200), ..Default::default() };
        let mut s = Smbios { memory: vec![d(Some((0, 'A'))), d(Some((0, 'B')))], ..Default::default() };
        assert_eq!(memory(&s, 16 << 30, vec![]).channels, Some(2));
        s.memory.push(d(None));
        let m = memory(&s, 16 << 30, vec![]);
        assert_eq!(m.channels, None);
        assert_eq!(m.installed, 24 << 30);
    }
}
