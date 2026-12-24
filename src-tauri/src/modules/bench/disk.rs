//! Drive: sequential and random reads and writes, without going through Windows' cache.

use super::memory::{splitmix, Buf};
use crate::core::fmt::num;
use crate::core::sys::storage;
use crate::core::win::{qpc, qpc_freq, wide, Handle};
use crate::core::{ApiError, Res};
use crate::i18n::{msg, Key};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::{
    CancelIoEx, CreateIoCompletionPort, GetQueuedCompletionStatusEx, OVERLAPPED, OVERLAPPED_ENTRY,
};

const MB: u64 = 1 << 20;
pub const GB: u64 = 1 << 30;
/// Space always left on the drive after the test.
const KEEP: u64 = 2 * GB;
const FOLDER: &str = "~alkaline-bench";

/// Working folder on the chosen drive, deleted at the end.
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(drive: &str, need: u64) -> Res<Self> {
        let v = storage::volumes()
            .into_iter()
            .find(|v| v.letter.eq_ignore_ascii_case(drive) && matches!(v.kind, "fixed" | "removable"))
            .ok_or_else(|| ApiError::invalid(msg::disk_bad_drive(drive)))?;
        if v.free < need + KEEP {
            let total = num((need + KEEP) as f64 / GB as f64, 1);
            return Err(ApiError::new(msg::disk_needs(total, drive)));
        }
        // The root of the system drive only accepts writes from administrators.
        let temp = std::env::temp_dir();
        let same = temp.to_string_lossy().get(..2).is_some_and(|t| t.eq_ignore_ascii_case(drive));
        let base = if same { temp } else { PathBuf::from(format!("{}\\", v.letter)) };
        let dir = base.join(FOLDER);
        // Left over from a test interrupted by a power outage.
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|_| ApiError::new(msg::disk_denied(drive)))?;
        Ok(Self(dir))
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Opens a file straight on the drive. Addresses, positions and sizes must be multiples of 4 KB.
pub fn open_raw(path: &Path, write: bool, overlapped: bool) -> Res<Handle> {
    let name = wide(&path.to_string_lossy());
    let (access, create) =
        if write { (GENERIC_READ.0 | GENERIC_WRITE.0, CREATE_ALWAYS) } else { (GENERIC_READ.0, OPEN_EXISTING) };
    let mut flags = FILE_FLAG_NO_BUFFERING;
    if write {
        flags |= FILE_FLAG_WRITE_THROUGH;
    }
    if overlapped {
        // If the app is forced to close, Windows deletes the file.
        flags |= FILE_FLAG_OVERLAPPED | FILE_FLAG_DELETE_ON_CLOSE;
    }
    let h = unsafe {
        CreateFileW(PCWSTR(name.as_ptr()), access, FILE_SHARE_READ | FILE_SHARE_DELETE, None, create, flags, None)
    };
    Ok(Handle(h.map_err(|e| ApiError::from(e).context(msg::disk_not_opened()))?))
}

fn at(offset: u64) -> OVERLAPPED {
    let mut ov = OVERLAPPED::default();
    ov.Anonymous.Anonymous.Offset = offset as u32;
    ov.Anonymous.Anonymous.OffsetHigh = (offset >> 32) as u32;
    ov
}

/// Synchronous read at a position, for files opened without `overlapped`.
pub fn read_at(h: &Handle, offset: u64, out: &mut [u8]) -> Res<usize> {
    let (mut n, mut ov) = (0, at(offset));
    unsafe { ReadFile(h.0, Some(out), Some(&mut n), Some(&mut ov)) }
        .map_err(|e| ApiError::from(e).context(msg::disk_not_read()))?;
    Ok(n as usize)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Test {
    pub id: &'static str,
    pub label: Key,
    pub block: usize,
    pub queue: usize,
    pub random: bool,
    pub write: bool,
}

const fn test(id: &'static str, label: Key, block: usize, queue: usize, write: bool) -> Test {
    Test { id, label, block, queue, random: block == 4096, write }
}

pub const TESTS: [Test; 8] = [
    test("seq8.read", Key::disk_seq8_read, 1 << 20, 8, false),
    test("seq8.write", Key::disk_seq8_write, 1 << 20, 8, true),
    test("seq1.read", Key::disk_seq1_read, 1 << 20, 1, false),
    test("seq1.write", Key::disk_seq1_write, 1 << 20, 1, true),
    test("rnd32.read", Key::disk_rnd32_read, 4096, 32, false),
    test("rnd32.write", Key::disk_rnd32_write, 4096, 32, true),
    test("rnd1.read", Key::disk_rnd1_read, 4096, 1, false),
    test("rnd1.write", Key::disk_rnd1_write, 4096, 1, true),
];

pub struct Speed {
    /// MB/s, with 1 MB = 1,000,000 bytes, as on the packaging.
    pub mbps: f64,
    /// Average and 99th percentile time of each operation, in microseconds.
    pub avg_us: f64,
    pub p99_us: f64,
}

/// A read or write request in progress.
#[repr(C)]
struct Slot {
    ov: OVERLAPPED,
    buf: Buf,
    start: i64,
}

/// Test file with content that the drive can't compress.
pub struct Target {
    file: Handle,
    port: Handle,
    size: u64,
}

const BUCKETS: usize = 100_000;

impl Target {
    /// Creates and fills the file. `on` receives the progress and cancels by returning `false`.
    pub fn create(path: &Path, size: u64, on: &mut dyn FnMut(f64) -> bool) -> Res<Option<Self>> {
        let file = open_raw(path, true, true)?;
        let port = unsafe {
            Handle(
                CreateIoCompletionPort(file.0, None, 0, 1)
                    .map_err(|e| ApiError::from(e).context(msg::disk_not_prepared()))?,
            )
        };
        let end = FILE_END_OF_FILE_INFO { EndOfFile: size as i64 };
        unsafe {
            SetFileInformationByHandle(
                file.0,
                FileEndOfFileInfo,
                &end as *const _ as *const _,
                std::mem::size_of_val(&end) as u32,
            )
        }
        .map_err(|e| ApiError::from(e).context(msg::disk_refused()))?;
        let me = Self { file, port, size };
        // The same pattern as the sequential write, with a shorter queue.
        let fill = Test { id: "fill", queue: 4, ..TESTS[1] };
        let mut go = true;
        me.run(&fill, size, Duration::MAX, &mut |_, p| {
            go = on(p);
            go
        })?;
        Ok(go.then_some(me))
    }

    fn submit(&self, s: &mut Slot, write: bool, offset: u64) -> Res<()> {
        s.ov = at(offset);
        s.start = qpc();
        let ov = Some(&mut s.ov as *mut _);
        // SAFETY: the request and the memory stay alive until completion, guaranteed by `run`.
        let r = unsafe {
            if write {
                WriteFile(self.file.0, Some(s.buf.bytes()), None, ov)
            } else {
                ReadFile(self.file.0, Some(s.buf.bytes_mut()), None, ov)
            }
        };
        match r {
            Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => Err(ApiError::from(e).context(msg::disk_failed())),
            _ => Ok(()),
        }
    }

    /// Keeps `queue` requests in progress until the agreed time or bytes run out.
    pub fn run(&self, t: &Test, budget: u64, limit: Duration, on: &mut dyn FnMut(f64, f64) -> bool) -> Res<Speed> {
        let mut seed = 0xD15C ^ t.block as u64 ^ t.queue as u64;
        let mut slots: Vec<Box<Slot>> = (0..t.queue)
            .map(|_| {
                let mut buf = Buf::new(t.block);
                buf.bytes_mut()
                    .as_chunks_mut::<8>()
                    .0
                    .iter_mut()
                    .for_each(|c| c.copy_from_slice(&splitmix(&mut seed).to_le_bytes()));
                Box::new(Slot { ov: OVERLAPPED::default(), buf, start: 0 })
            })
            .collect();
        let blocks = self.size / t.block as u64;
        let mut next = 0u64;
        let mut offset = || {
            let i = if t.random { splitmix(&mut seed) % blocks } else { next % blocks };
            next += 1;
            i * t.block as u64
        };
        let mut hist = vec![0u32; BUCKETS];
        let (mut issued, mut done, mut flying, mut ticks) = (0u64, 0u64, 0usize, 0i64);
        let freq = qpc_freq() as f64;
        let start = Instant::now();
        let mut error = None;
        for s in &mut slots {
            if issued >= budget {
                break;
            }
            match self.submit(s, t.write, offset()) {
                Ok(()) => (issued, flying) = (issued + t.block as u64, flying + 1),
                Err(e) => {
                    error = Some(e);
                    break;
                }
            }
        }
        let mut told = Instant::now();
        let mut go = true;
        let mut ready = [OVERLAPPED_ENTRY::default(); 32];
        // Only leaves with no request in progress: the drive would still write to the returned memory.
        while flying > 0 {
            let mut n = 0;
            if unsafe { GetQueuedCompletionStatusEx(self.port.0, &mut ready, &mut n, 5000, false) }.is_err() {
                if error.is_none() {
                    error = Some(ApiError::new(msg::disk_frozen()));
                    unsafe { _ = CancelIoEx(self.file.0, None) };
                }
                if start.elapsed() > limit.saturating_add(Duration::from_secs(120)) {
                    // Better to lose the memory than to free it with the drive still using it.
                    std::mem::forget(slots);
                    break;
                }
                continue;
            }
            let now = qpc();
            for e in &ready[..n as usize] {
                flying -= 1;
                // SAFETY: every request was sent from a `Slot`, whose first field is the OVERLAPPED.
                let s = unsafe { &mut *(e.lpOverlapped as *mut Slot) };
                if s.ov.Internal != 0 || e.dwNumberOfBytesTransferred as usize != t.block {
                    error.get_or_insert_with(|| ApiError::new(msg::disk_error()));
                    continue;
                }
                let dt = now - s.start;
                ticks += dt;
                hist[((dt as f64 / freq * 1e6) as usize).min(BUCKETS - 1)] += 1;
                done += t.block as u64;
                if go && error.is_none() && issued < budget && start.elapsed() < limit {
                    match self.submit(s, t.write, offset()) {
                        Ok(()) => (issued, flying) = (issued + t.block as u64, flying + 1),
                        Err(e) => error = Some(e),
                    }
                }
            }
            if told.elapsed() > Duration::from_millis(150) {
                told = Instant::now();
                let secs = start.elapsed();
                let p = (secs.as_secs_f64() / limit.as_secs_f64()).max(done as f64 / budget as f64);
                go &= on(done as f64 / secs.as_secs_f64() / 1e6, p.min(1.0));
            }
        }
        if t.write && error.is_none() {
            // What is still in the drive's own cache is part of the count.
            unsafe { _ = FlushFileBuffers(self.file.0) };
        }
        if let Some(e) = error {
            return Err(e);
        }
        let secs = start.elapsed().as_secs_f64();
        let ops = (done / t.block as u64).max(1);
        let mut left = ops / 100;
        let p99 = hist.iter().rposition(|n| {
            let over = *n as u64 > left;
            left = left.saturating_sub(*n as u64);
            over
        });
        on(done as f64 / secs / 1e6, 1.0);
        Ok(Speed {
            mbps: done as f64 / secs / 1e6,
            avg_us: ticks as f64 / freq * 1e6 / ops as f64,
            p99_us: p99.unwrap_or(0) as f64,
        })
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        debug_assert!(self.file.0 != INVALID_HANDLE_VALUE);
    }
}

/// Maximum bytes of each test: enough to measure, without wearing out the SSD for nothing.
pub fn budget(t: &Test, size: u64) -> u64 {
    match (t.random, t.write) {
        (false, false) => (4 * GB).max(size),
        (false, true) => GB.max(size),
        (true, false) => 2 * GB,
        (true, true) => 512 * MB,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_without_cache_and_deletes_everything() {
        let dir;
        {
            let s = Scratch::new(&std::env::var("SystemDrive").unwrap(), 32 * MB).unwrap();
            dir = s.0.clone();
            let mut seen = 0.0;
            let t = Target::create(&s.path("disk.bin"), 16 * MB, &mut |p| {
                seen = p;
                true
            })
            .unwrap()
            .unwrap();
            assert_eq!(seen, 1.0);
            for test in &TESTS {
                let r = t.run(test, 8 * MB, Duration::from_millis(400), &mut |_, _| true).unwrap();
                assert!(r.mbps > 0.0 && r.avg_us > 0.0 && r.p99_us >= 0.0, "{}", test.id);
            }
        }
        assert!(!dir.exists());
    }

    #[test]
    fn invalid_drive() {
        assert!(Scratch::new("?:", 1).is_err());
        let e = Scratch::new(&std::env::var("SystemDrive").unwrap(), 1 << 60).err().unwrap();
        assert!(e.message.has("GB free"), "{}", e.message);
    }
}
