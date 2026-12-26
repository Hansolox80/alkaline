//! Extracts the .zip files that the app itself downloads. It reads only what those use: files stored or compressed with
//! deflate, without a password.

use super::{ApiError, Res};
use crate::i18n::msg;
use flate2::read::DeflateDecoder;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const END: &[u8] = b"PK\x05\x06";
const CENTRAL: &[u8] = b"PK\x01\x02";
const LOCAL: &[u8] = b"PK\x03\x04";
/// The end record may be followed by a comment of up to 64 KB.
const TAIL: u64 = 22 + 0xFFFF;
/// Far above any package the app uses. A damaged or malicious one doesn't fill the drive.
const MAX_UNPACKED: u64 = 4 << 30;

struct Entry {
    path: PathBuf,
    folder: bool,
    method: u16,
    crc: u32,
    packed: u64,
    size: u64,
    at: u64,
}

pub struct Zip {
    file: File,
    entries: Vec<Entry>,
}

fn bad() -> ApiError {
    ApiError::new(msg::unzip_damaged())
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// A name inside the package, as a path that stays inside the destination folder.
fn inside(name: &str) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    for part in name.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".") {
        let end = part.trim_end_matches(['.', ' ']);
        if end.is_empty() || end != part || part.contains(':') || part.contains(|c: char| c < ' ') {
            return None;
        }
        path.push(part);
    }
    let rooted = name.starts_with(['/', '\\']);
    (!rooted && !path.as_os_str().is_empty()).then_some(path)
}

fn entry(b: &[u8]) -> Option<(Entry, usize)> {
    if !b.starts_with(CENTRAL) {
        return None;
    }
    let (flags, method) = (u16_at(b, 8)?, u16_at(b, 10)?);
    let (name, extra, comment) = (u16_at(b, 28)? as usize, u16_at(b, 30)? as usize, u16_at(b, 32)? as usize);
    let text = String::from_utf8_lossy(b.get(46..46 + name)?);
    let (packed, size, at) = (u32_at(b, 20)?, u32_at(b, 24)?, u32_at(b, 42)?);
    // Encrypted, or with the sizes of a package above 4 GB.
    if flags & 1 != 0 || !matches!(method, 0 | 8) || [packed, size, at].contains(&u32::MAX) {
        return None;
    }
    let e = Entry {
        path: inside(&text)?,
        folder: text.ends_with(['/', '\\']),
        method,
        crc: u32_at(b, 16)?,
        packed: packed as u64,
        size: size as u64,
        at: at as u64,
    };
    Some((e, 46 + name + extra + comment))
}

/// Everything that the package says that it has inside, from the list at its end.
fn list(from: &mut (impl Read + Seek), len: u64) -> Res<Vec<Entry>> {
    from.seek(SeekFrom::Start(len.saturating_sub(TAIL)))?;
    let mut tail = vec![];
    from.read_to_end(&mut tail)?;
    let end = tail.windows(4).rposition(|w| w == END).ok_or_else(bad)?;
    let read = |i| u32_at(&tail, end + i).map(u64::from).ok_or_else(bad);
    let count = u16_at(&tail, end + 10).ok_or_else(bad)? as usize;
    let (size, at) = (read(12)?, read(16)?);
    if at + size > len {
        return Err(bad());
    }
    from.seek(SeekFrom::Start(at))?;
    let mut list = vec![0; size as usize];
    from.read_exact(&mut list)?;
    let (mut entries, mut i) = (Vec::with_capacity(count), 0);
    for _ in 0..count {
        let (e, n) = entry(list.get(i..).ok_or_else(bad)?).ok_or_else(bad)?;
        entries.push(e);
        i += n;
    }
    Ok(entries)
}

impl Zip {
    pub fn open(path: &Path) -> Res<Self> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        let zip = Self { entries: list(&mut file, len)?, file };
        if zip.size() > MAX_UNPACKED {
            return Err(bad());
        }
        Ok(zip)
    }

    /// Bytes on the drive after the extraction.
    pub fn size(&self) -> u64 {
        self.entries.iter().map(|e| e.size).sum()
    }

    /// Extracts everything to a folder, checking the size and the CRC-32 of each file. `on` receives the bytes written
    /// so far and stops with `false`: then the answer is `false`.
    pub fn extract(&mut self, to: &Path, on: &mut dyn FnMut(u64) -> bool) -> Res<bool> {
        let (mut done, mut buf) = (0, vec![0u8; 256 << 10]);
        for e in &self.entries {
            let path = to.join(&e.path);
            if e.folder {
                std::fs::create_dir_all(&path)?;
                continue;
            }
            std::fs::create_dir_all(path.parent().unwrap_or(to))?;
            let mut head = [0u8; 30];
            self.file.seek(SeekFrom::Start(e.at))?;
            self.file.read_exact(&mut head).map_err(|_| bad())?;
            let skip = (u16_at(&head, 26), u16_at(&head, 28));
            let (LOCAL, (Some(name), Some(extra))) = (&head[..4], skip) else { return Err(bad()) };
            self.file.seek(SeekFrom::Current(name as i64 + extra as i64))?;
            let packed = BufReader::with_capacity(256 << 10, &self.file).take(e.packed);
            let mut from: Box<dyn Read> =
                if e.method == 0 { Box::new(packed) } else { Box::new(DeflateDecoder::new(packed)) };
            let mut out = BufWriter::new(File::create(&path)?);
            let (mut crc, mut left) = (flate2::Crc::new(), e.size);
            loop {
                let n = from.read(&mut buf).map_err(|_| bad())?;
                if n == 0 {
                    break;
                }
                left = left.checked_sub(n as u64).ok_or_else(bad)?;
                crc.update(&buf[..n]);
                out.write_all(&buf[..n])?;
                done += n as u64;
                if !on(done) {
                    return Ok(false);
                }
            }
            out.flush()?;
            if left != 0 || crc.sum() != e.crc {
                return Err(bad());
            }
        }
        Ok(true)
    }
}

/// Writes a small package, for the tests of whoever uses one.
#[cfg(test)]
pub fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut list) = (vec![], vec![]);
    for (i, (name, data)) in files.iter().enumerate() {
        // One yes, one no: both methods are used.
        let method = (i % 2 * 8) as u16;
        let body = if method == 0 {
            data.to_vec()
        } else {
            let mut e = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
            e.write_all(data).unwrap();
            e.finish().unwrap()
        };
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let mut common = vec![20, 0, 0, 0];
        common.extend(method.to_le_bytes());
        common.extend([0; 4]);
        for n in [crc.sum(), body.len() as u32, data.len() as u32] {
            common.extend(n.to_le_bytes());
        }
        common.extend((name.len() as u16).to_le_bytes());
        common.extend([0, 0]);
        list.extend([CENTRAL, &[20, 0], &common, &[0; 10]].concat());
        list.extend((out.len() as u32).to_le_bytes());
        list.extend(name.as_bytes());
        out.extend([LOCAL, &common, name.as_bytes(), &body].concat());
    }
    let (at, count) = (out.len() as u32, files.len() as u16);
    out.extend(&list);
    out.extend([END, &[0; 4]].concat());
    out.extend([count.to_le_bytes(), count.to_le_bytes()].concat());
    out.extend([(list.len() as u32).to_le_bytes(), at.to_le_bytes()].concat());
    out.extend([0, 0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;
    use crate::core::shake;

    #[test]
    fn extracts_stored_and_compressed_files() {
        let dir = temp_dir("unzip");
        let long: Vec<u8> = (0..900_000u32).map(|i| (i / 300) as u8).collect();
        std::fs::write(dir.join("a.zip"), pack(&[("a.txt", b"alkaline"), ("sub/b.bin", &long), ("ç.txt", b"")]))
            .unwrap();
        let mut z = Zip::open(&dir.join("a.zip")).unwrap();
        assert_eq!(z.size(), 900_008);
        let mut last = 0;
        assert!(z.extract(&dir.join("out"), &mut |n| (last = n, true).1).unwrap());
        assert_eq!(last, 900_008);
        assert_eq!(std::fs::read(dir.join("out/a.txt")).unwrap(), b"alkaline");
        assert!(std::fs::read(dir.join(r"out\sub\b.bin")).unwrap() == long);
        assert!(dir.join("out/ç.txt").exists());
        assert!(!z.extract(&dir.join("half"), &mut |_| false).unwrap());
    }

    #[test]
    fn refuses_what_leaves_the_folder() {
        for bad in ["../x", r"..\x", "/x", r"\x", "C:/x", "a/../../x", "x:stream", "a/.. /x", "", "x."] {
            assert_eq!(inside(bad), None, "{bad:?}");
        }
        assert_eq!(inside("a/./b.dll"), Some(PathBuf::from("a").join("b.dll")));
        let dir = temp_dir("unzip-out");
        std::fs::write(dir.join("a.zip"), pack(&[("../evil.txt", b"x")])).unwrap();
        assert!(Zip::open(&dir.join("a.zip")).is_err());
    }

    #[test]
    fn a_damaged_file_is_noticed() {
        let dir = temp_dir("unzip-bad");
        let whole = pack(&[("a.txt", b"alkaline is honest")]);
        let mut changed = whole.clone();
        let at = whole.windows(6).position(|w| w == b"honest").unwrap();
        changed[at] = b'H';
        for (name, data) in [("changed", &changed[..]), ("cut", &whole[..whole.len() / 2]), ("empty", &[])] {
            let f = dir.join(name);
            std::fs::write(&f, data).unwrap();
            assert!(Zip::open(&f).and_then(|mut z| z.extract(&dir.join("out"), &mut |_| true)).is_err(), "{name}");
        }
    }

    #[test]
    fn a_damaged_package_stops_nothing() {
        let good = pack(&[("a.txt", b"alkaline is honest"), ("sub/b.bin", &[7; 300]), ("ç.txt", b"")]);
        let read = |b: &[u8]| drop(list(&mut std::io::Cursor::new(b), b.len() as u64));
        assert_eq!(list(&mut std::io::Cursor::new(&good), good.len() as u64).unwrap().len(), 3);
        shake::bytes(&good, read);
    }
}
