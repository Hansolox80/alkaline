//! Loading a game: reads a compressed package and hundreds of small files, without Windows' cache, and decompresses in
//! parallel, as today's engines do.

use super::disk::{Scratch, GB};
use super::memory::splitmix;
use super::pool::Pool;
use crate::core::direct::{open_raw, read_at, Buf, PAGE};
use crate::core::win::Handle;
use crate::core::{ApiError, Res};
use crate::i18n::{msg, Key};
use parking_lot::Mutex;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::Win32::Storage::FileSystem::WriteFile;
use windows::Win32::System::IO::OVERLAPPED;

const BLOCK: usize = 1 << 20;
/// Different blocks; the package repeats them in another order.
const UNIQUE: usize = 48;
/// The package has 1 GB of data after decompression.
pub const BLOCKS: usize = 1024;
pub const FILES: usize = 800;

pub struct Loading {
    pub pack_s: f64,
    pub files_s: f64,
    /// Compressed data read from the drive.
    pub packed: u64,
    /// Bytes decompressed per second if the CPU didn't wait for the drive.
    pub unpack_gbps: f64,
}

/// Data with repetition similar to that of textures and meshes: about half goes away in compression.
fn sample(index: usize) -> Vec<u8> {
    let mut seed = 0x7E97 + index as u64;
    let mut v = Vec::with_capacity(BLOCK + 64);
    v.extend((index as u64).to_le_bytes());
    while v.len() < BLOCK {
        let r = splitmix(&mut seed);
        for _ in 0..1 + (r & 3) {
            v.extend(splitmix(&mut seed).to_le_bytes());
        }
        let (len, back) = (10 + (r >> 8 & 31) as usize, 1 + (r >> 16) as usize % v.len().min(12_000));
        for _ in 0..len {
            v.push(v[v.len() - back]);
        }
    }
    v.truncate(BLOCK);
    v
}

struct Pack {
    path: PathBuf,
    /// Position and size of each block in the file.
    table: Vec<(u64, usize)>,
    files: Vec<(PathBuf, usize)>,
    packed: u64,
}

fn write_at(h: &Handle, offset: u64, data: &[u8]) -> Res<()> {
    let mut ov = OVERLAPPED::default();
    ov.Anonymous.Anonymous.Offset = offset as u32;
    ov.Anonymous.Anonymous.OffsetHigh = (offset >> 32) as u32;
    unsafe { WriteFile(h.0, Some(data), None, Some(&mut ov)) }
        .map_err(|e| ApiError::from(e).context(msg::disk_not_written()))
}

fn prepare(pool: &Pool, dir: &Scratch, on: &mut dyn FnMut(f64) -> bool) -> Res<Option<Pack>> {
    let made: Vec<Mutex<(Buf, usize)>> = (0..UNIQUE).map(|_| Mutex::new((Buf::new(PAGE), 0))).collect();
    pool.each(UNIQUE, 1, |r| {
        for i in r {
            let c = lz4_flex::block::compress(&sample(i));
            let mut b = Buf::new(c.len().next_multiple_of(PAGE));
            b.bytes_mut()[..c.len()].copy_from_slice(&c);
            *made[i].lock() = (b, c.len());
        }
    });
    let path = dir.path("pacote.bin");
    let h = open_raw(&path, true, false)?;
    let (mut table, mut at, mut packed) = (Vec::with_capacity(BLOCKS), 0u64, 0u64);
    for i in 0..BLOCKS {
        let m = made[(i * 29 + i / UNIQUE) % UNIQUE].lock();
        write_at(&h, at, m.0.bytes())?;
        table.push((at, m.1));
        at += m.0.bytes().len() as u64;
        packed += m.1 as u64;
        if i % 32 == 0 && !on(i as f64 / BLOCKS as f64 * 0.6) {
            return Ok(None);
        }
    }
    let mut seed = 0xF11E;
    let mut junk = Buf::new(16 * PAGE);
    junk.bytes_mut()
        .as_chunks_mut::<8>()
        .0
        .iter_mut()
        .for_each(|c| c.copy_from_slice(&splitmix(&mut seed).to_le_bytes()));
    let mut files = Vec::with_capacity(FILES);
    for i in 0..FILES {
        let len = PAGE << (splitmix(&mut seed) % 5);
        // One hundred files per folder, as in games with many loose resources.
        let sub = dir.path(&format!("{:02}", i / 100));
        std::fs::create_dir_all(&sub)?;
        let p = sub.join(format!("recurso-{i:04}.dat"));
        write_at(&open_raw(&p, true, false)?, 0, &junk.bytes()[..len])?;
        files.push((p, len));
        if i % 16 == 0 && !on(0.6 + i as f64 / FILES as f64 * 0.4) {
            return Ok(None);
        }
    }
    Ok(Some(Pack { path, table, files, packed }))
}

/// Measures the loading. `on` receives the step and the progress, and cancels by returning `false`.
pub fn run(
    pool: &Pool,
    drive: &str,
    cancelled: &(dyn Fn() -> bool + Sync),
    on: &mut dyn FnMut(Key, f64) -> bool,
) -> Res<Option<Loading>> {
    let dir = Scratch::new(drive, GB)?;
    let Some(p) = prepare(pool, &dir, &mut |x| on(Key::loading_preparing, x * 0.7))? else {
        return Ok(None);
    };
    if !on(Key::loading_package, 0.7) {
        return Ok(None);
    }
    let (next, busy) = (AtomicUsize::new(0), AtomicU64::new(0));
    let error: Mutex<Option<ApiError>> = Mutex::new(None);
    let t = Instant::now();
    pool.run(&|_| {
        // Each thread has its own access to the file: Windows queues requests made through the same one.
        let r = (|| -> Res<()> {
            let h = open_raw(&p.path, false, false)?;
            let mut raw = Buf::new(2 * BLOCK);
            let mut out = vec![0u8; BLOCK];
            while !cancelled() {
                let i = next.fetch_add(1, Relaxed);
                let Some(&(at, len)) = p.table.get(i) else { break };
                let n = read_at(&h, at, &mut raw.bytes_mut()[..len.next_multiple_of(PAGE)])?;
                let t = Instant::now();
                let got = lz4_flex::block::decompress_into(&raw.bytes()[..len.min(n)], &mut out);
                let index = u64::from_le_bytes(out[..8].try_into().expect("8 bytes"));
                if got.ok() != Some(BLOCK) || index >= UNIQUE as u64 {
                    return Err(ApiError::new(msg::loading_different()));
                }
                busy.fetch_add(t.elapsed().as_nanos() as u64, Relaxed);
            }
            Ok(())
        })();
        if let Err(e) = r {
            error.lock().get_or_insert(e);
        }
    });
    let pack_s = t.elapsed().as_secs_f64();
    if let Some(e) = error.into_inner() {
        return Err(e);
    }
    if cancelled() || !on(Key::loading_small, 0.85) {
        return Ok(None);
    }
    let mut buf = Buf::new(16 * PAGE);
    let t = Instant::now();
    let mut told = Instant::now();
    for (i, (path, len)) in p.files.iter().enumerate() {
        let h = open_raw(path, false, false)?;
        if read_at(&h, 0, &mut buf.bytes_mut()[..*len])? != *len {
            return Err(ApiError::new(msg::loading_incomplete()));
        }
        if told.elapsed() > Duration::from_millis(200) {
            told = Instant::now();
            if !on(Key::loading_small, 0.85 + 0.15 * i as f64 / FILES as f64) {
                return Ok(None);
            }
        }
    }
    let files_s = t.elapsed().as_secs_f64();
    let cpu = busy.into_inner() as f64 / 1e9 / pool.len() as f64;
    Ok(Some(Loading { pack_s, files_s, packed: p.packed, unpack_gbps: (BLOCK * BLOCKS) as f64 / cpu.max(1e-9) / 1e9 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sample_compresses_to_about_half() {
        for i in [0, 1, UNIQUE - 1] {
            let v = sample(i);
            assert_eq!(v.len(), BLOCK);
            let c = lz4_flex::block::compress(&v);
            let r = c.len() as f64 / v.len() as f64;
            assert!((0.45..0.65).contains(&r), "{r}");
            assert_eq!(lz4_flex::block::decompress(&c, BLOCK).unwrap(), v);
        }
    }
}
