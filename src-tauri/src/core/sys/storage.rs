//! Physical drives, volumes and S.M.A.R.T.
//!
//! Identification, temperature and the NVMe health log use `IOCTL_STORAGE_QUERY_PROPERTY`, which doesn't need
//! Administrator. The SATA attributes (`SMART_RCV_DRIVE_DATA`) require opening the drive for reading and writing, which
//! means Administrator.

use super::devices;
use crate::core::error::Res;
use crate::core::fmt::num;
use crate::core::value::SensorValue;
use crate::core::win::{bytes_of, from_wide, ioctl, read_pod, wide, Handle};
use crate::core::wmi::{RowExt, Wmi};
use crate::i18n::{msg, Key, Text};
use parking_lot::Mutex;
use serde::Serialize;
use windows::core::{BOOL, PCWSTR};
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::Power::GetDevicePowerState;

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PcieLink {
    pub gen: u32,
    pub width: u32,
    pub max_gen: u32,
    pub max_width: u32,
}

#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PhysicalDisk {
    pub index: u32,
    pub model: String,
    pub serial: Option<String>,
    pub firmware: Option<String>,
    /// NVMe, SATA, USB...
    pub bus: String,
    /// `ssd`, `hdd` or `unknown`
    pub media: &'static str,
    pub size: u64,
    pub removable: bool,
    pub letters: Vec<String>,
    pub link: Option<PcieLink>,
    /// Drive that Windows starts from.
    pub system: bool,
    /// Stopped by Windows to save power.
    pub asleep: bool,
}

#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    /// "C:"
    pub letter: String,
    pub label: String,
    pub fs: String,
    pub total: u64,
    pub free: u64,
    /// `fixed`, `removable`, `network`, `cdrom`, `ram`
    pub kind: &'static str,
    pub disk: Option<u32>,
    pub system: bool,
}

impl Volume {
    pub fn used_pct(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            (self.total - self.free) as f64 / self.total as f64 * 100.0
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    Healthy,
    Warning,
    Critical,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Attr {
    pub id: u8,
    pub name: Key,
    pub current: u8,
    pub worst: u8,
    pub threshold: u8,
    pub raw: u64,
    /// Going past the limit means a failure on its way. On the others, it means that the part passed the age it was made for.
    #[serde(skip)]
    pub foretells: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Smart {
    pub status: Health,
    pub reasons: Vec<Text>,
    /// 100 − wear reported by the drive itself.
    pub life_pct: SensorValue,
    pub temp: SensorValue,
    pub hours: SensorValue,
    pub cycles: SensorValue,
    pub written: SensorValue,
    pub read: SensorValue,
    pub errors: SensorValue,
    pub unsafe_shutdowns: SensorValue,
    pub spare_pct: SensorValue,
    pub attrs: Vec<Attr>,
    pub source: Option<Text>,
}

impl Smart {
    pub fn blank(v: SensorValue) -> Self {
        Self {
            status: Health::Unknown,
            reasons: vec![],
            life_pct: v.clone(),
            temp: v.clone(),
            hours: v.clone(),
            cycles: v.clone(),
            written: v.clone(),
            read: v.clone(),
            errors: v.clone(),
            unsafe_shutdowns: v.clone(),
            spare_pct: v,
            attrs: vec![],
            source: None,
        }
    }
}

fn drive_path(index: u32) -> String {
    format!(r"\\.\PhysicalDrive{index}")
}

fn query(h: &Handle, prop: STORAGE_PROPERTY_ID, extra: &[u8], out: &mut [u8]) -> Option<usize> {
    let mut q = Vec::with_capacity(12 + extra.len());
    q.extend(prop.0.to_le_bytes());
    q.extend(PropertyStandardQuery.0.to_le_bytes());
    q.extend(extra);
    // The driver requires at least sizeof(STORAGE_PROPERTY_QUERY).
    q.resize(q.len().max(std::mem::size_of::<STORAGE_PROPERTY_QUERY>()), 0);
    ioctl(h, IOCTL_STORAGE_QUERY_PROPERTY, &q, out).ok()
}

/// Each drive as it was the last time that it was awake.
static SEEN: Mutex<Vec<PhysicalDisk>> = Mutex::new(vec![]);

/// Is the drive stopped to save power? This question doesn't wake it up; the others do.
fn is_asleep(h: &Handle) -> bool {
    let mut on = BOOL(1);
    unsafe { GetDevicePowerState(h.raw(), &mut on) }.as_bool() && !on.as_bool()
}

/// Letters and physical drives present right now.
pub fn physical_disks() -> Vec<PhysicalDisk> {
    let vols = volumes();
    let nodes: Vec<(u32, String)> = devices::interfaces(&GUID_DEVINTERFACE_DISK)
        .into_iter()
        .filter_map(|(path, id)| Some((device_number(&devices::open_query(&path).ok()?)?, id)))
        .collect();
    let mut idx: Vec<u32> = nodes.iter().map(|n| n.0).collect();
    if idx.is_empty() {
        // Without the PnP list (Wine, old drivers), tries the first numbers.
        idx = (0..32).collect();
    }
    idx.sort_unstable();
    idx.dedup();
    let mut seen = SEEN.lock();
    let all: Vec<PhysicalDisk> = idx
        .into_iter()
        .filter_map(|i| {
            let h = devices::open_query(&drive_path(i)).ok()?;
            let known = seen.iter().find(|d| d.index == i).filter(|_| is_asleep(&h)).cloned();
            let mut d = known.or_else(|| identify(&h, i))?;
            d.asleep = is_asleep(&h);
            d.letters = vols.iter().filter(|v| v.disk == Some(i)).map(|v| v.letter.clone()).collect();
            d.system = vols.iter().any(|v| v.disk == Some(i) && v.system);
            d.link = nodes.iter().find(|n| n.0 == i).and_then(|n| link_of(&n.1));
            Some(d)
        })
        .collect();
    seen.clone_from(&all);
    all
}

fn device_number(h: &Handle) -> Option<u32> {
    let mut out = [0u8; 12];
    ioctl(h, IOCTL_STORAGE_GET_DEVICE_NUMBER, &[], &mut out).ok()?;
    let n = read_pod::<u32>(&out, 4)?;
    (n != u32::MAX).then_some(n)
}

/// Goes up the drive's tree to the PCIe controller (only exists on NVMe).
fn link_of(instance_id: &str) -> Option<PcieLink> {
    let mut dev = devices::locate(instance_id, false)?;
    for _ in 0..3 {
        if let Some(l) = pcie_link(dev) {
            return Some(l);
        }
        dev = devices::parent(dev)?;
    }
    None
}

pub fn pcie_link(dev: u32) -> Option<PcieLink> {
    let g = |k| devices::prop_u32(dev, k).filter(|v| *v > 0);
    Some(PcieLink {
        gen: g(&devices::pci::LINK_SPEED)?,
        width: g(&devices::pci::LINK_WIDTH)?,
        max_gen: g(&devices::pci::MAX_LINK_SPEED)?,
        max_width: g(&devices::pci::MAX_LINK_WIDTH)?,
    })
}

fn identify(h: &Handle, index: u32) -> Option<PhysicalDisk> {
    let mut buf = [0u8; 1024];
    let n = query(h, StorageDeviceProperty, &[], &mut buf)?;
    let mut d = parse_descriptor(&buf[..n], index)?;
    let mut g = [0u8; 256];
    if ioctl(h, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, &[], &mut g).is_ok() {
        d.size = read_pod::<u64>(&g, 24).unwrap_or(0);
    }
    let mut s = [0u8; 16];
    d.media = match query(h, StorageDeviceSeekPenaltyProperty, &[], &mut s) {
        Some(n) if n >= 9 => {
            if s[8] != 0 {
                "hdd"
            } else {
                "ssd"
            }
        }
        _ if d.bus == "NVMe" => "ssd",
        _ => "unknown",
    };
    Some(d)
}

fn parse_descriptor(b: &[u8], index: u32) -> Option<PhysicalDisk> {
    if b.len() < 32 {
        return None;
    }
    let text = |o: usize| -> Option<String> {
        let off = read_pod::<u32>(b, o)? as usize;
        if off == 0 || off >= b.len() {
            return None;
        }
        let end = b[off..].iter().position(|c| *c == 0).map_or(b.len(), |p| off + p);
        let s: String = b[off..end].iter().map(|c| *c as char).collect();
        let s = s.trim().trim_end_matches('.').to_string();
        (!s.is_empty()).then_some(s)
    };
    let bus = STORAGE_BUS_TYPE(read_pod::<i32>(b, 28)?);
    let vendor = text(12).filter(|v| !v.eq_ignore_ascii_case("nvme") && !v.eq_ignore_ascii_case("ata"));
    let product = text(16).unwrap_or_else(|| msg::disk_unnamed().to_string());
    Some(PhysicalDisk {
        index,
        model: match vendor {
            Some(v) if !product.starts_with(&v) => format!("{v} {product}"),
            _ => product,
        },
        serial: text(24).map(|s| decode_serial(&s)),
        firmware: text(20),
        bus: bus_name(bus),
        removable: b[10] != 0,
        ..Default::default()
    })
}

/// Old ATA drivers deliver the serial in hexadecimal with the bytes swapped in pairs.
fn decode_serial(s: &str) -> String {
    let hex = s.len() >= 32 && s.len().is_multiple_of(4) && s.bytes().all(|c| c.is_ascii_hexdigit());
    if !hex {
        return s.to_string();
    }
    let b: Vec<u8> = (0..s.len()).step_by(2).filter_map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect();
    if !b.iter().all(|c| (0x20..0x7F).contains(c)) {
        return s.to_string();
    }
    b.chunks(2).flat_map(|p| p.iter().rev()).map(|c| *c as char).collect::<String>().trim().to_string()
}

fn bus_name(b: STORAGE_BUS_TYPE) -> String {
    #[allow(non_upper_case_globals)]
    match b {
        BusTypeNvme => "NVMe",
        BusTypeSata => "SATA",
        BusTypeAta | BusTypeAtapi => "ATA",
        BusTypeUsb => "USB",
        BusTypeSas => "SAS",
        BusTypeScsi => "SCSI",
        BusTypeRAID => "RAID",
        BusTypeSd => "SD",
        BusTypeMmc => "eMMC",
        BusTypeVirtual | BusTypeFileBackedVirtual => "Virtual",
        BusTypeSpaces => "Storage Spaces",
        BusTypeUfs => "UFS",
        _ => "Other",
    }
    .into()
}

pub fn volumes() -> Vec<Volume> {
    let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .filter_map(|i| {
            let letter = format!("{}:", (b'A' + i) as char);
            let root = wide(&format!("{letter}\\"));
            let root = PCWSTR(root.as_ptr());
            let kind = match unsafe { GetDriveTypeW(root) } {
                2 => "removable",
                3 => "fixed",
                4 => "network",
                5 => "cdrom",
                6 => "ram",
                _ => return None,
            };
            let mut v = Volume {
                system: letter.eq_ignore_ascii_case(&sys),
                kind,
                letter: letter.clone(),
                ..Default::default()
            };
            // Network drives may take long to answer: only the letter is listed.
            if kind == "network" {
                return Some(v);
            }
            let (mut name, mut fs) = ([0u16; 261], [0u16; 64]);
            unsafe {
                GetVolumeInformationW(root, Some(&mut name), None, None, None, Some(&mut fs)).ok()?;
                let _ = GetDiskFreeSpaceExW(root, None, Some(&mut v.total), Some(&mut v.free));
            }
            v.label = from_wide(&name);
            v.fs = from_wide(&fs);
            v.disk = devices::open_query(&format!(r"\\.\{letter}")).ok().and_then(|h| device_number(&h));
            Some(v)
        })
        .collect()
}

/// Reads the health of the drive from the best source available.
pub fn smart(d: &PhysicalDisk, elevated: bool, wmi: &Wmi) -> Smart {
    let Ok(h) = devices::open_query(&drive_path(d.index)) else {
        return Smart::blank(SensorValue::unavailable(msg::smart_not_opened()));
    };
    let mut s = if d.bus == "NVMe" {
        nvme_log(&h).map(|l| parse_nvme(&l)).unwrap_or_else(|| {
            Smart::blank(if elevated {
                SensorValue::unavailable(msg::smart_no_nvme())
            } else {
                SensorValue::RequiresAdmin
            })
        })
    } else if elevated {
        match ata_smart(d.index) {
            Ok((data, th)) => parse_ata(&data, &th, &d.model, d.media),
            // USB bridges rarely pass S.M.A.R.T. along.
            Err(_) => Smart::blank(SensorValue::Unsupported),
        }
    } else if matches!(d.bus.as_str(), "SATA" | "ATA" | "RAID") {
        Smart::blank(SensorValue::RequiresAdmin)
    } else {
        Smart::blank(SensorValue::Unsupported)
    };
    if !s.temp.is_available() {
        if let Some(t) = temperature(&h) {
            s.temp = SensorValue::of(t);
        }
    }
    if s.status == Health::Unknown {
        if let Some((h, why)) = windows_health(d.index, wmi) {
            s.status = h;
            s.reasons = why;
            s.source = Some(Key::smart_source_windows.into());
        }
    }
    s
}

pub type NvmeLog = [u8; 512];

fn nvme_log(h: &Handle) -> Option<NvmeLog> {
    let spec = STORAGE_PROTOCOL_SPECIFIC_DATA {
        ProtocolType: ProtocolTypeNvme,
        DataType: NVMeDataTypeLogPage.0 as u32,
        ProtocolDataRequestValue: 0x02,
        ProtocolDataOffset: std::mem::size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>() as u32,
        ProtocolDataLength: 512,
        ..Default::default()
    };
    let head = std::mem::size_of::<STORAGE_PROTOCOL_DATA_DESCRIPTOR>();
    let mut q = bytes_of(&spec).to_vec();
    q.resize(q.len() + 512, 0);
    let mut out = vec![0u8; head + 512];
    for prop in [StorageDeviceProtocolSpecificProperty, StorageAdapterProtocolSpecificProperty] {
        if query(h, prop, &q, &mut out).is_some_and(|n| n >= head) {
            let off = 8 + read_pod::<u32>(&out, 8 + 16)? as usize;
            let len = read_pod::<u32>(&out, 8 + 20)? as usize;
            if len >= 512 && off + 512 <= out.len() {
                let log: NvmeLog = out[off..off + 512].try_into().ok()?;
                // A log full of zeros means that the driver accepted the request without answering it.
                if log.iter().any(|b| *b != 0) {
                    return Some(log);
                }
            }
        }
    }
    None
}

fn u128_at(b: &[u8], o: usize) -> f64 {
    read_pod::<u128>(b, o).unwrap_or(0) as f64
}

/// Log page 0x02 (SMART / Health Information) of the NVMe specification.
pub fn parse_nvme(b: &NvmeLog) -> Smart {
    let v = SensorValue::of;
    let warn = b[0];
    let kelvin = read_pod::<u16>(b, 1).unwrap_or(0) as f64;
    let (spare, spare_min, used) = (b[3], b[4], b[5]);
    let media = u128_at(b, 160);
    let mut s = Smart::blank(SensorValue::Unsupported);
    s.source = Some(Key::smart_source_nvme.into());
    s.life_pct = v((100.0 - used as f64).max(0.0));
    s.temp = if kelvin > 200.0 { v(kelvin - 273.15).map(f64::round) } else { SensorValue::Unsupported };
    s.hours = v(u128_at(b, 128));
    s.cycles = v(u128_at(b, 112));
    // Each unit equals 1000 blocks of 512 bytes.
    s.read = v(u128_at(b, 32) * 512_000.0);
    s.written = v(u128_at(b, 48) * 512_000.0);
    s.errors = v(media);
    s.unsafe_shutdowns = v(u128_at(b, 144));
    s.spare_pct = v(spare as f64);
    let mut crit = |c: bool, m: Key| {
        if c {
            s.reasons.push(m.into());
        }
        c
    };
    let critical = [
        crit(warn & 0x01 != 0, Key::smart_spare_low),
        crit(warn & 0x04 != 0, Key::smart_unreliable),
        crit(warn & 0x08 != 0, Key::smart_read_only),
        crit(warn & 0x10 != 0, Key::smart_power_backup),
        crit(used >= 100, Key::smart_life_over),
    ]
    .contains(&true);
    let warning = [
        crit(warn & 0x02 != 0, Key::smart_temperature),
        crit((80..100).contains(&used), Key::smart_worn),
        crit(media > 0.0, Key::smart_media_errors),
        crit(spare_min > 0 && spare <= spare_min.saturating_add(5) && warn & 1 == 0, Key::smart_spare_near),
    ]
    .contains(&true);
    s.status = if critical {
        Health::Critical
    } else if warning {
        Health::Warning
    } else {
        Health::Healthy
    };
    s
}

fn ata_smart(index: u32) -> Res<(Vec<u8>, Vec<u8>)> {
    let h = devices::open(&drive_path(index), GENERIC_READ.0 | GENERIC_WRITE.0)?;
    let read = |feature: u8| -> Res<Vec<u8>> {
        let cmd = SENDCMDINPARAMS {
            cBufferSize: 512,
            irDriveRegs: IDEREGS {
                bFeaturesReg: feature,
                bSectorCountReg: 1,
                bSectorNumberReg: 1,
                bCylLowReg: 0x4F,
                bCylHighReg: 0xC2,
                bDriveHeadReg: 0xA0,
                bCommandReg: 0xB0,
                bReserved: 0,
            },
            bDriveNumber: index as u8,
            ..Default::default()
        };
        let mut out = vec![0u8; 16 + 512];
        ioctl(&h, SMART_RCV_DRIVE_DATA, bytes_of(&cmd), &mut out)?;
        Ok(out.split_off(16))
    };
    let data = read(0xD0)?;
    Ok((data, read(0xD1).unwrap_or_default()))
}

fn attr_name(id: u8) -> Key {
    match id {
        1 => Key::smart_attr_1,
        3 => Key::smart_attr_3,
        4 => Key::smart_attr_4,
        5 => Key::smart_attr_5,
        7 => Key::smart_attr_7,
        9 => Key::smart_attr_9,
        10 => Key::smart_attr_10,
        12 => Key::smart_attr_12,
        170 => Key::smart_attr_170,
        171 => Key::smart_attr_171,
        172 => Key::smart_attr_172,
        173 | 177 => Key::smart_attr_173,
        174 | 192 => Key::smart_attr_174,
        175 | 180 => Key::smart_attr_175,
        179 => Key::smart_attr_179,
        181 => Key::smart_attr_181,
        182 => Key::smart_attr_172,
        183 => Key::smart_attr_183,
        184 => Key::smart_attr_184,
        187 => Key::smart_attr_187,
        188 => Key::smart_attr_188,
        190 | 194 => Key::smart_attr_190,
        193 => Key::smart_attr_193,
        195 => Key::smart_attr_195,
        196 => Key::smart_attr_196,
        197 => Key::smart_attr_197,
        198 => Key::smart_attr_198,
        199 => Key::smart_attr_199,
        202 => Key::smart_attr_202,
        231 => Key::smart_attr_231,
        232 => Key::smart_attr_232,
        233 => Key::smart_attr_233,
        241 => Key::smart_attr_241,
        242 => Key::smart_attr_242,
        246 => Key::smart_attr_246,
        _ => Key::smart_attr_other,
    }
}

/// ATA S.M.A.R.T. attributes. `th` holds the manufacturer's limits (it may come empty).
pub fn parse_ata(d: &[u8], th: &[u8], model: &str, media: &str) -> Smart {
    let mut s = Smart::blank(SensorValue::Unsupported);
    s.source = Some(Text::plain("S.M.A.R.T. ATA"));
    let limit =
        |id: u8| (0..30).map(|i| 2 + i * 12).find(|o| th.get(*o) == Some(&id)).and_then(|o| th.get(o + 1).copied());
    for i in 0..30 {
        let o = 2 + i * 12;
        let Some(a) = d.get(o..o + 12) else {
            break;
        };
        if a[0] == 0 {
            continue;
        }
        let mut raw = [0u8; 8];
        raw[..6].copy_from_slice(&a[5..11]);
        s.attrs.push(Attr {
            id: a[0],
            name: attr_name(a[0]),
            current: a[3],
            worst: a[4],
            threshold: limit(a[0]).unwrap_or(0),
            raw: u64::from_le_bytes(raw),
            foretells: a[1] & 1 != 0,
        });
    }
    if s.attrs.is_empty() {
        return Smart::blank(SensorValue::Unsupported);
    }
    let attrs = s.attrs.clone();
    let get = |id: u8| attrs.iter().find(|a| a.id == id);
    let maker = Maker::of(model, media, |id| get(id).is_some());
    let raw32 = |id: u8| get(id).map(|a| (a.raw & 0xFFFF_FFFF) as f64);
    let opt = |v: Option<f64>| SensorValue::from_opt(v, SensorValue::Unsupported);
    s.hours = opt(raw32(9));
    s.cycles = opt(raw32(12));
    s.unsafe_shutdowns = opt(raw32(174).or(raw32(192)));
    s.temp = opt(get(194).or(get(190)).map(|a| (a.raw & 0xFF) as f64).filter(|t| (1.0..120.0).contains(t)));
    let pending = raw32(197).unwrap_or(0.0);
    let uncorr = raw32(198).unwrap_or(0.0).max(raw32(187).unwrap_or(0.0));
    let realloc = raw32(5).unwrap_or(0.0);
    s.errors = opt(raw32(198).or(raw32(187)));
    if media != "hdd" {
        // Normalized value (100 = new).
        let percent = |ids: &[u8]| {
            opt(ids.iter().find_map(|id| get(*id)).map(|a| a.current as f64).filter(|v| (0.0..=100.0).contains(v)))
        };
        s.life_pct = percent(maker.life());
        s.spare_pct = percent(if maker == Maker::Intel { &[232, 170] } else { &[232] });
    }
    if let Some(unit) = maker.unit() {
        let (written, read) = if maker == Maker::Micron { (246, 0) } else { (241, 242) };
        s.written = opt(get(written).map(|a| a.raw as f64 * unit));
        s.read = opt(get(read).map(|a| a.raw as f64 * unit));
    } else if let Some(a) = get(241) {
        s.written = SensorValue::unavailable(msg::smart_unknown_unit(a.raw));
    }
    let past = |a: &&Attr| a.threshold > 0 && a.current > 0 && a.current <= a.threshold;
    // The "value" of the temperature is 100 minus the °C: past its limit, the drive is hot, not broken.
    let heat = |a: &&Attr| matches!(a.id, 190 | 194);
    let failing = attrs.iter().filter(past).any(|a| a.foretells && !heat(&a));
    let aged = attrs.iter().filter(past).any(|a| !a.foretells && !heat(&a));
    let hot = attrs.iter().filter(past).any(|a| heat(&a));
    // SSDs change worn blocks for spare ones as part of the job: the limit of the maker tells when they are too many.
    let (pending, realloc) = if media == "hdd" { (pending, realloc) } else { (0.0, 0.0) };
    let life = s.life_pct.get().unwrap_or(100.0);
    let mut why = |c: bool, m: Text| {
        if c {
            s.reasons.push(m);
        }
        c
    };
    let critical = [
        why(failing, msg::smart_failing()),
        why(uncorr > 0.0, msg::smart_uncorrectable(num(uncorr, 0))),
        why(life <= 0.0, msg::smart_life_over()),
    ]
    .contains(&true);
    let warning = [
        why(pending > 0.0, msg::smart_pending(num(pending, 0))),
        why(realloc > 0.0, msg::smart_reallocated(num(realloc, 0))),
        why(life > 0.0 && life < 20.0, msg::smart_worn()),
        why(aged, msg::smart_aged()),
        why(hot, msg::smart_temperature()),
    ]
    .contains(&true);
    s.status = if critical {
        Health::Critical
    } else if warning {
        Health::Warning
    } else {
        Health::Healthy
    };
    s
}

/// Who decided what the numbers of a SATA drive mean. The same attribute is the life that is left on one SSD and the gigabytes
/// written on another. What each one uses is in the public database of smartmontools.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Maker {
    /// Hard drives of any brand, which agree with each other.
    Hdd,
    Samsung,
    Micron,
    Intel,
    SanDisk,
    /// Controllers that many brands use.
    SiliconMotion,
    Phison,
    Kingston,
    Other,
}

impl Maker {
    fn of(model: &str, media: &str, has: impl Fn(u8) -> bool) -> Self {
        let m = model.trim().to_uppercase();
        let begins = |l: &[&str]| l.iter().any(|x| m.starts_with(x));
        let all = |l: &[u8]| l.iter().all(|id| has(*id));
        match () {
            _ if media == "hdd" => Self::Hdd,
            // The controller comes first: the brands change it without changing their name.
            _ if all(&[160, 161, 164]) => Self::SiliconMotion,
            _ if all(&[168, 170, 218, 231]) => Self::Phison,
            _ if begins(&["SAMSUNG", "MZ"]) => Self::Samsung,
            _ if begins(&["CRUCIAL", "CT", "MICRON", "MTFD"]) => Self::Micron,
            _ if begins(&["INTEL", "SOLIDIGM", "SSDSC"]) => Self::Intel,
            _ if begins(&["SANDISK", "WDC", "WD", "WESTERN DIGITAL"]) => Self::SanDisk,
            _ if begins(&["KINGSTON"]) => Self::Kingston,
            _ => Self::Other,
        }
    }

    /// Attributes whose value is the life that is left. Without one, saying nothing is better than an eternal 100%.
    fn life(self) -> &'static [u8] {
        match self {
            Self::Samsung => &[177],
            Self::Micron => &[202],
            Self::Intel => &[233],
            Self::SiliconMotion => &[169, 231],
            Self::Phison | Self::Kingston | Self::Other => &[231],
            Self::Hdd | Self::SanDisk => &[],
        }
    }

    /// Size, in bytes, of each unit of what was written. `None` when it isn't known.
    fn unit(self) -> Option<f64> {
        match self {
            Self::Hdd | Self::Samsung | Self::Micron => Some(512.0),
            Self::SanDisk | Self::Phison | Self::Kingston => Some(1_073_741_824.0),
            Self::Intel | Self::SiliconMotion => Some(33_554_432.0),
            Self::Other => None,
        }
    }
}

fn temperature(h: &Handle) -> Option<f64> {
    let mut out = [0u8; 256];
    let n = query(h, StorageDeviceTemperatureProperty, &[], &mut out)?;
    let count = read_pod::<u16>(&out, 12)? as usize;
    // 24-byte header followed by blocks of 16; the first sensor is the composite one.
    (count > 0 && n >= 40)
        .then(|| read_pod::<i16>(&out, 26).map(f64::from))
        .flatten()
        .filter(|t| *t > 0.0 && *t < 120.0)
}

/// Windows' own health summary: it has no numbers, but it exists without Administrator.
fn windows_health(index: u32, wmi: &Wmi) -> Option<(Health, Vec<Text>)> {
    let q = format!("SELECT HealthStatus FROM MSFT_PhysicalDisk WHERE DeviceId='{index}'");
    let r = wmi.query(r"ROOT\Microsoft\Windows\Storage", &q).ok()?;
    match r.first()?.int("HealthStatus")? {
        0 => Some((Health::Healthy, vec![])),
        1 => Some((Health::Warning, vec![msg::smart_windows_warning()])),
        2 => Some((Health::Critical, vec![msg::smart_windows_unhealthy()])),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::shake;

    fn nvme(f: impl FnOnce(&mut NvmeLog)) -> Smart {
        let mut b = [0u8; 512];
        b[1..3].copy_from_slice(&316u16.to_le_bytes());
        b[3] = 100;
        b[4] = 10;
        b[5] = 3;
        b[48..64].copy_from_slice(&2_000_000u128.to_le_bytes());
        b[128..144].copy_from_slice(&1234u128.to_le_bytes());
        f(&mut b);
        parse_nvme(&b)
    }

    #[test]
    fn healthy_nvme() {
        let s = nvme(|_| {});
        assert_eq!(s.status, Health::Healthy);
        assert_eq!(s.life_pct, SensorValue::of(97.0));
        assert_eq!(s.temp, SensorValue::of(43.0));
        assert_eq!(s.written, SensorValue::of(1.024e12));
        assert_eq!(s.hours, SensorValue::of(1234.0));
        assert!(s.reasons.is_empty());
    }

    #[test]
    fn nvme_with_problems() {
        let s = nvme(|b| b[5] = 85);
        assert_eq!(s.status, Health::Warning);
        let s = nvme(|b| b[0] = 0x08);
        assert_eq!(s.status, Health::Critical);
        assert_eq!(s.reasons.len(), 1);
        let s = nvme(|b| b[5] = 130);
        assert_eq!((s.status, s.life_pct), (Health::Critical, SensorValue::of(0.0)));
    }

    fn ata(attrs: &[(u8, u8, u64)]) -> Vec<u8> {
        let mut d = vec![0u8; 512];
        for (i, (id, cur, raw)) in attrs.iter().enumerate() {
            let o = 2 + i * 12;
            d[o] = *id;
            // Drives mark the ones that foretell a failure, such as the reallocated sectors.
            d[o + 1] = u8::from(matches!(id, 1 | 3 | 5 | 10));
            d[o + 3] = *cur;
            d[o + 4] = *cur;
            d[o + 5..o + 11].copy_from_slice(&raw.to_le_bytes()[..6]);
        }
        d
    }

    #[test]
    fn ata_ssd_and_hdd() {
        let d = ata(&[(9, 99, 4000), (194, 60, 0x0014_0000_0028), (177, 92, 80), (241, 99, 1 << 31), (5, 100, 0)]);
        let s = parse_ata(&d, &[], "Samsung SSD 860 EVO", "ssd");
        assert_eq!(s.status, Health::Healthy);
        assert_eq!(s.life_pct, SensorValue::of(92.0));
        assert_eq!(s.temp, SensorValue::of(40.0));
        assert_eq!(s.written, SensorValue::of((1u64 << 40) as f64));
        let d = ata(&[(5, 90, 12), (197, 100, 3), (9, 50, 40000)]);
        let s = parse_ata(&d, &[], "WDC WD10EZEX", "hdd");
        assert_eq!(s.status, Health::Warning);
        assert_eq!(s.reasons.len(), 2);
        assert_eq!(s.life_pct, SensorValue::Unsupported);
    }

    #[test]
    fn ata_limit_of_the_manufacturer() {
        let d = ata(&[(5, 10, 900)]);
        let mut th = vec![0u8; 512];
        th[2] = 5;
        th[3] = 36;
        assert_eq!(parse_ata(&d, &th, "ST1000", "hdd").status, Health::Critical);
    }

    /// The normalized value of the gigabytes written, or of a counter of errors, is 100 on the first and on the last day.
    #[test]
    fn a_counter_that_never_moves_is_not_the_life_of_the_ssd() {
        let life = |model: &str, attrs: &[(u8, u8, u64)]| parse_ata(&ata(attrs), &[], model, "ssd").life_pct.get();
        // WD Blue and SanDisk: 233 is what was written to the memory chips.
        let wd = [(230, 1, 0x26_0014_0026), (233, 100, 9000), (241, 253, 7000)];
        assert_eq!(life("WDC WDS500G2B0A-00SM50", &wd), None);
        assert_eq!(life("SanDisk SSD PLUS 480GB", &wd), None);
        // Samsung for servers: 202 is another thing, and the wear is in 177.
        assert_eq!(life("SAMSUNG MZ7LH480HAHQ", &[(177, 88, 90), (202, 100, 0)]), Some(88.0));
        // Silicon Motion, inside many brands: 177 stays at 100 and 169 tells the life.
        let smi = [(160, 100, 0), (161, 100, 80), (164, 100, 900), (169, 71, 71), (177, 100, 0), (241, 100, 64)];
        assert_eq!(life("ADATA SU800", &smi), Some(71.0));
        assert_eq!(life("CT500MX500SSD1", &[(173, 97, 40), (202, 93, 7)]), Some(93.0));
        assert_eq!(life("INTEL SSDSC2KW512G8", &[(170, 100, 0), (233, 96, 0)]), Some(96.0));
        assert_eq!(life("KINGSTON SA400S37240G", &[(231, 64, 64), (233, 100, 5000)]), Some(64.0));
        assert_eq!(life("Generic", &[(173, 100, 40), (177, 100, 0), (233, 100, 5000)]), None);
    }

    #[test]
    fn the_total_written_uses_the_unit_of_who_made_the_drive() {
        const TB: f64 = 1e12;
        let tb = |model: &str, media, attrs: &[(u8, u8, u64)]| {
            parse_ata(&ata(attrs), &[], model, media).written.get().map(|b| (b / TB * 100.0).round() / 100.0)
        };
        // "BURST" and "BIOSTAR" have an "ST" in the middle, which is how the models of Seagate begin.
        let phison = [(168, 100, 0), (170, 100, 0), (218, 100, 0), (231, 95, 95), (241, 100, 12_000)];
        assert_eq!(tb("Patriot Burst", "ssd", &phison), Some(12.88));
        assert_eq!(tb("BIOSTAR S100", "ssd", &[(241, 100, 12_000)]), None);
        // 246 only counts sectors on the ones of Micron.
        assert_eq!(tb("CT500MX500SSD1", "ssd", &[(246, 100, 20_000_000_000)]), Some(10.24));
        let smi = [(160, 100, 0), (161, 100, 80), (164, 100, 900), (241, 100, 300_000), (246, 100, 5)];
        assert_eq!(tb("KINGSTON SKC600512G", "ssd", &smi), Some(10.07));
        // Hard drives of any brand count sectors.
        assert_eq!(tb("ST2000DM008-2FR102", "hdd", &[(241, 100, 20_000_000_000)]), Some(10.24));
        assert_eq!(tb("TOSHIBA DT01ACA100", "hdd", &[(241, 100, 20_000_000_000)]), Some(10.24));
        assert_eq!(tb("TOSHIBA THNSNK256GVN8", "ssd", &[(241, 100, 20_000)]), None);
    }

    /// A flag of the attribute tells a failure that is coming from a part that passed its age.
    #[test]
    fn heat_and_age_are_not_a_failure() {
        let with = |id: u8, current: u8, threshold: u8, prefail: bool| {
            let mut d = ata(&[(id, current, 0)]);
            d[3] = u8::from(prefail);
            let mut th = vec![0u8; 512];
            (th[2], th[3]) = (id, threshold);
            let s = parse_ata(&d, &th, "ST2000DM008", "hdd");
            (s.status, s.reasons.first().cloned())
        };
        assert_eq!(with(5, 10, 36, true), (Health::Critical, Some(msg::smart_failing())));
        assert_eq!(with(9, 1, 5, false), (Health::Warning, Some(msg::smart_aged())));
        // A Seagate at 57 °C: 100 - 57 = 43, below the 45 of the limit.
        assert_eq!(with(190, 43, 45, false), (Health::Warning, Some(msg::smart_temperature())));
        assert_eq!(with(5, 100, 36, true), (Health::Healthy, None));
    }

    /// SSDs trade worn blocks for spare ones all the time, and the MX500 is known for a pending sector that comes and goes.
    #[test]
    fn replaced_blocks_of_an_ssd_are_not_an_alarm() {
        let attrs = [(5, 100, 4), (197, 100, 1), (202, 95, 5)];
        assert_eq!(parse_ata(&ata(&attrs), &[], "CT500MX500SSD1", "ssd").status, Health::Healthy);
        assert_eq!(parse_ata(&ata(&attrs[..2]), &[], "WDC WD10EZEX", "hdd").status, Health::Warning);
    }

    #[test]
    fn an_unknown_unit_does_not_become_a_number() {
        let s = parse_ata(&ata(&[(241, 100, 77)]), &[], "XPTO GENERICO", "ssd");
        assert!(matches!(s.written, SensorValue::Unavailable(ref m) if m.has("77")));
    }

    #[test]
    fn swapped_ata_serial() {
        let hex: String = "BADC".bytes().chain([b' '; 12]).map(|b| format!("{b:02X}")).collect();
        assert_eq!(decode_serial(&hex), "ABCD");
        assert_eq!(decode_serial("50026B7282A1B2C3"), "50026B7282A1B2C3");
    }

    #[test]
    fn real_volumes() {
        let v = volumes();
        assert!(v.iter().any(|v| v.letter == "C:"));
        assert!(v.iter().all(|v| v.free <= v.total));
    }

    #[test]
    fn a_damaged_answer_of_the_drive_stops_nothing() {
        let mut b = vec![0u8; 40];
        for (at, text) in
            [(12, "WDC\0"), (16, "WD10EZEX\0"), (20, "01.0\0"), (24, "4457432d5743414330303030303030304142\0")]
        {
            let here = (b.len() as u32).to_le_bytes();
            b[at..at + 4].copy_from_slice(&here);
            b.extend(text.bytes());
        }
        assert_eq!(parse_descriptor(&b, 0).unwrap().model, "WDC WD10EZEX");
        shake::bytes(&b, |b| drop(parse_descriptor(b, 0)));
        shake::text("4457432d5743414330303030303030304142", |s| drop(decode_serial(s)));
        let mut log = [0u8; 512];
        (log[1], log[3], log[5], log[48], log[128]) = (44, 100, 3, 9, 7);
        shake::bytes(&log, |b| drop(b.try_into().map(parse_nvme)));
        let attrs = ata(&[(9, 99, 4000), (194, 60, 0x0014_0000_0028), (177, 92, 80), (241, 99, 1 << 31), (5, 100, 0)]);
        shake::bytes(&attrs, |b| drop((parse_ata(b, &attrs, "ST1000", "hdd"), parse_ata(&attrs, b, "ST1000", "ssd"))));
    }
}
