//! USB devices and the speed negotiated on each port, asking the hubs directly.

use crate::core::sys::devices;
use crate::core::win::{from_wide, ioctl, read_pod, Handle};
use crate::i18n::msg;
use serde::Serialize;
use std::collections::HashMap;
use windows::Win32::Devices::Properties::*;
use windows::Win32::Devices::Usb::*;
use windows::Win32::Foundation::GENERIC_WRITE;

#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UsbDevice {
    pub instance_id: Option<String>,
    pub name: String,
    pub class: String,
    pub hub: String,
    pub port: u32,
    pub vid: u16,
    pub pid: u16,
    /// USB version declared by the device ("2.0", "3.2").
    pub version: String,
    /// Negotiated speed in Mb/s.
    pub speed_mbps: Option<f64>,
    pub is_hub: bool,
    /// The device accepts USB 3 and is connected at a lower speed.
    pub below_capability: bool,
}

pub fn devices() -> Vec<UsbDevice> {
    // Driver key → device, to give each port a name.
    let by_key: HashMap<String, String> = devices::instance_ids(Some("USB"), None, true)
        .into_iter()
        .filter_map(|id| {
            let dev = devices::locate(&id, false)?;
            Some((devices::prop_str(dev, &DEVPKEY_Device_Driver)?.to_lowercase(), id))
        })
        .collect();
    let mut out = vec![];
    for (path, hub_id) in devices::interfaces(&GUID_DEVINTERFACE_USB_HUB) {
        let Ok(h) = devices::open(&path, GENERIC_WRITE.0) else {
            continue;
        };
        let hub = devices::describe(&hub_id).map(|d| d.name).unwrap_or_else(|| msg::usb_hub().to_string());
        let mut info = [0u8; 80];
        if ioctl(&h, IOCTL_USB_GET_NODE_INFORMATION, &[0u8; 80], &mut info).is_err() {
            continue;
        }
        // USB_NODE_INFORMATION: NodeType (4) + USB_HUB_DESCRIPTOR { length, type, number of ports }.
        for port in 1..=info[6] as u32 {
            if let Some(mut d) = port_device(&h, port, &by_key) {
                d.hub = hub.clone();
                out.push(d);
            }
        }
    }
    out.sort_by_key(|d| (d.is_hub, d.name.to_lowercase()));
    out
}

fn port_device(h: &Handle, port: u32, by_key: &HashMap<String, String>) -> Option<UsbDevice> {
    let mut b = vec![0u8; 35 + 11 * 32];
    b[..4].copy_from_slice(&port.to_le_bytes());
    let input = b.clone();
    ioctl(h, IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX, &input, &mut b).ok()?;
    let mut d = parse_connection(&b, port)?;
    if let Some((op, cap, plus)) = super_speed(h, port) {
        d.below_capability = cap && !op;
        if op {
            d.speed_mbps = Some(if plus { 10_000.0 } else { 5000.0 });
        }
    }
    let dev = driver_key(h, port).and_then(|k| by_key.get(&k.to_lowercase())).and_then(|id| devices::describe(id));
    match dev {
        Some(x) => {
            // The name reported by the device itself is usually clearer than the driver's generic one.
            let own = devices::locate(&x.instance_id, false)
                .and_then(|n| devices::prop_str(n, &DEVPKEY_Device_BusReportedDeviceDesc));
            d.name = match own {
                Some(o) if !d.is_hub && o.trim().len() > 2 => o.trim().to_string(),
                _ => x.name,
            };
            d.class = x.class;
            d.instance_id = Some(x.instance_id);
        }
        None => d.name = msg::usb_device(format!("{:04X}:{:04X}", d.vid, d.pid)).to_string(),
    }
    Some(d)
}

/// USB_NODE_CONNECTION_INFORMATION_EX (packed at 1 byte).
fn parse_connection(b: &[u8], port: u32) -> Option<UsbDevice> {
    let status = read_pod::<i32>(b, 31)?;
    if status != DeviceConnected.0 {
        return None;
    }
    let bcd = read_pod::<u16>(b, 6)?;
    Some(UsbDevice {
        port,
        vid: read_pod(b, 12)?,
        pid: read_pod(b, 14)?,
        version: format!("{:x}.{:x}", bcd >> 8, (bcd >> 4) & 0xF),
        speed_mbps: match b[23] {
            0 => Some(1.5),
            1 => Some(12.0),
            2 => Some(480.0),
            3 => Some(5000.0),
            _ => None,
        },
        is_hub: b[24] != 0,
        ..Default::default()
    })
}

/// `(running at SuperSpeed, capable of SuperSpeed, SuperSpeed+)`
fn super_speed(h: &Handle, port: u32) -> Option<(bool, bool, bool)> {
    let mut b = [0u8; 16];
    b[..4].copy_from_slice(&port.to_le_bytes());
    b[4..8].copy_from_slice(&16u32.to_le_bytes());
    b[8] = 0x4; // Usb300
    let input = b;
    ioctl(h, IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX_V2, &input, &mut b).ok()?;
    let f = b[12];
    Some((f & 1 != 0, f & 2 != 0, f & 4 != 0))
}

fn driver_key(h: &Handle, port: u32) -> Option<String> {
    let mut b = [0u8; 8 + 512];
    b[..4].copy_from_slice(&port.to_le_bytes());
    let input = b;
    ioctl(h, IOCTL_USB_GET_NODE_CONNECTION_DRIVERKEY_NAME, &input, &mut b).ok()?;
    let w: Vec<u16> = b[8..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    Some(from_wide(&w)).filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::shake;

    #[test]
    fn interprets_a_port() {
        let mut b = vec![0u8; 64];
        b[6..8].copy_from_slice(&0x0320u16.to_le_bytes());
        b[12..14].copy_from_slice(&0x046Du16.to_le_bytes());
        b[14..16].copy_from_slice(&0xC08Bu16.to_le_bytes());
        b[23] = 2;
        assert!(parse_connection(&b, 1).is_none());
        b[31] = 1;
        let d = parse_connection(&b, 7).unwrap();
        assert_eq!((d.port, d.vid, d.pid), (7, 0x046D, 0xC08B));
        assert_eq!(d.version, "3.2");
        assert_eq!(d.speed_mbps, Some(480.0));
    }

    #[test]
    fn a_damaged_answer_of_the_hub_stops_nothing() {
        let mut b = vec![0u8; 35];
        (b[6], b[7], b[23], b[31]) = (0x20, 3, 2, 1);
        assert!(parse_connection(&b, 1).is_some());
        shake::bytes(&b, |b| drop(parse_connection(b, 1)));
    }
}
