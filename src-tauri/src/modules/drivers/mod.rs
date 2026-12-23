//! Central de Drivers: o que está instalado, o que está com erro e, quando a pessoa pede, a versão mais nova.
//! O alkaline não baixa nem instala drivers: abre a página oficial ou o Windows Update.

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
use crate::core::{cpuinfo, paths, smbios, Ctx, Res};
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
    /// Numeração que o fabricante divulga: "621.47", "26.12.1", "32.0.101.7095".
    version: Option<String>,
    date_ms: Option<u64>,
    /// O Windows está usando o driver de vídeo básico dele.
    basic: bool,
    link: Link,
    latest: Option<Latest>,
    newer: Option<bool>,
    note: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    maker: Option<String>,
    model: Option<String>,
    notebook: bool,
    version: Option<String>,
    date: Option<String>,
    /// Só para fabricantes que pedem o código na página de suporte.
    service_tag: Option<String>,
    links: Vec<Link>,
    latest: Option<Latest>,
    newer: Option<bool>,
    note: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    id: String,
    name: String,
    maker: Option<&'static str>,
    kind: &'static str,
    code: u32,
    what: &'static str,
    fix: &'static str,
    /// Criado por um programa, não é uma peça do PC.
    software: bool,
    disabled: bool,
    hardware_id: Option<String>,
    link: Option<Link>,
}

/// Um pacote de driver de terceiros, que pode atender vários dispositivos.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    name: String,
    kind: &'static str,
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
    offers_error: Option<String>,
    checked_at: Option<u64>,
}

/// Resposta de um fabricante: a versão ou o motivo de não haver uma.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Answer {
    latest: Option<Latest>,
    error: Option<String>,
}

impl From<Res<Latest>> for Answer {
    fn from(r: Res<Latest>) -> Self {
        match r {
            Ok(l) => Self { latest: Some(l), error: None },
            Err(e) => Self { latest: None, error: Some(e.message) },
        }
    }
}

/// Última consulta à internet, guardada para continuar visível offline.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Online {
    ts: Option<u64>,
    gpus: HashMap<String, Answer>,
    bios: Option<Answer>,
    offers: Option<Vec<Offer>>,
    offers_error: Option<String>,
}

#[derive(Clone, Default, Serialize)]
pub struct Progress {
    step: Option<String>,
    percent: u32,
}

static CHECK: LazyLock<Worker<Progress>> = LazyLock::new(Default::default);
const FILE: &str = "drivers.json";

fn board_info() -> &'static smbios::Smbios {
    static S: OnceLock<smbios::Smbios> = OnceLock::new();
    S.get_or_init(smbios::read)
}

/* ───────────── Leitura local ───────────── */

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

/// Placas com versão mais nova na última consulta: `(nome, instalada, disponível)`.
pub fn outdated(ctx: &Ctx) -> Vec<(String, String, String)> {
    let seen: Online = paths::read_json(&ctx.paths.file(FILE)).unwrap_or_default();
    if seen.gpus.is_empty() {
        return vec![];
    }
    let old = gpus(&seen).into_iter().filter(|g| g.newer == Some(true));
    old.filter_map(|g| Some((g.name, g.version?, g.latest?.version))).collect()
}

/// Dispositivos com erro, para a auditoria: `(nome, criado por um programa)`.
pub fn failing() -> Vec<(String, bool)> {
    let bad = present().into_iter().filter(|d| d.2 != 22 && !problems::harmless(d.2));
    bad.map(|(id, dev, _)| (name_of(dev), is_software(&id))).collect()
}

/// Dispositivos criados por programas (microfone virtual, monitor virtual) não são peças do PC.
fn is_software(id: &str) -> bool {
    id.starts_with("ROOT\\") || id.starts_with("SWD\\")
}

/// `(id, devnode, código de problema)` de tudo que está conectado.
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
        .unwrap_or_else(|| "Dispositivo desconhecido".into())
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
                Vendor::Nvidia => links::link("Página da NVIDIA", links::NVIDIA),
                Vendor::Amd => links::link("Página da AMD", links::AMD),
                Vendor::Intel => {
                    links::link("Página da Intel", links::intel_graphics(&d.name, model).unwrap_or(links::INTEL))
                }
                Vendor::Other => links::catalog(short_id(&id).as_deref().unwrap_or(&id)),
            };
            let answer = seen.gpus.get(&id).cloned().unwrap_or_default();
            let newer =
                answer.latest.as_ref().zip(version.as_ref()).map(|(l, v)| online::parts(&l.version) > online::parts(v));
            Some(Gpu {
                name: d.name,
                vendor,
                // A versão do Windows continua útil quando a AMD não informa a do pacote.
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

/// Versão do pacote Adrenalin, que é a que a AMD divulga.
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
        links::link("Chipset da Intel", links::INTEL_CHIPSET)
    } else {
        links::link("Chipset da AMD", links::AMD)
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

/// Em PC montado vale a placa-mãe; em notebook e PC de marca, o modelo do PC.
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
                link: short.as_deref().filter(|_| code != 22 && !software).map(links::catalog),
                hardware_id: short,
                id,
            });
            continue;
        }
        let hidden =
            ["SoftwareComponent", "SoftwareDevice", "Extension", "AudioEndpoint", "PrintQueue", "Display", "Volume"];
        let Some(inf) = devices::prop_str(dev, &DEVPKEY_Device_DriverInfPath) else { continue };
        let provider = devices::prop_str(dev, &DEVPKEY_Device_DriverProvider).unwrap_or_default();
        // Os que vêm com o Windows são atualizados junto com ele.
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

const KINDS: [(&str, &str); 22] = [
    ("Net", "Rede"),
    ("Bluetooth", "Bluetooth"),
    ("MEDIA", "Áudio"),
    ("System", "Chipset e sistema"),
    ("SCSIAdapter", "Armazenamento"),
    ("HDC", "Armazenamento"),
    ("DiskDrive", "Armazenamento"),
    ("USB", "USB"),
    ("USBDevice", "USB"),
    ("Display", "Vídeo"),
    ("Monitor", "Monitor"),
    ("Camera", "Câmera"),
    ("Image", "Câmera"),
    ("Biometric", "Biometria"),
    ("Keyboard", "Teclado e mouse"),
    ("Mouse", "Teclado e mouse"),
    ("HIDClass", "Teclado e mouse"),
    ("Ports", "Porta COM"),
    ("Firmware", "Firmware"),
    ("SecurityDevices", "Segurança"),
    ("Battery", "Bateria"),
    ("Sensor", "Sensores"),
];

fn kind(class: &str) -> &'static str {
    KINDS.iter().find(|k| k.0.eq_ignore_ascii_case(class)).map_or("Outros", |k| k.1)
}

fn order(kind: &str) -> usize {
    KINDS.iter().position(|k| k.1 == kind).unwrap_or(KINDS.len())
}

fn package_link(class: &str, provider: &str, name: &str) -> Option<Link> {
    let n = name.to_lowercase();
    let intel = provider.contains("Intel");
    let to = |url| Some(links::link("Página oficial", url));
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

/// "PCI\VEN_8086&DEV_A0F0&SUBSYS_…" vira "PCI\VEN_8086&DEV_A0F0", que é como o catálogo procura.
fn short_id(id: &str) -> Option<String> {
    let (bus, rest) = id.split_once('\\')?;
    let device = rest.split('\\').next()?;
    let keep: Vec<&str> = device
        .split('&')
        .filter(|p| ["VEN_", "DEV_", "VID_", "PID_", "MI_"].iter().any(|k| p.starts_with(k)))
        .collect();
    Some(if keep.is_empty() { format!("{bus}\\{device}") } else { format!("{bus}\\{}", keep.join("&")) })
}

/* ───────────── Consulta à internet ───────────── */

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
    let step = |text: &str, percent| w.update(|p| *p = Progress { step: Some(text.into()), percent });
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
        step(&format!("Consultando a {site}"), 5 + (30 * i / list.len()) as u32);
        let answer = match g.vendor {
            Vendor::Nvidia => online::nvidia(&g.name, local.notebook, win11).into(),
            Vendor::Amd if online::amd_retired(&g.name) => Answer {
                error: Some("A AMD não lança mais versões para esta placa. A última foi a 22.6.1, de 2022.".into()),
                latest: None,
            },
            Vendor::Amd => online::amd().into(),
            // O site da Intel recusa consultas de programas.
            _ => Answer {
                error: Some(match links::intel_graphics(&g.name, model) {
                    Some(_) => "A Intel só mostra a versão atual no navegador. Abra a página e compare.".into(),
                    None => "A Intel não lança mais versões para este processador.".into(),
                }),
                latest: None,
            },
        };
        out.gpus.insert(g.id.clone(), answer);
    }

    if let (false, Some(maker), Some(product)) = (w.cancelled(), &local.maker, &local.model) {
        if maker.to_lowercase().contains("asus") {
            step("Consultando a ASUS", 40);
            out.bios = Some(online::asus(&links::asus_model(product)).into());
        }
    }

    step("Procurando drivers no Windows Update", 50);
    // A busca do Windows não pode ser interrompida: se a pessoa cancelar, ela termina sozinha e o resultado é ignorado.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(wua::driver_offers()));
    let started = std::time::Instant::now();
    loop {
        if w.cancelled() {
            return;
        }
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(Ok(l)) => out.offers = Some(l.into_iter().map(|o| Offer { kind: kind(&o.kind).into(), ..o }).collect()),
            Ok(Err(e)) => out.offers_error = Some(e.message),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if started.elapsed() < Duration::from_secs(180) => {
                // Sem progresso informado pelo Windows: a barra só mostra que o tempo passa, sem chegar ao fim.
                let t = started.elapsed().as_secs_f64();
                w.update(|p| p.percent = 50 + (45.0 * (1.0 - (-t / 30.0).exp())) as u32);
                continue;
            }
            Err(_) => out.offers_error = Some("O Windows Update não terminou a busca em 3 minutos.".into()),
        }
        break;
    }
    out.ts = Some(now_ms());
    let _ = paths::write_json(&file, &out);
    step("Pronto", 100);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codigos_curtos_para_o_catalogo() {
        assert_eq!(
            short_id(r"PCI\VEN_8086&DEV_A0F0&SUBSYS_00748086&REV_20").as_deref(),
            Some(r"PCI\VEN_8086&DEV_A0F0")
        );
        assert_eq!(
            short_id(r"USB\VID_0BDA&PID_8153&MI_00\6&1A&0&0000").as_deref(),
            Some(r"USB\VID_0BDA&PID_8153&MI_00")
        );
        assert_eq!(short_id(r"ACPI\INT34BB\1").as_deref(), Some(r"ACPI\INT34BB"));
        assert_eq!(devices::vendor(r"PCI\VEN_10EC&DEV_8168"), Some("Realtek"));
        assert_eq!(devices::vendor(r"USBSTOR\DISK&VEN_DEAD"), None);
    }

    #[test]
    fn placa_mae_ou_pc_de_marca() {
        let s = |sm: &str, sp: &str, bm: &str, bp: &str| smbios::Smbios {
            system_maker: Some(sm.into()),
            system_product: Some(sp.into()),
            board_maker: Some(bm.into()),
            board_product: Some(bp.into()),
            ..Default::default()
        };
        let montado = s("System manufacturer", "System Product Name", "ASUSTeK COMPUTER INC.", "TUF GAMING B550-PLUS");
        assert_eq!(identity(&montado, false).1.as_deref(), Some("TUF GAMING B550-PLUS"));
        let note = s("Alienware", "Alienware m15 R6", "Alienware", "0F7T5F");
        assert_eq!(identity(&note, true).1.as_deref(), Some("Alienware m15 R6"));
        let clevo = s("Avell High Performance", "Avell A52", "Avell High Performance", "A52");
        assert_eq!(identity(&clevo, true).0.as_deref(), Some("Avell High Performance"));
    }

    #[test]
    fn links_por_pacote() {
        let l = |c: &str, p: &str, n: &str| package_link(c, p, n).map(|l| l.url);
        assert_eq!(l("Net", "Intel", "Intel(R) Wi-Fi 6 AX201 160MHz").as_deref(), Some(links::INTEL_WIFI));
        assert_eq!(l("Net", "Realtek", "Realtek PCIe GbE Family Controller").as_deref(), Some(links::REALTEK_LAN));
        assert_eq!(l("Net", "Realtek", "Realtek 8852BE Wireless LAN WiFi 6"), None);
        assert_eq!(l("MEDIA", "Realtek", "Realtek(R) Audio"), None);
    }

    #[test]
    fn leitura_local_nao_depende_de_internet() {
        let ctx = Ctx::new(paths::Paths::at(paths::temp_dir("drivers")));
        let i = info(&ctx, ()).unwrap();
        assert!(i.checked_at.is_none() && i.offers.is_none());
        assert!(i.gpus.iter().all(|g| g.latest.is_none()));
    }
}
