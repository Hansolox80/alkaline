//! Driver Center: what is installed, what has an error and, when the person asks, the newest version. alkaline doesn't
//! download or install drivers: it opens the official page or Windows Update.

pub mod links;
mod online;
mod problems;

use crate::core::providers::gpu::Vendor;
use crate::core::providers::nvml::public_version;
use crate::core::reg::{self, Hive};
use crate::core::sys::wua::{self, Offer};
use crate::core::sys::{devices, power};
use crate::core::win::now_ms;
use crate::core::worker::{Status as Job, Worker};
use crate::core::{cpuinfo, fmt, paths, smbios, Ctx, Res};
use crate::i18n::{msg, Key, Text};
use links::Link;
use online::Latest;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::Duration;
use windows::core::GUID;
use windows::Win32::Devices::Properties::*;

const DISPLAY: GUID = GUID::from_u128(0x4d36e968_e325_11ce_bfc1_08002be10318);

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    id: String,
    name: String,
    vendor: Vendor,
    /// Numbering that the maker publishes: "621.47", "26.12.1", "32.0.101.7095".
    version: Option<String>,
    date_ms: Option<u64>,
    /// Windows is using its own basic display driver.
    basic: bool,
    link: Link,
    latest: Option<Latest>,
    newer: Option<bool>,
    note: Option<Text>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    maker: Option<String>,
    model: Option<String>,
    notebook: bool,
    version: Option<String>,
    date: Option<String>,
    /// Only for makers that ask for the code on their support page.
    service_tag: Option<String>,
    links: Vec<Link>,
    latest: Option<Latest>,
    newer: Option<bool>,
    note: Option<Text>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    id: String,
    name: String,
    maker: Option<&'static str>,
    kind: Key,
    code: u32,
    what: Key,
    fix: Key,
    /// Created by a program, it isn't a part of the PC.
    software: bool,
    disabled: bool,
    hardware_id: String,
    link: Option<Link>,
}

/// A third-party driver package, which can serve several devices.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    name: String,
    kind: Key,
    provider: String,
    version: Option<String>,
    date_ms: Option<u64>,
    devices: usize,
    link: Option<Link>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    gpus: Vec<Gpu>,
    board: Board,
    problems: Vec<Problem>,
    packages: Vec<Package>,
    offers: Option<Vec<Offer>>,
    offers_error: Option<Text>,
    checked_at: Option<u64>,
}

/// Answer from a maker: the version or the reason why there isn't one.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Answer {
    latest: Option<Latest>,
    error: Option<Text>,
}

impl From<Res<Latest>> for Answer {
    fn from(r: Res<Latest>) -> Self {
        match r {
            Ok(l) => Self { latest: Some(l), error: None },
            Err(e) => Self { latest: None, error: Some(e.message) },
        }
    }
}

/// Last query to the internet, kept so that it stays visible offline.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Online {
    ts: Option<u64>,
    gpus: HashMap<String, Answer>,
    bios: Option<Answer>,
    offers: Option<Vec<Offer>>,
    offers_error: Option<Text>,
}

impl Online {
    /// What didn't answer now stays as it was in the last check, beside the reason. And if nobody answered, so does the day.
    fn over(mut self, before: Online) -> Self {
        let known = |a: &Answer| a.latest.is_some();
        if self.offers.is_none() && !self.gpus.values().any(known) && !self.bios.as_ref().is_some_and(known) {
            self.ts = before.ts;
        }
        for (id, answer) in &mut self.gpus {
            answer.latest = answer.latest.take().or_else(|| before.gpus.get(id)?.latest.clone());
        }
        if let Some(bios) = &mut self.bios {
            bios.latest = bios.latest.take().or(before.bios.and_then(|b| b.latest));
        }
        self.offers = self.offers.or(before.offers);
        self
    }
}

#[derive(Clone, Default, Serialize)]
pub struct Progress {
    step: Option<Text>,
    percent: u32,
}

static CHECK: LazyLock<Worker<Progress>> = LazyLock::new(Default::default);
const FILE: &str = "drivers.json";

fn board_info() -> &'static smbios::Smbios {
    static S: OnceLock<smbios::Smbios> = OnceLock::new();
    S.get_or_init(smbios::read)
}

/* ───────────── Local reading ───────────── */

pub fn info(ctx: &Arc<Ctx>, _: ()) -> Res<Info> {
    let seen: Online = paths::read_json(&ctx.paths.file(FILE)).unwrap_or_default();
    let (problems, packages) = scan();
    Ok(Info {
        gpus: gpus(&seen),
        board: board(&seen),
        problems,
        packages,
        offers: seen.offers,
        offers_error: seen.offers_error,
        checked_at: seen.ts,
    })
}

/// Cards with a newer version in the last query: `(name, installed, available)`.
pub fn outdated(ctx: &Ctx) -> Vec<(String, String, String)> {
    let seen: Online = paths::read_json(&ctx.paths.file(FILE)).unwrap_or_default();
    if seen.gpus.is_empty() {
        return vec![];
    }
    let old = gpus(&seen).into_iter().filter(|g| g.newer == Some(true));
    old.filter_map(|g| Some((g.name, g.version?, g.latest?.version))).collect()
}

/// Devices with errors, for the audit: `(name, created by a program)`. `None` when Windows doesn't list any device.
pub fn failing() -> Option<Vec<(String, bool)>> {
    let all = present();
    let some = !all.is_empty();
    let bad = all.into_iter().filter(|d| d.2 != 22 && !problems::harmless(d.2));
    some.then(|| bad.map(|(id, dev, _)| (name_of(dev), is_software(&id))).collect())
}

/// Devices created by programs (virtual microphone, virtual monitor) aren't parts of the PC.
fn is_software(id: &str) -> bool {
    id.starts_with("ROOT\\") || id.starts_with("SWD\\")
}

/// `(id, devnode, problem code)` of everything that is connected.
fn present() -> Vec<(String, u32, u32)> {
    let ids = devices::instance_ids(None, None, true).into_iter();
    ids.filter_map(|id| {
        let dev = devices::locate(&id, false)?;
        Some((id, dev, devices::status(dev)?.1))
    })
    .collect()
}

fn name_of(dev: u32) -> String {
    [&DEVPKEY_Device_FriendlyName, &DEVPKEY_Device_DeviceDesc, &DEVPKEY_Device_BusReportedDeviceDesc]
        .into_iter()
        .find_map(|k| devices::prop_str(dev, k))
        .unwrap_or_else(|| msg::device_unknown().to_string())
}

fn gpus(seen: &Online) -> Vec<Gpu> {
    let model = cpuinfo::read().model;
    let ids = devices::instance_ids(None, Some(&DISPLAY), true).into_iter();
    ids.filter(|id| id.starts_with("PCI\\"))
        .filter_map(|id| {
            let d = devices::describe(&id)?;
            let vendor = Vendor::from_id(devices::code(&id, "VEN_").unwrap_or(0));
            let basic = devices::locate(&id, false).and_then(devices::service).is_some_and(|s| s == "BasicDisplay");
            let version = match vendor {
                _ if basic => None,
                Vendor::Nvidia => d.driver_version.as_deref().and_then(public_version),
                Vendor::Amd => adrenalin(&id),
                _ => d.driver_version.clone(),
            };
            let link = match vendor {
                Vendor::Nvidia => links::link(msg::link_page("NVIDIA"), links::nvidia()),
                Vendor::Amd => links::link(msg::link_page("AMD"), links::AMD),
                Vendor::Intel => links::link(
                    msg::link_page("Intel"),
                    links::intel_graphics(&d.name, model).unwrap_or_else(links::intel),
                ),
                Vendor::Other => links::catalog(&short_id(&id)),
            };
            let answer = seen.gpus.get(&id).cloned().unwrap_or_default();
            let newer = answer.latest.as_ref().zip(version.as_ref()).map(|(l, v)| fmt::newer(&l.version, v));
            Some(Gpu {
                name: d.name,
                vendor,
                // The Windows version is still useful when AMD doesn't give the version of the package.
                version: version.or(d.driver_version.filter(|_| !basic)),
                date_ms: d.driver_date_ms,
                basic,
                link,
                newer: newer.or((basic && answer.latest.is_some()).then_some(true)),
                latest: answer.latest,
                note: answer.error,
                id,
            })
        })
        .collect()
}

/// Version of the Adrenalin package, which is the one that AMD publishes.
fn adrenalin(id: &str) -> Option<String> {
    let key = devices::driver_key(id)?;
    reg::read_str(Hive::Hklm, &key, "RadeonSoftwareVersion").filter(|v| v.split('.').count() == 3)
}

fn board(seen: &Online) -> Board {
    let s = board_info();
    let notebook = s.is_portable || power::status().has_battery;
    let (maker, model) = identity(s, notebook);
    let intel = cpuinfo::read().vendor == "GenuineIntel";
    let mut links: Vec<Link> = maker.as_deref().and_then(|m| links::maker(m, model.as_deref())).into_iter().collect();
    links.push(if intel {
        links::link(msg::link_chipset("Intel"), links::INTEL_CHIPSET)
    } else {
        links::link(msg::link_chipset("AMD"), links::AMD)
    });
    let answer = seen.bios.clone().unwrap_or_default();
    let newer = answer.latest.as_ref().zip(s.bios_version.as_ref()).and_then(|(l, v)| online::bios_newer(l, v));
    let dell = maker.as_deref().is_some_and(|m| ["Dell", "Alienware"].iter().any(|d| m.contains(d)));
    Board {
        service_tag: s.system_serial.clone().filter(|t| dell && t.len() == 7),
        maker,
        model,
        notebook,
        version: s.bios_version.clone(),
        date: s.bios_date.clone(),
        links,
        latest: answer.latest,
        newer,
        note: answer.error,
    }
}

/// On a custom-built PC the motherboard counts; on a laptop or branded PC, the model of the PC.
fn identity(s: &smbios::Smbios, notebook: bool) -> (Option<String>, Option<String>) {
    let known = |m: &Option<String>| m.as_deref().is_some_and(|m| links::maker(m, None).is_some());
    let branded = s.system_maker.as_deref().is_some_and(|m| {
        ["Dell", "Alienware", "HP", "Hewlett", "LENOVO", "Lenovo", "Acer"].iter().any(|b| m.contains(b))
    });
    if (notebook || branded) && known(&s.system_maker) || s.board_maker.is_none() {
        (s.system_maker.clone(), s.system_product.clone())
    } else {
        (s.board_maker.clone(), s.board_product.clone())
    }
}

fn scan() -> (Vec<Problem>, Vec<Package>) {
    let mut problems = vec![];
    let mut packages: BTreeMap<String, Package> = BTreeMap::new();
    for (id, dev, code) in present() {
        let class = devices::prop_str(dev, &DEVPKEY_Device_Class).unwrap_or_default();
        if !problems::harmless(code) {
            let (what, fix) = problems::explain(code);
            let hw =
                devices::prop_list(dev, &DEVPKEY_Device_HardwareIds).into_iter().next().unwrap_or_else(|| id.clone());
            let (short, software) = (short_id(&hw), is_software(&id));
            problems.push(Problem {
                name: name_of(dev),
                maker: devices::vendor(&hw).or_else(|| devices::vendor(&id)),
                kind: kind(&class),
                code,
                what,
                fix: if software { problems::SOFTWARE } else { fix },
                software,
                disabled: code == 22,
                link: (code != 22 && !software).then(|| links::catalog(&short)),
                hardware_id: short,
                id,
            });
            continue;
        }
        let hidden =
            ["SoftwareComponent", "SoftwareDevice", "Extension", "AudioEndpoint", "PrintQueue", "Display", "Volume"];
        let Some(inf) = devices::prop_str(dev, &DEVPKEY_Device_DriverInfPath) else { continue };
        let provider = devices::prop_str(dev, &DEVPKEY_Device_DriverProvider).unwrap_or_default();
        // The ones that come with Windows are updated together with it.
        if provider.is_empty() || provider == "Microsoft" || hidden.contains(&class.as_str()) {
            continue;
        }
        packages.entry(inf).and_modify(|p| p.devices += 1).or_insert_with(|| {
            let name = name_of(dev);
            Package {
                link: package_link(&class, &provider, &name),
                name,
                kind: kind(&class),
                version: devices::prop_str(dev, &DEVPKEY_Device_DriverVersion),
                date_ms: devices::prop_time_ms(dev, &DEVPKEY_Device_DriverDate),
                devices: 1,
                provider,
            }
        });
    }
    problems.sort_by(|a, b| (a.disabled, a.software, &a.name).cmp(&(b.disabled, b.software, &b.name)));
    let mut packages: Vec<Package> = packages.into_values().collect();
    packages.sort_by(|a, b| order(a.kind).cmp(&order(b.kind)).then_with(|| a.name.cmp(&b.name)));
    (problems, packages)
}

const KINDS: [(&str, Key); 22] = [
    ("Net", Key::kind_network),
    ("Bluetooth", Key::kind_bluetooth),
    ("MEDIA", Key::kind_audio),
    ("System", Key::kind_chipset),
    ("SCSIAdapter", Key::kind_storage),
    ("HDC", Key::kind_storage),
    ("DiskDrive", Key::kind_storage),
    ("USB", Key::kind_usb),
    ("USBDevice", Key::kind_usb),
    ("Display", Key::kind_video),
    ("Monitor", Key::kind_monitor),
    ("Camera", Key::kind_camera),
    ("Image", Key::kind_camera),
    ("Biometric", Key::kind_biometric),
    ("Keyboard", Key::kind_input),
    ("Mouse", Key::kind_input),
    ("HIDClass", Key::kind_input),
    ("Ports", Key::kind_com),
    ("Firmware", Key::kind_firmware),
    ("SecurityDevices", Key::kind_security),
    ("Battery", Key::kind_battery),
    ("Sensor", Key::kind_sensors),
];

fn kind(class: &str) -> Key {
    KINDS.iter().find(|k| k.0.eq_ignore_ascii_case(class)).map_or(Key::kind_other, |k| k.1)
}

fn order(kind: Key) -> usize {
    KINDS.iter().position(|k| k.1 == kind).unwrap_or(KINDS.len())
}

fn package_link(class: &str, provider: &str, name: &str) -> Option<Link> {
    let n = name.to_lowercase();
    let intel = provider.contains("Intel");
    let to = |url| Some(links::link(msg::link_official(), url));
    match class {
        "Net" if intel && (n.contains("wi-fi") || n.contains("wireless")) => to(links::INTEL_WIFI),
        "Net"
            if provider.contains("Realtek")
                && !n.contains("wi-fi")
                && !n.contains("wireless")
                && !n.contains("wlan") =>
        {
            to(links::REALTEK_LAN)
        }
        "Bluetooth" if intel => to(links::INTEL_BLUETOOTH),
        "System" if intel => to(links::INTEL_CHIPSET),
        "System" if provider.contains("Advanced Micro") || provider == "AMD" => to(links::AMD),
        _ => None,
    }
}

/// "PCI\VEN_8086&DEV_A0F0&SUBSYS_…" becomes "PCI\VEN_8086&DEV_A0F0", which is how the catalog searches.
fn short_id(id: &str) -> String {
    let Some((bus, rest)) = id.split_once('\\') else { return id.to_string() };
    let device = rest.split('\\').next().unwrap_or(rest);
    let keep: Vec<&str> = device
        .split('&')
        .filter(|p| ["VEN_", "DEV_", "VID_", "PID_", "MI_"].iter().any(|k| p.starts_with(k)))
        .collect();
    if keep.is_empty() {
        format!("{bus}\\{device}")
    } else {
        format!("{bus}\\{}", keep.join("&"))
    }
}

/* ───────────── Internet query ───────────── */

pub fn check(ctx: &Arc<Ctx>, _: ()) -> Res<Job<Progress>> {
    let ctx = ctx.clone();
    CHECK.start("alkaline-drivers", Progress::default(), move |w| consult(&ctx, w))?;
    Ok(CHECK.status())
}

pub fn status(_: &Arc<Ctx>, _: ()) -> Res<Job<Progress>> {
    Ok(CHECK.status())
}

pub fn stop(_: &Arc<Ctx>, _: ()) -> Res<()> {
    CHECK.stop();
    Ok(())
}

fn consult(ctx: &Ctx, w: &Worker<Progress>) {
    let step = |text: Text, percent| w.update(|p| *p = Progress { step: Some(text), percent });
    let file = ctx.paths.file(FILE);
    let mut out = Online::default();
    let local = board(&out);
    let model = cpuinfo::read().model;
    let win11 = reg::read_str(Hive::Hklm, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber")
        .and_then(|b| b.parse::<u32>().ok())
        .is_none_or(|b| b >= 22_000);

    let list = gpus(&out);
    for (i, g) in list.iter().enumerate() {
        if w.cancelled() {
            return;
        }
        let site = match g.vendor {
            Vendor::Nvidia => "NVIDIA",
            Vendor::Amd => "AMD",
            Vendor::Intel => "Intel",
            Vendor::Other => continue,
        };
        step(msg::drivers_asking(site), 5 + (30 * i / list.len()) as u32);
        let answer = match g.vendor {
            Vendor::Nvidia => online::nvidia(&g.name, local.notebook, win11).into(),
            Vendor::Amd if online::amd_retired(&g.name) => {
                Answer { error: Some(msg::drivers_amd_retired()), latest: None }
            }
            Vendor::Amd => online::amd(devices::code(&g.id, "DEV_").unwrap_or(0)).into(),
            // Intel's website refuses queries from programs.
            _ => Answer {
                error: Some(match links::intel_graphics(&g.name, model) {
                    Some(_) => msg::drivers_intel_browser(),
                    None => msg::drivers_intel_retired(),
                }),
                latest: None,
            },
        };
        out.gpus.insert(g.id.clone(), answer);
    }

    if let (false, Some(maker), Some(product)) = (w.cancelled(), &local.maker, &local.model) {
        if maker.to_lowercase().contains("asus") {
            step(msg::drivers_asking("ASUS"), 40);
            out.bios = Some(online::asus(&links::asus_model(product)).into());
        }
    }

    step(msg::drivers_windows_update(), 50);
    // The Windows search can't be interrupted: if the person cancels, it ends by itself and the result is ignored.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(wua::driver_offers()));
    let started = std::time::Instant::now();
    loop {
        if w.cancelled() {
            return;
        }
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(Ok(l)) => {
                out.offers =
                    Some(l.into_iter().map(|o| Offer { kind: kind(&o.kind.to_string()).into(), ..o }).collect())
            }
            Ok(Err(e)) => out.offers_error = Some(e.message),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if started.elapsed() < Duration::from_secs(180) => {
                // Windows reports no progress: the bar only shows that time goes by, without reaching the end.
                let t = started.elapsed().as_secs_f64();
                w.update(|p| p.percent = 50 + (45.0 * (1.0 - (-t / 30.0).exp())) as u32);
                continue;
            }
            Err(_) => out.offers_error = Some(msg::drivers_update_timeout()),
        }
        break;
    }
    out.ts = Some(now_ms());
    let _ = paths::write_json(&file, &out.over(paths::read_json(&file).unwrap_or_default()));
    step(msg::drivers_ready(), 100);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_codes_for_the_catalog() {
        assert_eq!(short_id(r"PCI\VEN_8086&DEV_A0F0&SUBSYS_00748086&REV_20"), r"PCI\VEN_8086&DEV_A0F0");
        assert_eq!(short_id(r"USB\VID_0BDA&PID_8153&MI_00\6&1A&0&0000"), r"USB\VID_0BDA&PID_8153&MI_00");
        assert_eq!(short_id(r"ACPI\INT34BB\1"), r"ACPI\INT34BB");
        // Without a bus, it's the code of the device all the same, and a person can copy it.
        assert_eq!(short_id("*PNP0501"), "*PNP0501");
        assert_eq!(devices::vendor(r"PCI\VEN_10EC&DEV_8168"), Some("Realtek"));
        assert_eq!(devices::vendor(r"USBSTOR\DISK&VEN_DEAD"), None);
    }

    #[test]
    fn motherboard_or_branded_pc() {
        let s = |sm: &str, sp: &str, bm: &str, bp: &str| smbios::Smbios {
            system_maker: Some(sm.into()),
            system_product: Some(sp.into()),
            board_maker: Some(bm.into()),
            board_product: Some(bp.into()),
            ..Default::default()
        };
        let custom = s("System manufacturer", "System Product Name", "ASUSTeK COMPUTER INC.", "TUF GAMING B550-PLUS");
        assert_eq!(identity(&custom, false).1.as_deref(), Some("TUF GAMING B550-PLUS"));
        let note = s("Alienware", "Alienware m15 R6", "Alienware", "0F7T5F");
        assert_eq!(identity(&note, true).1.as_deref(), Some("Alienware m15 R6"));
        let clevo = s("Avell High Performance", "Avell A52", "Avell High Performance", "A52");
        assert_eq!(identity(&clevo, true).0.as_deref(), Some("Avell High Performance"));
    }

    #[test]
    fn links_by_package() {
        let l = |c: &str, p: &str, n: &str| package_link(c, p, n).map(|l| l.url);
        assert_eq!(l("Net", "Intel", "Intel(R) Wi-Fi 6 AX201 160MHz").as_deref(), Some(links::INTEL_WIFI));
        assert_eq!(l("Net", "Realtek", "Realtek PCIe GbE Family Controller").as_deref(), Some(links::REALTEK_LAN));
        assert_eq!(l("Net", "Realtek", "Realtek 8852BE Wireless LAN WiFi 6"), None);
        assert_eq!(l("MEDIA", "Realtek", "Realtek(R) Audio"), None);
    }

    #[test]
    fn the_local_reading_does_not_depend_on_the_internet() {
        let ctx = Ctx::new(paths::Paths::at(paths::temp_dir("drivers")));
        let i = info(&ctx, ()).unwrap();
        assert!(i.checked_at.is_none() && i.offers.is_none());
        assert!(i.gpus.iter().all(|g| g.latest.is_none()));
    }

    #[test]
    fn a_check_without_internet_keeps_what_was_known() {
        let latest = |v: &str| Latest { version: v.into(), ..Default::default() };
        let answered = |v: &str| Answer::from(Ok(latest(v)));
        let failed = || Answer { latest: None, error: Some(msg::http_offline()) };
        let card = |a: Answer| HashMap::from([("card".to_string(), a)]);
        let before = Online {
            ts: Some(1000),
            gpus: card(answered("591.44")),
            bios: Some(answered("1.24.0")),
            offers: Some(vec![]),
            offers_error: None,
        };
        let offline = Online {
            ts: Some(9000),
            gpus: card(failed()),
            bios: Some(failed()),
            offers: None,
            offers_error: Some(msg::http_offline()),
        };
        // The versions and the day are the ones of the last answer, beside the reason why there isn't a newer one.
        let now = offline.clone().over(before.clone());
        assert_eq!(now.ts, Some(1000));
        assert_eq!(now.gpus["card"].latest, Some(latest("591.44")));
        assert_eq!(now.gpus["card"].error, Some(msg::http_offline()));
        assert_eq!(now.bios.unwrap().latest, Some(latest("1.24.0")));
        assert!(now.offers.is_some() && now.offers_error.is_some());
        // Somebody answered, so this check counts.
        let half = Online { gpus: card(answered("596.02")), ..offline.clone() }.over(before);
        assert_eq!((half.ts, half.gpus["card"].latest.clone()), (Some(9000), Some(latest("596.02"))));
        // The first check has nothing to keep.
        assert_eq!(offline.over(Online::default()).ts, None);
    }
}
