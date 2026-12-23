//! Dispositivos USB e portas COM que já não estão conectados, e números COM que ficaram presos.

mod comdb;

use crate::core::reg::{self, Hive, RegValue};
use crate::core::rollback::Change;
use crate::core::sys::devices;
use crate::core::worker::{Status, Worker};
use crate::core::{ApiError, Ctx, Res};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock};

const MODULE: &str = "usbcom";

/// Um aparelho. O Windows cria várias entradas para cada um (teclado, mouse, volume...).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    id: String,
    name: String,
    /// `serial`, `storage`, `audio`, `camera`, `input`, `phone`, `network`, `printer` ou `other`
    kind: &'static str,
    manufacturer: Option<String>,
    present: bool,
    /// Pareado por Bluetooth: remover pode exigir parear de novo.
    bluetooth: bool,
    /// Última conexão, em ms desde 1970.
    last_seen: Option<u64>,
    /// Números COM que o aparelho ocupa.
    ports: Vec<u32>,
    parts: Vec<Part>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    instance_id: String,
    name: String,
    class: String,
    present: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Port {
    number: u32,
    /// `used` (aparelho conectado), `absent` (aparelho desconectado) ou `stuck` (ninguém usa)
    state: &'static str,
    device: Option<String>,
}

#[derive(Serialize)]
pub struct List {
    groups: Vec<Group>,
    ports: Vec<Port>,
    /// Remoções que ainda podem ser desfeitas.
    undo: usize,
}

/// Barramentos em que os aparelhos entram e saem.
const BUSES: &[&str] = &["USB", "USBSTOR", "FTDIBUS"];

pub fn list(ctx: &Arc<Ctx>, _: ()) -> Res<List> {
    let groups = groups();
    Ok(List { ports: ports(&groups), groups, undo: ctx.rollback.active_of(MODULE).len() })
}

fn groups() -> Vec<Group> {
    let mut by: HashMap<String, Vec<(devices::Device, Option<String>)>> = HashMap::new();
    for id in devices::instance_ids(None, None, false) {
        let Some(dev) = devices::locate(&id, false).or_else(|| devices::locate(&id, true)) else { continue };
        let Some(d) = devices::describe(&id) else { continue };
        let key = devices::container(dev).map_or_else(|| origin(&id), |g| format!("{g:?}"));
        by.entry(key).or_default().push((d, devices::bus_name(dev)));
    }
    let mut out: Vec<Group> = by.into_iter().filter_map(|(id, parts)| group(id, parts)).collect();
    out.sort_by(|a, b| a.present.cmp(&b.present).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

/// Peças internas do PC (webcam, luzes do teclado) não têm um código de aparelho próprio: vale o dispositivo USB ligado
/// direto ao hub, de onde saem as funções dele.
fn origin(id: &str) -> String {
    let mut at = id.to_string();
    for _ in 0..8 {
        let dev = devices::locate(&at, false).or_else(|| devices::locate(&at, true));
        let Some(up) = dev.and_then(devices::parent_id) else { break };
        let hub = || {
            let d = devices::locate(&up, false).or_else(|| devices::locate(&up, true));
            d.and_then(devices::service).is_some_and(|s| s.to_uppercase().starts_with("USBHUB"))
        };
        if !(BUSES.contains(&bus(&up)) || bus(&up) == "HID") || up.starts_with(r"USB\ROOT_HUB") || hub() {
            break;
        }
        at = up;
    }
    // O Windows escreve o mesmo ID ora em maiúsculas, ora em minúsculas.
    at.to_uppercase()
}

fn bus(id: &str) -> &str {
    id.split('\\').next().unwrap_or_default()
}

fn group(id: String, mut parts: Vec<(devices::Device, Option<String>)>) -> Option<Group> {
    // Hubs e controladores são do próprio PC.
    let hub = |d: &devices::Device| {
        d.class == "USB" && (d.instance_id.starts_with(r"USB\ROOT_HUB") || d.name.contains("Hub"))
    };
    let serial = |d: &devices::Device| d.class == "Ports";
    let ours = parts.iter().any(|(d, _)| serial(d) || (BUSES.contains(&bus(&d.instance_id)) && !hub(d)));
    if !ours {
        return None;
    }
    // O que está mais fundo na árvore sai primeiro.
    parts.sort_by_key(|(d, _)| std::cmp::Reverse(depth(&d.instance_id)));
    let ports: Vec<u32> = parts.iter().filter_map(|(d, _)| devices::com_port(&d.instance_id)).collect();
    let bluetooth = parts.iter().any(|(d, _)| bus(&d.instance_id).starts_with("BTH"));
    Some(Group {
        name: name(&id, &parts),
        id,
        kind: kind(&parts),
        manufacturer: manufacturer(&parts),
        present: parts.iter().any(|(d, _)| d.present),
        bluetooth,
        last_seen: parts.iter().filter_map(|(d, _)| d.last_arrival_ms).max(),
        ports,
        parts: parts
            .into_iter()
            .map(|(d, _)| Part { instance_id: d.instance_id, name: d.name, class: d.class, present: d.present })
            .collect(),
    })
}

fn manufacturer(parts: &[(devices::Device, Option<String>)]) -> Option<String> {
    let by_code = parts.iter().find_map(|(d, _)| devices::vendor(&d.instance_id));
    by_code.map(String::from).or_else(|| {
        parts.iter().find_map(|(d, _)| {
            let m = d.manufacturer.as_deref()?.trim();
            // Drivers genéricos trazem o autor do driver, não o fabricante do aparelho.
            (!m.is_empty() && !m.starts_with('(') && m != "Microsoft" && !m.contains("WinUsb")).then(|| m.to_string())
        })
    })
}

/// Volumes e funções vêm depois do aparelho USB que os criou.
fn depth(id: &str) -> u8 {
    match bus(id) {
        "USB" if id.contains("&MI_") => 1,
        "USB" => 0,
        "USBSTOR" | "FTDIBUS" | "SCSI" | "HID" => 2,
        _ => 3,
    }
}

fn kind(parts: &[(devices::Device, Option<String>)]) -> &'static str {
    let has = |l: &[&str]| parts.iter().any(|(d, _)| l.contains(&d.class.as_str()));
    if has(&["Ports", "Modem"]) {
        "serial"
    } else if has(&["DiskDrive", "WPD", "Volume", "CDROM"]) {
        // Celulares só aparecem como dispositivo portátil, sem disco.
        if has(&["DiskDrive", "Volume", "CDROM"]) {
            "storage"
        } else {
            "phone"
        }
    } else if has(&["Camera", "Image"]) {
        "camera"
    } else if has(&["MEDIA", "AudioEndpoint"]) {
        "audio"
    } else if has(&["Printer", "PrintQueue", "USBPrint"]) {
        "printer"
    } else if has(&["Net", "Bluetooth"]) {
        "network"
    } else if has(&["Mouse", "Keyboard", "HIDClass", "XboxComposite", "XnaComposite"]) {
        "input"
    } else {
        "other"
    }
}

fn name(id: &str, parts: &[(devices::Device, Option<String>)]) -> String {
    let own = own_name(parts).map(|n| n.split_whitespace().collect::<Vec<_>>().join(" "));
    own.unwrap_or_else(|| {
        // Sem nome próprio: diz o que é. Peças internas são agrupadas pelo ID, e as externas por um código do Windows.
        let place = if id.contains('\\') { " interno" } else { "" };
        let has = |c: &str| parts.iter().any(|(d, _)| d.class == c);
        let usb = parts
            .iter()
            .map(|(d, _)| d.instance_id.as_str())
            .find_map(|i| Some(format!("{:04X}:{:04X}", devices::code(i, "VID_")?, devices::code(i, "PID_")?)));
        if has("Keyboard") {
            format!("Teclado{place}")
        } else if has("Mouse") {
            format!("Mouse{place}")
        } else {
            usb.map_or_else(|| "Aparelho sem nome".into(), |u| format!("Aparelho USB {u}"))
        }
    })
}

/// O nome que o fabricante gravou no aparelho diz mais que "Dispositivo de entrada USB".
fn own_name(parts: &[(devices::Device, Option<String>)]) -> Option<String> {
    let by_class = |l: &[&str]| parts.iter().find(|(d, _)| l.contains(&d.class.as_str())).map(|(d, _)| d.name.clone());
    // Por Bluetooth a porta se chama "Serial Padrão por link Bluetooth (COM4)"; o nome do fone fica em outra entrada.
    let paired = |d: &devices::Device| {
        let i = d.instance_id.as_str();
        i.starts_with(r"BTHENUM\DEV_") || i.starts_with(r"BTHLE\DEV_")
    };
    if let Some((d, _)) = parts.iter().find(|(d, _)| paired(d) && d.name.len() > 2) {
        let ports: Vec<String> =
            parts.iter().filter_map(|(p, _)| devices::com_port(&p.instance_id)).map(|n| format!("COM{n}")).collect();
        return Some(if ports.is_empty() { d.name.clone() } else { format!("{} ({})", d.name, ports.join(", ")) });
    }
    // "USB-SERIAL CH340 (COM3)" já traz o número da porta.
    if let Some(n) = by_class(&["Ports"]) {
        return Some(n);
    }
    let reported = parts
        .iter()
        .rev()
        .filter(|(d, _)| bus(&d.instance_id) == "USB")
        .find_map(|(_, b)| b.clone())
        .map(|b| b.trim().to_string())
        .filter(|b| b.len() > 2 && !is_generic(b));
    by_class(&["DiskDrive"])
        .map(|n| n.replace(" USB Device", ""))
        .or(reported)
        .or_else(|| by_class(&["WPD", "Camera", "Image", "MEDIA", "Printer", "Net", "AudioEndpoint"]))
        .or_else(|| {
            // Um nome vindo de driver genérico ("(Dispositivos padrão)") não identifica o aparelho.
            let own = |d: &devices::Device| d.manufacturer.as_deref().is_some_and(|m| !m.starts_with('('));
            parts.last().filter(|(d, _)| own(d) || d.problem != 0).map(|(d, _)| d.name.clone())
        })
}

fn is_generic(name: &str) -> bool {
    let n = name.to_lowercase();
    ["usb device", "composite device", "usb composite device", "usb input device", "usb receiver", "generic usb device"]
        .contains(&n.as_str())
}

fn ports(groups: &[Group]) -> Vec<Port> {
    let mut by: BTreeMap<u32, Port> = BTreeMap::new();
    for g in groups {
        for n in &g.ports {
            let state = if g.present { "used" } else { "absent" };
            let p = by.entry(*n).or_insert(Port { number: *n, state, device: Some(g.name.clone()) });
            // Dois aparelhos podem ter o mesmo número; vale o que está conectado.
            if g.present && p.state != "used" {
                *p = Port { number: *n, state, device: Some(g.name.clone()) };
            }
        }
    }
    let known = known_ports();
    for n in reserved() {
        let state = if known.contains(&n) { "used" } else { "stuck" };
        by.entry(n).or_insert(Port { number: n, state, device: None });
    }
    by.into_values().collect()
}

fn reserved() -> Vec<u32> {
    match reg::read(Hive::Hklm, comdb::KEY, comdb::VALUE) {
        Ok(Some(RegValue::Binary(b))) => comdb::numbers(&b),
        _ => vec![],
    }
}

/// Números usados por qualquer entrada do sistema, inclusive portas virtuais e modems fora dos barramentos USB.
fn known_ports() -> Vec<u32> {
    const ENUM: &str = r"SYSTEM\CurrentControlSet\Enum";
    let number = |s: &str| s.strip_prefix("COM").and_then(|n| n.parse().ok());
    let mut out: Vec<u32> = reg::values(Hive::Hklm, r"HARDWARE\DEVICEMAP\SERIALCOMM")
        .iter()
        .filter_map(|(_, v)| number(v.as_str()?))
        .collect();
    for b in reg::subkeys(Hive::Hklm, ENUM) {
        for d in reg::subkeys(Hive::Hklm, &format!(r"{ENUM}\{b}")) {
            for i in reg::subkeys(Hive::Hklm, &format!(r"{ENUM}\{b}\{d}")) {
                out.extend(devices::com_port(&format!(r"{b}\{d}\{i}")));
            }
        }
    }
    out
}

/* ───────────── Remover, liberar e desfazer ───────────── */

#[derive(Clone, Debug, Default, Serialize)]
pub struct Job {
    done: usize,
    total: usize,
    current: Option<String>,
    failed: Vec<String>,
}

static JOB: LazyLock<Worker<Job>> = LazyLock::new(Worker::default);

pub fn status(_: &Arc<Ctx>, _: ()) -> Res<Status<Job>> {
    Ok(JOB.status())
}

#[derive(Deserialize)]
pub struct RemoveArgs {
    ids: Vec<String>,
}

/// Remove aparelhos desconectados. Cada entrada é copiada para um arquivo antes, para poder voltar.
pub fn remove(ctx: &Arc<Ctx>, a: RemoveArgs) -> Res<Status<Job>> {
    ctx.require_admin("Remover dispositivos")?;
    let targets: Vec<Group> = groups().into_iter().filter(|g| !g.present && a.ids.contains(&g.id)).collect();
    if targets.is_empty() {
        return Err(ApiError::invalid("Nenhum dos escolhidos está desconectado. Atualize a lista."));
    }
    let ctx = ctx.clone();
    let total = targets.iter().map(|g| g.parts.len()).sum();
    JOB.start("usbcom", Job { total, ..Job::default() }, move |w| {
        let dir = ctx.paths.dir("dispositivos");
        let mut freed = vec![];
        for g in targets {
            w.update(|s| s.current = Some(g.name.clone()));
            let mut ok = true;
            for p in &g.parts {
                if w.cancelled() {
                    break;
                }
                let file = dir.join(format!("{}.hiv", safe(&p.instance_id)));
                let change = Change::Device { instance_id: p.instance_id.clone(), name: p.name.clone(), backup: file };
                if let Err(e) = ctx.rollback.apply(MODULE, &format!("{} removido", g.name), change) {
                    ok = false;
                    w.update(|s| s.failed.push(format!("{}: {}", p.name, e.message)));
                }
                w.update(|s| s.done += 1);
            }
            if ok && !w.cancelled() {
                freed.extend(g.ports);
            }
        }
        // O Windows costuma soltar o número junto com a porta; o que sobrou é liberado aqui.
        if let Err(e) = release(&ctx, &freed) {
            w.update(|s| s.failed.push(e.message));
        }
        w.update(|s| s.current = None);
    })?;
    Ok(JOB.status())
}

/// Nome de arquivo estável e único para o código do dispositivo.
fn safe(id: &str) -> String {
    let clean: String = id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).take(80).collect();
    let hash = id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("{clean}-{hash:016x}")
}

#[derive(Deserialize)]
pub struct FreeArgs {
    ports: Vec<u32>,
}

/// Libera números COM que nenhum dispositivo usa mais.
pub fn free(ctx: &Arc<Ctx>, a: FreeArgs) -> Res<List> {
    ctx.require_admin("Liberar números COM")?;
    let known = known_ports();
    if a.ports.iter().any(|p| known.contains(p)) {
        return Err(ApiError::invalid("Uma das portas voltou a ser usada. Atualize a lista."));
    }
    release(ctx, &a.ports)?;
    list(ctx, ())
}

fn release(ctx: &Ctx, ports: &[u32]) -> Res<()> {
    let Some(RegValue::Binary(b)) = reg::read(Hive::Hklm, comdb::KEY, comdb::VALUE)? else { return Ok(()) };
    let after = comdb::without(&b, ports);
    if after == b {
        return Ok(());
    }
    let mut l: Vec<u32> = ports.to_vec();
    l.sort_unstable();
    let names: Vec<String> = l.iter().map(|n| format!("COM{n}")).collect();
    let change = Change::registry(Hive::Hklm, comdb::KEY, comdb::VALUE, Some(RegValue::Binary(after)))?;
    ctx.rollback.apply(MODULE, &format!("{} liberada", names.join(", ")), change)?;
    Ok(())
}

/// Devolve tudo que foi removido ou liberado por aqui.
pub fn undo(ctx: &Arc<Ctx>, _: ()) -> Res<Status<Job>> {
    ctx.require_admin("Desfazer a remoção")?;
    let entries = ctx.rollback.active_of(MODULE);
    if entries.is_empty() {
        return Err(ApiError::invalid("Não há remoção para desfazer."));
    }
    let ctx = ctx.clone();
    JOB.start("usbcom", Job { total: entries.len(), ..Job::default() }, move |w| {
        for e in entries {
            if w.cancelled() {
                break;
            }
            w.update(|s| s.current = Some(e.title.clone()));
            if let Err(x) = ctx.rollback.revert(e.id) {
                w.update(|s| s.failed.push(format!("{}: {}", e.title, x.message)));
            }
            w.update(|s| s.done += 1);
        }
        w.update(|s| s.current = None);
    })?;
    Ok(JOB.status())
}

pub fn shutdown() {
    JOB.stop_and_wait(std::time::Duration::from_secs(5));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(id: &str, class: &str, name: &str, present: bool, bus: Option<&str>) -> (devices::Device, Option<String>) {
        (
            devices::Device {
                instance_id: id.into(),
                name: name.into(),
                class: class.into(),
                manufacturer: Some("(Dispositivos padrão)".into()),
                present,
                problem: 0,
                driver_version: None,
                driver_date_ms: None,
                last_arrival_ms: None,
            },
            bus.map(String::from),
        )
    }

    #[test]
    fn junta_as_partes_de_um_aparelho() {
        let g = group(
            "c1".into(),
            vec![
                dev(
                    r"USB\VID_0951&PID_1666\A1",
                    "USB",
                    "Dispositivo de armazenamento USB",
                    false,
                    Some("DataTraveler 3.0"),
                ),
                dev(
                    r"USBSTOR\DISK&VEN_KINGSTON\A1&0",
                    "DiskDrive",
                    "Kingston DataTraveler 3.0 USB Device",
                    false,
                    None,
                ),
                dev(r"STORAGE\VOLUME\X", "Volume", "Volume", false, None),
            ],
        )
        .unwrap();
        assert_eq!((g.name.as_str(), g.kind, g.present), ("Kingston DataTraveler 3.0", "storage", false));
        // Os filhos saem antes do aparelho.
        assert!(g.parts[0].instance_id.starts_with("STORAGE") && g.parts[2].instance_id.starts_with(r"USB\VID"));
        assert_eq!(g.manufacturer.as_deref(), Some("Kingston"));

        let mouse = vec![
            dev(r"USB\VID_1&PID_2\5&1", "USB", "Dispositivo composto USB", true, Some("Gaming Mouse G502")),
            dev(r"HID\VID_1&PID_2\7&1", "Mouse", "Mouse compatível com HID", true, None),
        ];
        let g = group("c2".into(), mouse).unwrap();
        assert_eq!((g.name.as_str(), g.kind, g.present), ("Gaming Mouse G502", "input", true));
        let inside = vec![
            dev(r"USB\VID_0D62&PID_3740\5&2A83CFE&0&8", "USB", "USB Composite Device", true, None),
            dev(r"USB\VID_0D62&PID_3740&MI_01\6&1", "HIDClass", "Dispositivo de Entrada USB", true, None),
            dev(r"HID\VID_0D62&PID_3740&MI_01&COL01\7&1", "Keyboard", "Dispositivo de teclado HID", true, None),
        ];
        let g = group(r"USB\VID_0D62&PID_3740\5&2A83CFE&0&8".into(), inside).unwrap();
        assert_eq!((g.name.as_str(), g.manufacturer.as_deref()), ("Teclado interno", Some("Darfon")));
        let plain = vec![dev(r"USB\VID_1D57&PID_FA60\5&1", "USB", "USB Composite Device", false, None)];
        assert_eq!(group("c6".into(), plain).unwrap().name, "Aparelho USB 1D57:FA60");
        let phone = vec![
            dev(r"BTHENUM\{00001101-0000}\7&1", "Ports", "Serial Padrão por link Bluetooth", true, None),
            dev(r"BTHENUM\DEV_001122334455\7&1", "Bluetooth", "Galaxy Buds2", true, None),
        ];
        let g = group("c5".into(), phone).unwrap();
        assert_eq!((g.name.as_str(), g.kind, g.bluetooth), ("Galaxy Buds2", "serial", true));
        assert!(group("c3".into(), vec![dev(r"USB\ROOT_HUB30\4&1", "USB", "Hub Raiz USB 3.0", true, None)]).is_none());
        assert!(group("c4".into(), vec![dev(r"PCI\VEN_8086\3&1", "Display", "GPU", true, None)]).is_none());
        assert_eq!(kind(&[dev(r"SWD\WPDBUSENUM\1", "WPD", "Galaxy", false, None)]), "phone");
    }

    #[test]
    fn nomes_de_arquivo_unicos() {
        assert_ne!(safe(r"USB\A&B"), safe(r"USB\A_B"));
        assert!(safe(r"USB\VID_1&PID_2\7&1").starts_with("USB_VID_1_PID_2_7_1-"));
    }

    #[test]
    fn mesma_porta_em_dois_aparelhos_fica_com_o_conectado() {
        let g = |present, name: &str| Group {
            id: name.into(),
            name: name.into(),
            kind: "serial",
            manufacturer: None,
            present,
            bluetooth: false,
            last_seen: None,
            ports: vec![3],
            parts: vec![],
        };
        let l = ports(&[g(false, "velho"), g(true, "novo")]);
        let p = l.iter().find(|p| p.number == 3).unwrap();
        assert_eq!((p.state, p.device.as_deref()), ("used", Some("novo")));
    }
}
