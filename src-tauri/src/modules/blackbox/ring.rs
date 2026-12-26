//! Circular file of the Black Box: a 4 KB header and fixed records of 64 bytes with a CRC.
//!
//! The size never grows, and a crash in the middle of a write invalidates at most the record being written.

use crate::core::win::{bytes_of, read_pod};
use serde::Serialize;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

const MAGIC: [u8; 8] = *b"ALKBBX01";
const HEADER: u64 = 4096;
const REC: usize = 64;
/// 15 min at the shortest interval of 500 ms.
pub const CAPACITY: u32 = 1800;
pub const FIELDS: usize = 13;

/// Order of the fields in each record. A missing reading is written as NaN.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    CpuTemp,
    GpuTemp,
    GpuHotspot,
    CpuClock,
    GpuClock,
    CpuLoad,
    GpuLoad,
    RamLoad,
    VramLoad,
    CpuPower,
    GpuPower,
    WallPower,
    Fps,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Record {
    pub ts: u64,
    pub v: [f32; FIELDS],
}

impl Record {
    pub fn get(&self, f: Field) -> Option<f32> {
        Some(self.v[f as usize]).filter(|x| x.is_finite())
    }

    fn encode(&self) -> [u8; REC] {
        let mut b = [0u8; REC];
        b[..8].copy_from_slice(&self.ts.to_le_bytes());
        for (i, x) in self.v.iter().enumerate() {
            b[8 + i * 4..12 + i * 4].copy_from_slice(&x.to_le_bytes());
        }
        let c = crc32(&b[..REC - 4]);
        b[REC - 4..].copy_from_slice(&c.to_le_bytes());
        b
    }

    fn decode(b: &[u8]) -> Option<Self> {
        if read_pod::<u32>(b, REC - 4)? != crc32(b.get(..REC - 4)?) {
            return None;
        }
        let ts = read_pod::<u64>(b, 0)?;
        let mut v = [f32::NAN; FIELDS];
        for (i, x) in v.iter_mut().enumerate() {
            *x = read_pod(b, 8 + i * 4)?;
        }
        (ts > 0).then_some(Self { ts, v })
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Header {
    pub(super) magic: [u8; 8],
    /// Total of records ever written; the position is `count % CAPACITY`.
    pub count: u64,
    pub session_ms: u64,
    pub boot_ms: u64,
    pub updated_ms: u64,
    pub boot_id: u32,
    /// 1 = the app (or Windows) ended in an orderly way.
    pub clean: u32,
    pub(super) crc: u32,
    pub(super) pad: u32,
}

impl Header {
    fn seal(mut self) -> Self {
        self.magic = MAGIC;
        self.crc = 0;
        self.crc = crc32(bytes_of(&self));
        self
    }
    fn valid(self) -> bool {
        self.magic == MAGIC && self.seal() == self
    }
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for b in data {
        c ^= *b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

pub struct Ring {
    file: File,
    head: Header,
}

impl Ring {
    /// Starts a new session, dropping the previous content.
    pub fn create(path: &Path, session_ms: u64, boot_ms: u64, boot_id: u32) -> io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)?;
        let head = Header { session_ms, boot_ms, boot_id, updated_ms: session_ms, ..Default::default() };
        let mut ring = Self { file, head };
        ring.restart()?;
        Ok(ring)
    }

    /// Drops the records and goes on from the first position.
    pub fn restart(&mut self) -> io::Result<()> {
        self.file.set_len(0)?;
        self.file.set_len(HEADER + CAPACITY as u64 * REC as u64)?;
        self.head.count = 0;
        self.write_header()
    }

    /// Writes the records and only then the header that makes them visible.
    pub fn append(&mut self, recs: &[Record]) -> io::Result<()> {
        for r in recs {
            let at = HEADER + (self.head.count % CAPACITY as u64) * REC as u64;
            self.file.seek(SeekFrom::Start(at))?;
            self.file.write_all(&r.encode())?;
            self.head.count += 1;
            self.head.updated_ms = r.ts;
        }
        self.write_header()
    }

    pub fn mark_clean(&mut self) -> io::Result<()> {
        self.head.clean = 1;
        self.write_header()
    }

    fn write_header(&mut self) -> io::Result<()> {
        self.head = self.head.seal();
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(bytes_of(&self.head))?;
        // Forces the physical write: in a power cut, the Windows cache is lost.
        self.file.sync_data()
    }
}

/// Reads a whole file. Damaged records are skipped; the order is chronological.
pub fn load(path: &Path) -> Option<(Header, Vec<Record>)> {
    let mut b = vec![];
    File::open(path).ok()?.read_to_end(&mut b).ok()?;
    let head = read_pod::<Header>(&b, 0).filter(|h| h.valid())?;
    let mut recs: Vec<Record> =
        b.get(HEADER as usize..)?.as_chunks::<REC>().0.iter().filter_map(|r| Record::decode(r)).collect();
    recs.sort_by_key(|r| r.ts);
    recs.dedup_by_key(|r| r.ts);
    Some((head, recs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;
    use crate::core::shake;

    fn rec(ts: u64) -> Record {
        let mut v = [f32::NAN; FIELDS];
        v[0] = ts as f32;
        Record { ts, v }
    }

    #[test]
    fn known_crc() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn wraps_around_without_growing() {
        let p = temp_dir("ring").join("b.bin");
        let mut r = Ring::create(&p, 1, 2, 7).unwrap();
        let all: Vec<Record> = (1..=CAPACITY as u64 + 50).map(rec).collect();
        for c in all.chunks(9) {
            r.append(c).unwrap();
        }
        let (h, recs) = load(&p).unwrap();
        assert_eq!((h.clean, h.boot_id, h.count), (0, 7, CAPACITY as u64 + 50));
        assert_eq!(recs.len(), CAPACITY as usize);
        assert_eq!(recs[0].ts, 51);
        assert_eq!(recs.last().unwrap().ts, CAPACITY as u64 + 50);
        assert_eq!(recs[0].get(Field::CpuTemp), Some(51.0));
        assert_eq!(recs[0].get(Field::Fps), None);
        assert_eq!(std::fs::metadata(&p).unwrap().len(), HEADER + CAPACITY as u64 * REC as u64);
        r.mark_clean().unwrap();
        assert_eq!(load(&p).unwrap().0.clean, 1);
    }

    #[test]
    fn skips_a_damaged_record_and_rejects_an_invalid_header() {
        let p = temp_dir("ring2").join("b.bin");
        Ring::create(&p, 1, 2, 0).unwrap().append(&[rec(10), rec(20), rec(30)]).unwrap();
        let mut b = std::fs::read(&p).unwrap();
        b[HEADER as usize + REC + 9] ^= 0xFF;
        std::fs::write(&p, &b).unwrap();
        let ts: Vec<u64> = load(&p).unwrap().1.iter().map(|r| r.ts).collect();
        assert_eq!(ts, vec![10, 30]);
        b[8] ^= 1;
        std::fs::write(&p, &b).unwrap();
        assert!(load(&p).is_none());
        std::fs::write(&p, b"short").unwrap();
        assert!(load(&p).is_none());
    }

    #[test]
    fn a_damaged_record_stops_nothing() {
        shake::bytes(&rec(10).encode(), |b| assert!(Record::decode(b).is_none_or(|r| r.ts > 0)));
    }
}
