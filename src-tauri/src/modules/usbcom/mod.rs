//! USB devices and COM ports that are no longer connected, and COM numbers that got stuck.

mod comdb;

use crate::core::reg::{self, Hive, RegValue};
use crate::core::rollback::Change;
use crate::core::sys::devices;
use crate::core::worker::{Status, Worker};
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, LazyLock};

const MODULE: &str = "usbcom";

/// A device. Windows creates several entries for each one (keyboard, mouse, volume...).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    id: String,
    name: Text,
    /// What tells it from another one with the same name. `null` = there is no other.
    apart: Option<Text>,
    /// `serial`, `storage`, `audio`, `camera`, `input`, `phone`, `network`, `printer` or `other`
    kind: &'static str,
    manufacturer: Option<String>,
    present: bool,
    /// Paired over Bluetooth: removing it may require pairing again.
    bluetooth: bool,
    /// Last connection, in ms since 1970.
    last_seen: Option<u64>,
    /// COM numbers that the device takes up.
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
    /// `used` (device connected), `absent` (device disconnected) or `stuck` (nobody uses it)
    state: &'static str,
    device: Option<Text>,
}

#[derive(Serialize)]
pub struct List {
    groups: Vec<Group>,
    ports: Vec<Port>,
    /// Removals that can still be undone.
    undo: usize,
}

/// Buses where devices come and go.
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
    set_apart(&mut out, devices::location);
    out.sort_by_cached_key(|g| (g.present, g.name.to_string().to_lowercase()));
    out
}

/// Two devices of the same model, or the same one in two ports: Windows keeps an entry for each port where it saw a device
/// without a serial number.
fn set_apart(groups: &mut [Group], location: impl Fn(&str) -> Option<String>) {
    let mut times: HashMap<String, usize> = HashMap::new();
    for g in groups.iter() {
        *times.entry(g.name.to_string()).or_default() += 1;
    }
    for g in groups.iter_mut().filter(|g| times[&g.name.to_string()] > 1) {
        let mut ids = g.parts.iter().rev().map(|p| p.instance_id.as_str());
        g.apart = match ids.clone().find_map(|i| i.split_once(r"\DEV_")) {
            Some((_, at)) => address(at).map(msg::usb_address),
            None => ids.find(|i| bus(i) == "USB" && !i.contains("&MI_")).and_then(|i| mark(i, location(i))),
        };
    }
    // A phone has one serial number and a code for each of its modes, such as files and debugging.
    let told = |g: &Group| (g.name.to_string(), g.apart.as_ref().map(Text::to_string));
    let mut codes: HashMap<_, HashSet<String>> = HashMap::new();
    for g in groups.iter() {
        codes.entry(told(g)).or_default().extend(usb_code(g.parts.iter().map(|p| p.instance_id.as_str())));
    }
    for g in groups.iter_mut().filter(|g| codes[&told(g)].len() > 1) {
        let code = usb_code(g.parts.iter().map(|p| p.instance_id.as_str()));
        g.apart = code.map(msg::usb_code).or(g.apart.take());
    }
}

/// Who made the device and which one it is: "04E8:6860".
fn usb_code<'a>(ids: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let code = |i: &str| Some(format!("{:04X}:{:04X}", devices::code(i, "VID_")?, devices::code(i, "PID_")?));
    ids.into_iter().find_map(code)
}

/// `C83F26AABB0C\...` = `C8:3F:26:AA:BB:0C`
fn address(id: &str) -> Option<String> {
    let digits = id.get(..12).filter(|d| d.chars().all(|c| c.is_ascii_hexdigit()))?;
    Some(digits.as_bytes().chunks(2).map(String::from_utf8_lossy).collect::<Vec<_>>().join(":"))
}

/// The end of the ID is the serial number of the device. Without one, Windows makes it up from the port, with an `&` in the
/// second place: https://learn.microsoft.com/windows-hardware/drivers/install/instance-ids
fn mark(id: &str, location: Option<String>) -> Option<Text> {
    let end = id.rsplit('\\').next()?;
    if end.chars().nth(1) != Some('&') {
        let all: Vec<char> = end.chars().collect();
        // The last digits are the ones that change from one device to another.
        return Some(msg::usb_serial(match all.len() {
            0..=12 => end.to_string(),
            n => format!("…{}", all[n - 8..].iter().collect::<String>()),
        }));
    }
    // "Port_#0003.Hub_#0001"
    let location = location?;
    let number = |tag| location.split('.').find_map(|p| p.strip_prefix(tag))?.parse::<u32>().ok();
    Some(msg::usb_place(number("Port_#")?, number("Hub_#")?))
}

/// Built-in parts of the PC (webcam, keyboard lights) don't have a device code of their own: the USB device connected
/// straight to the hub counts, the one its functions come from.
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
    // Windows writes the same ID sometimes in upper case, sometimes in lower case.
    at.to_uppercase()
}

fn bus(id: &str) -> &str {
    id.split('\\').next().unwrap_or_default()
}

fn group(id: String, mut parts: Vec<(devices::Device, Option<String>)>) -> Option<Group> {
    // Hubs and controllers belong to the PC itself.
    let hub = |d: &devices::Device| {
        d.class == "USB" && (d.instance_id.starts_with(r"USB\ROOT_HUB") || d.name.contains("Hub"))
    };
    let serial = |d: &devices::Device| d.class == "Ports";
    let ours = parts.iter().any(|(d, _)| serial(d) || (BUSES.contains(&bus(&d.instance_id)) && !hub(d)));
    if !ours {
        return None;
    }
    // What is deepest in the tree leaves first.
    parts.sort_by_key(|(d, _)| std::cmp::Reverse(depth(&d.instance_id)));
    let ports: Vec<u32> = parts.iter().filter_map(|(d, _)| devices::com_port(&d.instance_id)).collect();
    let bluetooth = parts.iter().any(|(d, _)| bus(&d.instance_id).starts_with("BTH"));
    Some(Group {
        name: name(&id, &parts),
        apart: None,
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
            // Generic drivers bring their author, not the maker of the device, or describe themselves, in the language of
            // Windows: "(Standard disk drives)", "Compatible USB storage device", "WinUsb Device".
            let own = !m.is_empty() && !m.starts_with('(') && m != "Microsoft" && !m.to_uppercase().contains("USB");
            own.then(|| m.to_string())
        })
    })
}

/// Volumes and functions come after the USB device that created them.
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
        // Phones only show up as a portable device, without a disk.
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

fn name(id: &str, parts: &[(devices::Device, Option<String>)]) -> Text {
    let own = own_name(parts).map(|n| Text::Plain(n.split_whitespace().collect::<Vec<_>>().join(" ")));
    own.unwrap_or_else(|| {
        // Without a name of its own: says what it is. Built-in parts are grouped by their ID, and external ones by a
        // Windows code.
        let built_in = id.contains('\\');
        let has = |c: &str| parts.iter().any(|(d, _)| d.class == c);
        if has("Keyboard") {
            if built_in {
                msg::usb_keyboard_built_in()
            } else {
                msg::usb_keyboard()
            }
        } else if has("Mouse") {
            if built_in {
                msg::usb_mouse_built_in()
            } else {
                msg::usb_mouse()
            }
        } else {
            usb_code(parts.iter().map(|(d, _)| d.instance_id.as_str())).map_or_else(msg::usb_unnamed, msg::usb_unknown)
        }
    })
}

/// The name that the maker stored in the device says more than "USB Input Device".
fn own_name(parts: &[(devices::Device, Option<String>)]) -> Option<String> {
    let by_class = |l: &[&str]| parts.iter().find(|(d, _)| l.contains(&d.class.as_str())).map(|(d, _)| d.name.clone());
    // Over Bluetooth the port is called "Standard Serial over Bluetooth link (COM4)"; the name of the headset is in
    // another entry.
    let paired = |d: &devices::Device| {
        let i = d.instance_id.as_str();
        i.starts_with(r"BTHENUM\DEV_") || i.starts_with(r"BTHLE\DEV_")
    };
    if let Some((d, _)) = parts.iter().find(|(d, _)| paired(d) && d.name.len() > 2) {
        let ports: Vec<String> =
            parts.iter().filter_map(|(p, _)| devices::com_port(&p.instance_id)).map(|n| format!("COM{n}")).collect();
        return Some(if ports.is_empty() { d.name.clone() } else { format!("{} ({})", d.name, ports.join(", ")) });
    }
    // "USB-SERIAL CH340 (COM3)" already brings the number of the port.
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
            // A name from a generic driver ("(Standard disk drives)") doesn't identify the device.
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
            // Two devices may have the same number; the connected one counts.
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

/// Numbers used by any entry of the system, including virtual ports and modems outside the USB buses.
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

/* ───────────── Removing, freeing and undoing ───────────── */

#[derive(Clone, Debug, Default, Serialize)]
pub struct Job {
    done: usize,
    total: usize,
    current: Option<Text>,
    failed: Vec<Text>,
}

static JOB: LazyLock<Worker<Job>> = LazyLock::new(Worker::default);

pub fn status(_: &Arc<Ctx>, _: ()) -> Res<Status<Job>> {
    Ok(JOB.status())
}

#[derive(Deserialize)]
pub struct RemoveArgs {
    ids: Vec<String>,
}

/// Removes disconnected devices. Each entry is first copied to a file, so that it can come back.
pub fn remove(ctx: &Arc<Ctx>, a: RemoveArgs) -> Res<Status<Job>> {
    ctx.require_admin(msg::usb_remove_admin())?;
    let targets: Vec<Group> = groups().into_iter().filter(|g| !g.present && a.ids.contains(&g.id)).collect();
    if targets.is_empty() {
        return Err(ApiError::invalid(msg::usb_none_gone()));
    }
    let ctx = ctx.clone();
    let total = targets.iter().map(|g| g.parts.len()).sum();
    let dir = ctx.paths.undo.join("devices");
    std::fs::create_dir_all(&dir)?;
    JOB.start("usbcom", Job { total, ..Job::default() }, move |w| {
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
                if let Err(e) = ctx.rollback.apply(MODULE, msg::usb_removed(&g.name), change) {
                    ok = false;
                    w.update(|s| s.failed.push(Text::join(&[Text::plain(&p.name), e.message], ": ")));
                }
                w.update(|s| s.done += 1);
            }
            if ok && !w.cancelled() {
                freed.extend(g.ports);
            }
        }
        // Windows usually releases the number together with the port; what is left is freed here.
        if let Err(e) = release(&ctx, &unused(freed, &known_ports())) {
            w.update(|s| s.failed.push(e.message));
        }
        w.update(|s| s.current = None);
    })?;
    Ok(JOB.status())
}

/// Stable and unique file name for the code of the device.
fn safe(id: &str) -> String {
    let clean: String = id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).take(80).collect();
    let hash = id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("{clean}-{hash:016x}")
}

#[derive(Deserialize)]
pub struct FreeArgs {
    ports: Vec<u32>,
}

/// Frees COM numbers that no device uses anymore.
pub fn free(ctx: &Arc<Ctx>, a: FreeArgs) -> Res<List> {
    ctx.require_admin(msg::usb_free_admin())?;
    let known = known_ports();
    if a.ports.iter().any(|p| known.contains(p)) {
        return Err(ApiError::invalid(msg::usb_port_back()));
    }
    release(ctx, &a.ports)?;
    list(ctx, ())
}

/// Two devices can keep the same number, and the one that stays needs it reserved.
fn unused(mut ports: Vec<u32>, known: &[u32]) -> Vec<u32> {
    ports.retain(|p| !known.contains(p));
    ports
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
    ctx.rollback.apply(MODULE, msg::usb_freed(names.join(", ")), change)?;
    Ok(())
}

/// Gives back everything that was removed or freed here.
pub fn undo(ctx: &Arc<Ctx>, _: ()) -> Res<Status<Job>> {
    ctx.require_admin(msg::usb_undo_admin())?;
    let entries = ctx.rollback.active_of(MODULE);
    if entries.is_empty() {
        return Err(ApiError::invalid(msg::usb_nothing()));
    }
    let ctx = ctx.clone();
    JOB.start("usbcom", Job { total: entries.len(), ..Job::default() }, move |w| {
        for e in entries {
            if w.cancelled() {
                break;
            }
            w.update(|s| s.current = Some(e.title.clone()));
            if let Err(x) = ctx.rollback.revert(e.id) {
                w.update(|s| s.failed.push(Text::join(&[e.title.clone(), x.message], ": ")));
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
                manufacturer: Some("(Standard disk drives)".into()),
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
    fn the_number_of_another_device_stays_reserved() {
        // Two boards kept COM5, and only one of them was removed: the other one still has it.
        assert_eq!(unused(vec![5, 7], &[3, 5]), [7]);
    }

    #[test]
    fn joins_the_parts_of_a_device() {
        let g = group(
            "c1".into(),
            vec![
                dev(r"USB\VID_0951&PID_1666\A1", "USB", "USB Mass Storage Device", false, Some("DataTraveler 3.0")),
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
        assert_eq!((g.name, g.kind, g.present), ("Kingston DataTraveler 3.0".into(), "storage", false));
        // The children leave before the device.
        assert!(g.parts[0].instance_id.starts_with("STORAGE") && g.parts[2].instance_id.starts_with(r"USB\VID"));
        assert_eq!(g.manufacturer.as_deref(), Some("Kingston"));

        let mouse = vec![
            dev(r"USB\VID_1&PID_2\5&1", "USB", "USB Composite Device", true, Some("Gaming Mouse G502")),
            dev(r"HID\VID_1&PID_2\7&1", "Mouse", "HID-compliant mouse", true, None),
        ];
        let g = group("c2".into(), mouse).unwrap();
        assert_eq!((g.name, g.kind, g.present), ("Gaming Mouse G502".into(), "input", true));
        let inside = vec![
            dev(r"USB\VID_0D62&PID_3740\5&2A83CFE&0&8", "USB", "USB Composite Device", true, None),
            dev(r"USB\VID_0D62&PID_3740&MI_01\6&1", "HIDClass", "USB Input Device", true, None),
            dev(r"HID\VID_0D62&PID_3740&MI_01&COL01\7&1", "Keyboard", "HID Keyboard Device", true, None),
        ];
        let g = group(r"USB\VID_0D62&PID_3740\5&2A83CFE&0&8".into(), inside).unwrap();
        assert_eq!((g.name, g.manufacturer.as_deref()), (msg::usb_keyboard_built_in(), Some("Darfon")));
        let plain = vec![dev(r"USB\VID_1D57&PID_FA60\5&1", "USB", "USB Composite Device", false, None)];
        assert_eq!(group("c6".into(), plain).unwrap().name, "USB device 1D57:FA60");
        let phone = vec![
            dev(r"BTHENUM\{00001101-0000}\7&1", "Ports", "Standard Serial over Bluetooth link", true, None),
            dev(r"BTHENUM\DEV_001122334455\7&1", "Bluetooth", "Galaxy Buds2", true, None),
        ];
        let g = group("c5".into(), phone).unwrap();
        assert_eq!((g.name, g.kind, g.bluetooth), ("Galaxy Buds2".into(), "serial", true));
        assert!(
            group("c3".into(), vec![dev(r"USB\ROOT_HUB30\4&1", "USB", "USB Root Hub (USB 3.0)", true, None)]).is_none()
        );
        assert!(group("c4".into(), vec![dev(r"PCI\VEN_8086\3&1", "Display", "GPU", true, None)]).is_none());
        assert_eq!(kind(&[dev(r"SWD\WPDBUSENUM\1", "WPD", "Galaxy", false, None)]), "phone");
    }

    /// The same receiver used in two ports, three pen drives of one model and two controllers.
    #[test]
    fn devices_with_the_same_name_say_what_sets_them_apart() {
        let one = |name: &str, id: &str| group(id.into(), vec![dev(id, "USB", "", false, Some(name))]).unwrap();
        let paired = |id: &str| {
            let part = |id: &str, class| dev(id, class, "Xbox Wireless Controller", false, None);
            group(id.into(), vec![part(id, "Bluetooth"), part(r"USB\VID_045E&PID_0B13\1", "HIDClass")]).unwrap()
        };
        let mut all = [
            one("Receiver", r"USB\VID_1532&PID_00B7\5&2A7F2B4D&0&3"),
            one("Receiver", r"USB\VID_1532&PID_00B7\6&1C0A3E55&0&3"),
            one("Pen drive", r"USB\VID_0951&PID_1666\E0D55EA574F2F3A1B8E30A5C"),
            one("Pen drive", r"USB\VID_0951&PID_1666\0012"),
            // Nobody knows its port anymore.
            one("Pen drive", r"USB\VID_0951&PID_1666\7&9&0&1"),
            paired(r"BTHLE\DEV_C83F26AABB0C\8&1"),
            paired(r"BTHLE\DEV_C83F26AABB0D\8&1"),
            one("Webcam", r"USB\VID_046D&PID_085E\7F1C"),
            // One phone, as files and as a debugger: one serial number, two codes.
            one("Phone", r"USB\VID_04E8&PID_6860\R58T30ABCDE"),
            one("Phone", r"USB\VID_04E8&PID_6866\R58T30ABCDE"),
        ];
        set_apart(&mut all, |id| match id.rsplit('\\').next()? {
            "5&2A7F2B4D&0&3" => Some("Port_#0003.Hub_#0001".into()),
            "6&1C0A3E55&0&3" => Some("Port_#0003.Hub_#0012".into()),
            _ => None,
        });
        let told: Vec<_> = all.into_iter().map(|g| g.apart).collect();
        assert_eq!(
            told,
            [
                Some(msg::usb_place(3, 1)),
                Some(msg::usb_place(3, 12)),
                Some(msg::usb_serial("…B8E30A5C")),
                Some(msg::usb_serial("0012")),
                None,
                Some(msg::usb_address("C8:3F:26:AA:BB:0C")),
                Some(msg::usb_address("C8:3F:26:AA:BB:0D")),
                None,
                Some(msg::usb_code("04E8:6860")),
                Some(msg::usb_code("04E8:6866")),
            ]
        );
    }

    /// Windows gives the drives that nobody knows a driver that describes itself where the maker should be, in its own language.
    #[test]
    fn the_words_of_a_generic_driver_are_not_a_maker() {
        let by = |maker: &str| {
            let (mut d, bus) = dev(r"USB\VID_1234&PID_5678\0012", "USB", "USB Mass Storage Device", true, None);
            d.manufacturer = Some(maker.into());
            manufacturer(&[(d, bus)])
        };
        for words in ["Compatible USB storage device", "Compatible UASP (USB) storage device", "WinUsb Device"] {
            assert_eq!(by(words), None, "{words}");
        }
        assert_eq!(by("Silicon Labs").as_deref(), Some("Silicon Labs"));
    }

    #[test]
    fn unique_file_names() {
        assert_ne!(safe(r"USB\A&B"), safe(r"USB\A_B"));
        assert!(safe(r"USB\VID_1&PID_2\7&1").starts_with("USB_VID_1_PID_2_7_1-"));
    }

    #[test]
    fn the_same_port_on_two_devices_stays_with_the_connected_one() {
        let g = |present, name: &str| Group {
            id: name.into(),
            name: name.into(),
            apart: None,
            kind: "serial",
            manufacturer: None,
            present,
            bluetooth: false,
            last_seen: None,
            ports: vec![3],
            parts: vec![],
        };
        let l = ports(&[g(false, "old"), g(true, "new")]);
        let p = l.iter().find(|p| p.number == 3).unwrap();
        assert_eq!((p.state, p.device.clone()), ("used", Some("new".into())));
    }
}
