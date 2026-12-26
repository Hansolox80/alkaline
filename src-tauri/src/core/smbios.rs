//! SMBIOS table: motherboard, BIOS, RAM modules and slots. Read without Administrator and without WMI.

use super::win::read_pod;
use crate::i18n::{Key, Text};
use serde::Serialize;
use std::collections::BTreeMap;
use windows::Win32::System::SystemInformation::{GetSystemFirmwareTable, RSMB};

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Smbios {
    pub version: String,
    pub bios_vendor: Option<String>,
    pub bios_version: Option<String>,
    pub bios_date: Option<String>,
    pub system_maker: Option<String>,
    pub system_product: Option<String>,
    pub system_serial: Option<String>,
    pub board_maker: Option<String>,
    pub board_product: Option<String>,
    pub board_version: Option<String>,
    pub board_serial: Option<String>,
    pub chassis: Option<Key>,
    pub is_portable: bool,
    pub cpu_socket: Option<String>,
    pub cpu_max_mhz: Option<u32>,
    pub memory: Vec<Dimm>,
    /// Maximum supported capacity, in bytes.
    pub memory_max: Option<u64>,
    pub slots: Vec<Slot>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Dimm {
    pub slot: String,
    pub bank: String,
    /// `None` = empty slot.
    pub size: Option<u64>,
    pub kind: Option<&'static str>,
    pub form: Option<Text>,
    /// Nominal speed reported by the BIOS, in MT/s.
    pub speed: Option<u32>,
    pub configured: Option<u32>,
    pub voltage: Option<f64>,
    pub manufacturer: Option<String>,
    pub part: Option<String>,
    pub serial: Option<String>,
    pub rank: Option<u8>,
    /// Memory controller and letter of the channel. Several BIOSes start again from A on each controller.
    #[serde(skip)]
    pub channel: Option<(u8, char)>,
    /// Data width, in bits: 64 on a module, 16 or 32 on the chips soldered to the motherboard.
    #[serde(skip)]
    pub width: Option<u16>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Slot {
    pub name: String,
    pub kind: Text,
    pub in_use: Option<bool>,
    pub bus: Option<u32>,
    pub device: Option<u32>,
}

pub fn read() -> Smbios {
    unsafe {
        let n = GetSystemFirmwareTable(RSMB, 0, None);
        if n == 0 {
            return Smbios::default();
        }
        let mut buf = vec![0u8; n as usize];
        let n = GetSystemFirmwareTable(RSMB, 0, Some(&mut buf));
        buf.truncate(n as usize);
        parse(&buf)
    }
}

struct Table<'a> {
    kind: u8,
    data: &'a [u8],
    strings: Vec<String>,
}

impl Table<'_> {
    fn u8(&self, o: usize) -> Option<u8> {
        self.data.get(o).copied()
    }
    fn u16(&self, o: usize) -> Option<u16> {
        read_pod::<u16>(self.data, o)
    }
    fn u32(&self, o: usize) -> Option<u32> {
        read_pod::<u32>(self.data, o)
    }
    fn text(&self, o: usize) -> Option<String> {
        let i = self.u8(o)? as usize;
        let s = self.strings.get(i.checked_sub(1)?)?.trim();
        // Factory texts that mean "empty".
        let l = s.to_lowercase();
        let junk = [
            "to be filled by o.e.m.",
            "default string",
            "not specified",
            "none",
            "unknown",
            "system product name",
            "system manufacturer",
            "system version",
            "system serial number",
            "o.e.m.",
            "n/a",
            "not provided",
            "[empty]",
        ];
        (!s.is_empty() && !junk.contains(&l.as_str())).then(|| s.to_string())
    }
}

/// `raw` starts with the 8-byte RawSMBIOSData header.
pub fn parse(raw: &[u8]) -> Smbios {
    let mut out = Smbios::default();
    if raw.len() < 8 {
        return out;
    }
    out.version = format!("{}.{}", raw[1], raw[2]);
    let len = read_pod::<u32>(raw, 4).unwrap_or(0) as usize;
    let data = &raw[8..raw.len().min(8 + len)];
    for t in tables(data) {
        match t.kind {
            0 => {
                out.bios_vendor = t.text(4);
                out.bios_version = t.text(5);
                out.bios_date = t.text(8).map(|d| iso_date(&d));
            }
            1 => {
                out.system_maker = t.text(4);
                out.system_product = t.text(5);
                out.system_serial = t.text(7);
            }
            // Laptops and servers may have several; the first one with a name counts.
            2 if out.board_product.is_none() => {
                out.board_maker = t.text(4);
                out.board_product = t.text(5);
                out.board_version = t.text(6);
                out.board_serial = t.text(7);
            }
            3 => {
                let c = t.u8(5).unwrap_or(0) & 0x7F;
                out.is_portable = matches!(c, 8..=11 | 14 | 30..=32);
                out.chassis = chassis(c);
            }
            4 if out.cpu_socket.is_none() => {
                out.cpu_socket = t.text(4);
                out.cpu_max_mhz = t.u16(0x14).filter(|v| *v > 0).map(u32::from);
            }
            9 => out.slots.push(slot(&t)),
            16 if t.u8(5) == Some(3) => {
                out.memory_max = match t.u32(7) {
                    Some(0x8000_0000) => read_pod::<u64>(t.data, 0x0F),
                    Some(kb) if kb > 0 => Some(kb as u64 * 1024),
                    _ => None,
                };
            }
            17 => out.memory.push(dimm(&t)),
            _ => {}
        }
    }
    out
}

fn tables(mut d: &[u8]) -> Vec<Table<'_>> {
    let mut out = vec![];
    while d.len() >= 4 {
        let (kind, len) = (d[0], d[1] as usize);
        if len < 4 || len > d.len() {
            break;
        }
        let body = &d[..len];
        let tail = &d[len..];
        // The strings area ends with two zeros.
        let Some(end) = tail.windows(2).position(|w| w == [0, 0]) else {
            break;
        };
        let strings = tail[..end].split(|b| *b == 0).map(|s| s.iter().map(|b| *b as char).collect()).collect();
        out.push(Table { kind, data: body, strings });
        if kind == 127 {
            break;
        }
        d = &tail[end + 2..];
    }
    out
}

/// "04/27/2023" → "2023-04-27"
fn iso_date(d: &str) -> String {
    let p: Vec<&str> = d.split('/').collect();
    match p[..] {
        [m, day, y] if y.len() == 4 => format!("{y}-{m:0>2}-{day:0>2}"),
        _ => d.to_string(),
    }
}

fn chassis(c: u8) -> Option<Key> {
    Some(match c {
        3..=5 => Key::chassis_desktop,
        6 | 7 => Key::chassis_tower,
        8..=10 | 14 => Key::chassis_laptop,
        11 => Key::chassis_handheld,
        13 => Key::chassis_all_in_one,
        17 | 23 => Key::chassis_server,
        30 => Key::chassis_tablet,
        31 => Key::chassis_convertible,
        32 => Key::chassis_detachable,
        35 => Key::chassis_mini,
        _ => return None,
    })
}

fn dimm(t: &Table) -> Dimm {
    let size = match t.u16(0x0C) {
        None | Some(0) | Some(0xFFFF) => None,
        Some(0x7FFF) => t.u32(0x1C).map(|mb| (mb as u64 & 0x7FFF_FFFF) << 20),
        Some(v) if v & 0x8000 != 0 => Some(((v & 0x7FFF) as u64) << 10),
        Some(v) => Some((v as u64) << 20),
    };
    // 0xFFFF points to the extended 32-bit field (SMBIOS 3.3+).
    let speed = |o: usize, ext: usize| match t.u16(o)? {
        0 => None,
        0xFFFF => t.u32(ext).map(|v| v & 0x7FFF_FFFF).filter(|v| *v > 0),
        v => Some(v as u32),
    };
    let slot = t.text(0x10).unwrap_or_else(|| "Slot".into());
    let bank = t.text(0x11).unwrap_or_default();
    Dimm {
        channel: channel_of(&slot, &bank),
        kind: match t.u8(0x12) {
            Some(0x14) => Some("DDR2"),
            Some(0x18) => Some("DDR3"),
            Some(0x1A) => Some("DDR4"),
            Some(0x1D) => Some("LPDDR3"),
            Some(0x1E) => Some("LPDDR4"),
            Some(0x22) => Some("DDR5"),
            Some(0x23) => Some("LPDDR5"),
            _ => None,
        },
        form: match t.u8(0x0E) {
            Some(0x09) => Some(Text::plain("DIMM")),
            Some(0x0B) => Some(Key::ram_soldered.into()),
            Some(0x0D) => Some(Text::plain("SODIMM")),
            _ => None,
        },
        speed: speed(0x15, 0x54),
        configured: speed(0x20, 0x58),
        voltage: t.u16(0x26).filter(|v| *v > 0).map(|v| v as f64 / 1000.0),
        manufacturer: t.text(0x17).map(|m| maker(&m)),
        part: t.text(0x1A),
        serial: t.text(0x18).filter(|s| s.chars().any(|c| c != '0')),
        rank: t.u8(0x1B).map(|v| v & 0xF).filter(|v| *v > 0),
        width: t.u16(0x0A).filter(|v| (1..=128).contains(v)),
        size,
        slot,
        bank,
    }
}

/// Maker and model, without repeating the maker when the model already starts with it ("Alienware m15 R6").
pub fn full_name(maker: &Option<String>, model: &Option<String>) -> Option<String> {
    match (maker, model) {
        (Some(a), Some(b)) => {
            let repeated = b.get(..a.len()).is_some_and(|s| s.eq_ignore_ascii_case(a))
                && !b[a.len()..].starts_with(char::is_alphanumeric);
            Some(if repeated { b.clone() } else { format!("{a} {b}") })
        }
        (a, b) => a.clone().or_else(|| b.clone()),
    }
}

/// Some module manufacturers write the JEDEC code instead of the name.
fn maker(m: &str) -> String {
    let code = m.trim_start_matches("0x").to_uppercase();
    let known = match code.get(..4).unwrap_or(&code) {
        "80CE" | "CE00" => "Samsung",
        "80AD" | "AD00" => "SK hynix",
        "802C" | "2C00" => "Micron",
        "0198" | "9801" => "Kingston",
        "029E" | "9E02" => "Corsair",
        "04CD" | "CD04" => "G.Skill",
        "859B" | "9B85" => "Crucial",
        "04CB" | "CB04" => "ADATA",
        "830B" | "0B83" => "Nanya",
        "04EF" | "EF04" => "Team Group",
        "0502" | "0205" => "Patriot",
        _ => return m.to_string(),
    };
    if code.chars().all(|c| c.is_ascii_hexdigit()) {
        known.into()
    } else {
        m.to_string()
    }
}

/// Finds the controller and the channel from names such as "ChannelA-DIMM0", "DIMM_B2", "P0 CHANNEL B" or
/// "Controller1-ChannelA-DIMM0". Without a number before the channel, the controller is 0.
fn channel_of(slot: &str, bank: &str) -> Option<(u8, char)> {
    for s in [slot, bank] {
        let u = s.to_uppercase();
        for key in ["CHANNEL", "CHAN", "DIMM"] {
            let mut from = 0;
            while let Some(i) = u[from..].find(key) {
                let rest = u[from + i + key.len()..].trim_start_matches([' ', '_', '-']);
                let mut c = rest.chars();
                if let (Some(ch @ 'A'..='H'), next) = (c.next(), c.next()) {
                    if next.is_none_or(|n| !n.is_ascii_alphabetic()) {
                        let before = u[..from + i].trim_end_matches([' ', '_', '-']);
                        let digits = before.len() - before.trim_end_matches(|c: char| c.is_ascii_digit()).len();
                        return Some((before[before.len() - digits..].parse().unwrap_or(0), ch));
                    }
                }
                from += i + key.len();
            }
        }
    }
    None
}

fn slot(t: &Table) -> Slot {
    let kind = t.u8(5).unwrap_or(0);
    let bus = t.u8(0x0F).filter(|v| *v != 0xFF);
    Slot {
        name: t.text(4).unwrap_or_else(|| "Slot".into()),
        kind: slot_kind(kind),
        in_use: match t.u8(7) {
            Some(3) => Some(false),
            Some(4) => Some(true),
            _ => None,
        },
        bus: bus.map(u32::from),
        device: bus.and(t.u8(0x10)).map(|v| v as u32 >> 3),
    }
}

fn slot_kind(k: u8) -> Text {
    let lanes = |base: u8, gen: &str| {
        let w = ["", " x1", " x2", " x4", " x8", " x16"];
        Text::plain(format!("PCIe{gen}{}", w.get((k - base) as usize).unwrap_or(&"")))
    };
    match k {
        0x06 => Text::plain("PCI"),
        0x14..=0x17 => Text::plain("M.2"),
        0xA5..=0xAA => lanes(0xA5, ""),
        0xAB..=0xB0 => lanes(0xAB, " 2.0"),
        0xB1..=0xB6 => lanes(0xB1, " 3.0"),
        0xB8..=0xBD => lanes(0xB8, " 4.0"),
        0xBE..=0xC3 => lanes(0xBE, " 5.0"),
        _ => Key::other.into(),
    }
}

/// How the RAM runs, deduced from what the BIOS publishes: no field of the table says "XMP is on".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RamMode {
    /// Below the speed that the kit advertises: the profile is off.
    Base,
    /// At the speed of the kit, which is a standard one and needs no profile.
    Rated,
    /// Above the standard speed or voltage of its generation. Only a profile (XMP, EXPO) or an overclock does that.
    Profile,
}

impl Smbios {
    /// Memory modules, without the empty slots.
    pub fn sticks(&self) -> impl Iterator<Item = &Dimm> {
        self.memory.iter().filter(|m| m.size.is_some())
    }

    /// Low-power memory: always soldered next to the CPU, at the speed chosen by the maker of the PC.
    pub fn ram_is_low_power(&self) -> bool {
        self.sticks().find_map(|m| m.kind).is_some_and(|k| k.starts_with("LP"))
    }

    pub fn ram_mode(&self) -> Option<RamMode> {
        let (current, rated) = self.ram_speed()?;
        if self.ram_is_low_power() {
            return Some(RamMode::Rated);
        }
        if (current as f64) < rated as f64 * 0.97 {
            return Some(RamMode::Base);
        }
        // Fastest standard speed (JEDEC) and standard voltage of each generation.
        let (speed, volts) = match self.sticks().find_map(|m| m.kind) {
            Some("DDR3") => (2133, 1.5),
            Some("DDR4") => (3200, 1.2),
            Some("DDR5") => (6400, 1.1),
            _ => return Some(RamMode::Rated),
        };
        let raised = self.sticks().filter_map(|m| m.voltage).any(|v| v > volts + 0.04);
        Some(if current > speed || raised { RamMode::Profile } else { RamMode::Rated })
    }

    /// Channels of 64 bits in use, as in the specifications of the CPU. The soldered chips have narrower ones, which
    /// count by their width. Only reported when every module has its channel identified by the name of the slot.
    pub fn ram_channels(&self) -> Option<u32> {
        let mut widths = BTreeMap::new();
        for m in self.sticks() {
            widths.insert(m.channel?, m.width.or((!self.ram_is_low_power()).then_some(64))?);
        }
        let bits: u32 = widths.values().map(|w| u32::from(*w)).sum();
        (bits > 0).then(|| bits.div_ceil(64))
    }

    /// "2×8 GB DDR4 · 3200 MT/s", as in the card of the Overview.
    pub fn ram_kit(&self) -> Option<String> {
        let mut sizes: Vec<u64> = self.memory.iter().filter_map(|m| m.size).map(|b| b >> 30).collect();
        let kind = self.memory.iter().find_map(|m| m.kind);
        // The chips soldered to the motherboard show up as many small modules that nobody can count or replace.
        if self.ram_is_low_power() {
            sizes = vec![sizes.iter().sum()];
        }
        sizes.sort_by(|a, b| b.cmp(a));
        let kit: Vec<String> = sizes
            .chunk_by(|a, b| a == b)
            .map(|c| if c.len() > 1 { format!("{}×{} GB", c.len(), c[0]) } else { format!("{} GB", c[0]) })
            .collect();
        let name = [kit.join(" + ").as_str(), kind.unwrap_or_default()].join(" ").trim().to_string();
        let speed = self.ram_speed().map(|(now, _)| format!(" · {now} MT/s"));
        (!kit.is_empty()).then(|| name + &speed.unwrap_or_default())
    }

    /// `(in use, nominal)` in MT/s. The nominal one is the higher of what the BIOS reports and what the kit's part
    /// number advertises.
    pub fn ram_speed(&self) -> Option<(u32, u32)> {
        let nominal = self.sticks().filter_map(|m| m.speed).max();
        let kit = self.sticks().filter_map(|m| m.part.as_deref().and_then(rated_from_part)).min();
        let cur = self.sticks().filter_map(|m| m.configured).min()?;
        let rated = nominal.max(kit)?;
        // Old BIOSes report the clock (MHz) instead of the rate (MT/s), which is twice as much.
        let cur = if cur * 2 == rated || cur * 2 + 1 == rated { cur * 2 } else { cur };
        Some((cur, rated))
    }
}

/// Speed advertised in the kit's part number ("CMK32GX4M2B3200C16" → 3200). XMP/EXPO kits carry the speed of the
/// profile in the name, while the BIOS usually reports only the JEDEC base.
pub fn rated_from_part(part: &str) -> Option<u32> {
    let p = part.to_uppercase();
    let b = p.as_bytes();
    let ok = |v: u32| {
        const S: &[u32] = &[
            2133, 2400, 2666, 2800, 2933, 3000, 3200, 3333, 3400, 3466, 3600, 3733, 3800, 3866, 4000, 4133, 4266, 4400,
            4600, 4800, 5000, 5200, 5333, 5600, 5800, 6000, 6200, 6400, 6600, 6800, 7000, 7200, 7400, 7600, 7800, 8000,
            8200, 8400, 8533, 8800, 9000, 9200, 9600,
        ];
        S.contains(&v).then_some(v)
    };
    // Kingston Fury: KF432C16, KF560C36 → generation + hundreds
    if let Some(r) = p.strip_prefix("KF4").or_else(|| p.strip_prefix("KF5")) {
        if let Some(v) = r.get(..2).and_then(|x| x.parse::<u32>().ok()) {
            return ok(v * 100).or_else(|| ok(v * 100 + 66)).or_else(|| ok(v * 100 + 33));
        }
    }
    // Crucial: CT16G48C40U5, BL8G32C16U4B, CP32G60C36U5B
    if ["CT", "BL", "CP"].iter().any(|x| p.starts_with(x)) {
        if let Some(i) = p.find('G') {
            if let Some(v) = p.get(i + 1..i + 3).and_then(|x| x.parse::<u32>().ok()) {
                return ok(v * 100).or_else(|| ok(v * 100 + 66)).or_else(|| ok(v * 100 + 33));
            }
        }
    }
    // Other brands: the first block of digits that starts with a known speed.
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let end = (i..b.len()).find(|j| !b[*j].is_ascii_digit()).unwrap_or(b.len());
            if end - i >= 4 {
                if let Some(v) = p[i..i + 4].parse().ok().and_then(ok) {
                    return Some(v);
                }
            }
            i = end;
        } else {
            i += 1;
        }
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::core::shake;

    fn table(kind: u8, body: &[(usize, &[u8])], len: usize, strings: &[&str]) -> Vec<u8> {
        let mut t = vec![0u8; len];
        t[0] = kind;
        t[1] = len as u8;
        for (o, b) in body {
            t[*o..*o + b.len()].copy_from_slice(b);
        }
        for s in strings {
            t.extend(s.bytes());
            t.push(0);
        }
        if strings.is_empty() {
            t.push(0);
        }
        t.push(0);
        t
    }

    pub fn raw(tables: &[Vec<u8>]) -> Vec<u8> {
        let d: Vec<u8> = tables.concat();
        let mut r = vec![0, 3, 4, 0];
        r.extend((d.len() as u32).to_le_bytes());
        r.extend(d);
        r
    }

    #[test]
    fn the_maker_is_not_repeated() {
        let n = |a: &str, b: &str| {
            let o = |s: &str| (!s.is_empty()).then(|| s.to_string());
            full_name(&o(a), &o(b)).unwrap_or_default()
        };
        assert_eq!(n("Alienware", "Alienware m15 R6"), "Alienware m15 R6");
        assert_eq!(n("ASUS", "Asus PRIME B550"), "Asus PRIME B550");
        assert_eq!(n("Dell Inc.", "XPS 15"), "Dell Inc. XPS 15");
        assert_eq!(n("HP", "HPE Server"), "HP HPE Server");
        assert_eq!((n("", "X570"), n("MSI", ""), n("", "")), ("X570".into(), "MSI".into(), String::new()));
    }

    #[test]
    fn reads_bios_board_and_memory() {
        let r = raw(&[
            table(0, &[(4, &[1]), (5, &[2]), (8, &[3])], 0x18, &["ACME", "1.24.0", "04/07/2023"]),
            table(3, &[(5, &[0x8A])], 0x15, &[]),
            table(
                17,
                &[
                    (0x0C, &8192u16.to_le_bytes()),
                    (0x0E, &[0x0D]),
                    (0x10, &[1]),
                    (0x11, &[2]),
                    (0x12, &[0x1A]),
                    (0x15, &3200u16.to_le_bytes()),
                    (0x17, &[3]),
                    (0x1A, &[4]),
                    (0x20, &2933u16.to_le_bytes()),
                    (0x26, &1200u16.to_le_bytes()),
                ],
                0x28,
                &["DIMM A", "BANK 0", "80CE000080CE", "AL1P32NC8T2-B91S"],
            ),
            table(17, &[(0x10, &[1])], 0x28, &["ChannelB-DIMM0"]),
            table(127, &[], 4, &[]),
        ]);
        let s = parse(&r);
        assert_eq!(s.version, "3.4");
        assert_eq!(s.bios_date.as_deref(), Some("2023-04-07"));
        assert!(s.is_portable);
        assert_eq!(s.memory.len(), 2);
        let m = &s.memory[0];
        assert_eq!(m.size, Some(8 << 30));
        assert_eq!((m.kind, m.speed, m.configured), (Some("DDR4"), Some(3200), Some(2933)));
        assert_eq!(m.voltage, Some(1.2));
        assert_eq!(m.manufacturer.as_deref(), Some("Samsung"));
        assert_eq!(m.channel, Some((0, 'A')));
        assert_eq!(s.memory[1].size, None);
        assert_eq!(s.memory[1].channel, Some((0, 'B')));
    }

    #[test]
    fn extended_size_and_speed() {
        let mut t = vec![
            (0x0C, 0x7FFFu16.to_le_bytes().to_vec()),
            (0x1C, 49152u32.to_le_bytes().to_vec()),
            (0x15, 0xFFFFu16.to_le_bytes().to_vec()),
            (0x54, 70000u32.to_le_bytes().to_vec()),
        ];
        t.push((0x12, vec![0x22]));
        let b: Vec<(usize, &[u8])> = t.iter().map(|(o, v)| (*o, v.as_slice())).collect();
        let s = parse(&raw(&[table(17, &b, 0x5C, &[])]));
        assert_eq!(s.memory[0].size, Some(48 << 30));
        assert_eq!(s.memory[0].speed, Some(70000));
        assert_eq!(s.memory[0].configured, None);
    }

    #[test]
    fn damaged_tables_stop_nothing() {
        let r = raw(&[
            table(0, &[(4, &[1]), (5, &[2]), (8, &[3])], 0x18, &["ACME", "1.24.0", "04/07/2023"]),
            table(3, &[(5, &[0x8A])], 0x15, &[]),
            table(4, &[(4, &[1]), (0x14, &4600u16.to_le_bytes())], 0x30, &["U3E1"]),
            table(9, &[(4, &[1]), (5, &[0xB6, 0x0D, 4])], 0x11, &["J3700"]),
            table(
                16,
                &[(5, &[3]), (7, &0x8000_0000u32.to_le_bytes()), (0x0F, &(64u64 << 30).to_le_bytes())],
                0x17,
                &[],
            ),
            table(17, &[(0x0C, &0x7FFFu16.to_le_bytes()), (0x10, &[1]), (0x1C, &32768u32.to_le_bytes())], 0x28, &["X"]),
            table(127, &[], 4, &[]),
        ]);
        assert_eq!(parse(&r).memory_max, Some(64 << 30));
        shake::bytes(&r, |b| drop(parse(b)));
        // Names written by whoever made the module.
        for name in ["CT16G48C40U5", "F5-6000J3038F16GX2-TZ5RK", "KF560C36BBE2-16", "CMK32GX5M2B5600C36"] {
            shake::text(name, |s| drop((rated_from_part(s), maker(s))));
        }
        shake::text("Controller1-ChannelA-DIMM0", |s| {
            assert!(channel_of(s, s).is_none_or(|c| c.1.is_ascii_uppercase()))
        });
        shake::text("04/07/2023", |s| drop(iso_date(s)));
    }

    #[test]
    fn the_mode_of_the_ram_is_deduced_without_guessing() {
        let mode = |kind, speed, configured, volts, part: &str| {
            let dimm = Dimm {
                size: Some(8 << 30),
                kind: Some(kind),
                speed: Some(speed),
                configured: Some(configured),
                voltage: Some(volts),
                part: Some(part.into()),
                ..Default::default()
            };
            Smbios { memory: vec![dimm, Dimm::default()], ..Default::default() }.ram_mode()
        };
        // The kit advertises 3600 and runs at 2133: the profile is off.
        assert_eq!(mode("DDR4", 2133, 2133, 1.2, "F4-3600C16-8GTZNC"), Some(RamMode::Base));
        assert_eq!(mode("DDR4", 3600, 3600, 1.35, "F4-3600C16-8GTZNC"), Some(RamMode::Profile));
        // Many BIOSes always report the standard voltage: the speed alone is enough.
        assert_eq!(mode("DDR4", 3600, 3600, 1.2, "F4-3600C16-8GTZNC"), Some(RamMode::Profile));
        assert_eq!(mode("DDR4", 3200, 3200, 1.2, "AL1P32NC8T2-B91S"), Some(RamMode::Rated));
        assert_eq!(mode("DDR4", 3200, 3200, 1.35, "CMK32GX4M2B3200C16"), Some(RamMode::Profile));
        assert_eq!(mode("DDR5", 6000, 6000, 1.35, "F5-6000J3038F16G"), Some(RamMode::Profile));
        assert_eq!(mode("DDR5", 5600, 5600, 1.1, ""), Some(RamMode::Rated));
        assert_eq!(mode("LPDDR5", 6400, 6400, 0.5, ""), Some(RamMode::Rated));
        // The maker chose the speed of the soldered chips, and nobody can turn a profile on.
        assert_eq!(mode("LPDDR5", 6400, 5200, 0.5, ""), Some(RamMode::Rated));
        assert_eq!(Smbios::default().ram_mode(), None);
    }

    /// Names published by the BIOS of real PCs, with the data width of each device in bits.
    #[test]
    fn channels_are_counted_like_the_maker_of_the_cpu_does() {
        let count = |kind, bits: u16, names: &[(&str, &str)]| {
            let memory = names.iter().map(|(slot, bank)| Dimm {
                size: Some(8 << 30),
                kind: Some(kind),
                width: Some(bits),
                channel: channel_of(slot, bank),
                ..Default::default()
            });
            Smbios { memory: memory.collect(), ..Default::default() }.ram_channels()
        };
        // Intel since Tiger Lake: each controller calls its first channel A.
        let two = [("Controller0-ChannelA-DIMM0", "BANK 0"), ("Controller1-ChannelA-DIMM0", "BANK 0")];
        assert_eq!(count("DDR5", 64, &two), Some(2));
        assert_eq!(count("DDR4", 64, &two[..1]), Some(1));
        assert_eq!(count("DDR5", 64, &[("DIMM 1", "P0 CHANNEL A"), ("DIMM 1", "P0 CHANNEL B")]), Some(2));
        assert_eq!(count("DDR4", 64, &[("DIMM_A1", ""), ("DIMM_A2", "")]), Some(1));
        assert_eq!(count("DDR4", 64, &[("DIMM A", ""), ("DIMM B", "")]), Some(2));
        assert_eq!(count("DDR4", 64, &[("DIMM_A1", ""), ("Slot 2", "")]), None);
        // Soldered chips: 8 of 16 bits are the two channels of 64 bits of the CPU.
        let chips: Vec<String> =
            (0..2).flat_map(|c| ['A', 'B', 'C', 'D'].map(|l| format!("Controller{c}-Channel{l}"))).collect();
        let chips: Vec<(&str, &str)> = chips.iter().map(|n| (n.as_str(), "")).collect();
        assert_eq!(count("LPDDR5", 16, &chips), Some(2));
        assert_eq!(count("LPDDR5", 16, &chips[..4]), Some(1));
    }

    #[test]
    fn the_kit_reads_like_a_box_of_memory() {
        let kit = |kind, sizes: &[u64]| {
            let dimm = |gb: &u64| Dimm {
                size: (*gb > 0).then_some(gb << 30),
                kind: (*gb > 0).then_some(kind),
                speed: Some(3200),
                configured: Some(3200),
                ..Default::default()
            };
            Smbios { memory: sizes.iter().map(dimm).collect(), ..Default::default() }.ram_kit()
        };
        assert_eq!(kit("DDR4", &[8, 8]).as_deref(), Some("2×8 GB DDR4 · 3200 MT/s"));
        assert_eq!(kit("DDR4", &[8, 0, 16]).as_deref(), Some("16 GB + 8 GB DDR4 · 3200 MT/s"));
        assert_eq!(kit("LPDDR5", &[2, 2, 2, 2]).as_deref(), Some("8 GB LPDDR5 · 3200 MT/s"));
        assert_eq!(Smbios::default().ram_kit(), None);
    }

    #[test]
    fn speed_from_the_part_number() {
        for (p, v) in [
            ("CMK32GX4M2B3200C16", Some(3200)),
            ("F4-3600C16-8GTZNC", Some(3600)),
            ("F5-6000J3038F16G", Some(6000)),
            ("KF432C16BB/8", Some(3200)),
            ("KF560C36BBE2-16", Some(6000)),
            ("KHX2666C16/8G", Some(2666)),
            ("CT16G48C40U5.M8A1", Some(4800)),
            ("BL8G26C16U4B.8FD", Some(2666)),
            ("AX4U320016G16A-SB10", Some(3200)),
            ("TEAMGROUP-UD4-3200", Some(3200)),
            ("AL1P32NC8T2-B91S", None),
            ("99U5734-014.A00G", None),
            ("", None),
        ] {
            assert_eq!(rated_from_part(p), v, "{p}");
        }
    }
}
