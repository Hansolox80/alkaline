//! Real size of folders. Reads the directories in parallel, in blocks, without opening any file.

use super::error::{ApiError, Res};
use super::win::{read_pod, wide, Handle};
use crate::i18n::msg;
use parking_lot::{Condvar, Mutex};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_NO_MORE_FILES;
use windows::Win32::Storage::FileSystem::*;

/// An item inside a folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    /// Size of the content.
    pub size: u64,
    /// Space it really takes: less for compressed files and zero for the ones that only exist in the cloud.
    pub disk: u64,
    /// Last write, in ms since 1970.
    pub modified: u64,
    id: u64,
}

/// The entry of one file, read from the list of its folder: a file that the account can't open is there too. `None` for a
/// folder.
pub fn file(path: &Path) -> Option<Entry> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let mut found = None;
    let dir = format!("{}\\", long(path.parent()?).trim_end_matches('\\'));
    read_dir(&dir, &mut vec![], |e| {
        if e.name.eq_ignore_ascii_case(&name) {
            found = Some(e);
        }
    })
    .ok()?;
    found.filter(|e| !e.dir)
}

/// Lists a folder. Shortcuts to other places (junctions and links) are left out, so that nothing counts twice.
pub fn read_dir(path: &str, buf: &mut Vec<u64>, mut each: impl FnMut(Entry)) -> windows::core::Result<()> {
    if buf.is_empty() {
        buf.resize(8192, 0);
    }
    let w = wide(path);
    unsafe {
        let h = Handle(CreateFileW(
            PCWSTR(w.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )?);
        loop {
            let bytes = buf.len() * 8;
            let r =
                GetFileInformationByHandleEx(h.raw(), FileIdBothDirectoryInfo, buf.as_mut_ptr().cast(), bytes as u32);
            if let Err(e) = r {
                return if e.code() == ERROR_NO_MORE_FILES.to_hresult() { Ok(()) } else { Err(e) };
            }
            // SAFETY: any bit pattern is valid as bytes, and the block belongs to `buf`.
            parse(std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), bytes), &mut each);
        }
    }
}

/// Walks through FILE_ID_BOTH_DIR_INFO records.
fn parse(b: &[u8], each: &mut impl FnMut(Entry)) {
    const NAME: usize = 104;
    let mut o = 0;
    loop {
        let u32_at = |x: usize| read_pod::<u32>(b, o + x).unwrap_or(0);
        let u64_at = |x: usize| read_pod::<u64>(b, o + x).unwrap_or(0);
        let (next, attrs, len, tag) = (u32_at(0), u32_at(56), u32_at(60) as usize, u32_at(64));
        let name = b.get(o + NAME..o + NAME + len).unwrap_or_default();
        let name: Vec<u16> = name.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let name = String::from_utf16_lossy(&name);
        let has = |f: FILE_FLAGS_AND_ATTRIBUTES| attrs & f.0 != 0;
        // OneDrive folders also use reparse points, but their content is right there.
        let cloud = tag & 0xFFFF_0FFF == 0x9000_001A;
        let link = has(FILE_ATTRIBUTE_REPARSE_POINT) && !cloud;
        let dir = has(FILE_ATTRIBUTE_DIRECTORY);
        if !(name.is_empty() || name == "." || name == ".." || (dir && link)) {
            each(Entry {
                dir,
                size: if dir { 0 } else { u64_at(40) },
                disk: if dir { 0 } else { u64_at(48) },
                modified: (u64_at(24) / 10_000).saturating_sub(11_644_473_600_000),
                id: u64_at(96),
                name,
            });
        }
        if next == 0 {
            break;
        }
        o += next as usize;
    }
}

/// A folder of the result. The parent's index is always lower than its own, and siblings are next to each other.
#[derive(Clone, Debug)]
pub struct Dir {
    pub name: Box<str>,
    pub parent: u32,
    /// Disk space with everything inside.
    pub size: u64,
    /// Only the files directly in it.
    pub own: u64,
    pub files: u32,
    /// Where its direct subfolders start and how many there are.
    pub first: u32,
    pub count: u32,
}

impl Dir {
    fn new(name: Box<str>, parent: u32) -> Self {
        Self { name, parent, size: 0, own: 0, files: 0, first: 0, count: 0 }
    }
}

/// A file large enough to show up by itself in the result.
#[derive(Clone, Debug)]
pub struct Big {
    pub path: String,
    pub size: u64,
    pub modified: u64,
}

/// Size from which a file is remembered by name.
const BIG: u64 = 64 << 20;

pub struct Tree {
    pub root: PathBuf,
    pub dirs: Vec<Dir>,
    /// The largest files, from largest to smallest.
    pub big: Vec<Big>,
    /// Folders that Windows didn't let us read.
    pub denied: u32,
}

#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
}

struct Shared {
    dirs: Vec<Dir>,
    big: Vec<Big>,
    /// Folder to read: index and path.
    queue: Vec<(u32, String)>,
    busy: usize,
    denied: u32,
}

/// Files already counted. The same file may show up in many folders (hard links): in Windows (WinSxS) and in games that
/// reuse content.
#[derive(Default)]
struct Seen {
    /// On NTFS, the low 48 bits of the id are the position in the file table. One bit per position takes 250 KB for two
    /// million files.
    bits: Vec<u64>,
    /// Systems with scattered ids, such as ReFS.
    other: HashSet<u64>,
}

impl Seen {
    const LIMIT: u64 = 1 << 28;

    /// `true` the first time the file shows up.
    fn first(&mut self, id: u64) -> bool {
        // FAT and network folders don't report the id.
        if id == 0 {
            return true;
        }
        let at = id & 0xFFFF_FFFF_FFFF;
        if at >= Self::LIMIT {
            return self.other.insert(id);
        }
        let (word, bit) = ((at / 64) as usize, 1u64 << (at % 64));
        if self.bits.len() <= word {
            self.bits.resize((word + 1).next_power_of_two(), 0);
        }
        let new = self.bits[word] & bit == 0;
        self.bits[word] |= bit;
        new
    }
}

/// Path in the format that accepts more than 260 characters.
pub fn long(path: &Path) -> String {
    let s = path.to_string_lossy().replace('/', r"\");
    if s.starts_with(r"\\") {
        s
    } else {
        format!(r"\\?\{s}")
    }
}

/// Measures a whole folder. `None` = canceled.
pub fn scan(root: &Path, threads: usize, progress: &Progress, cancel: &AtomicBool) -> Res<Option<Tree>> {
    let top = long(root).trim_end_matches('\\').to_string();
    // Checks the access before creating the threads, so that the error arrives with the right reason.
    read_dir(&format!("{top}\\"), &mut vec![], |_| {})
        .map_err(|e| ApiError::from(e).context(msg::scan_open(root.display().to_string())))?;
    let first = Dir::new("".into(), 0);
    let shared = Mutex::new(Shared { dirs: vec![first], big: vec![], queue: vec![(0, top)], busy: 0, denied: 0 });
    let wake = Condvar::new();
    let seen: Mutex<Seen> = Mutex::default();
    std::thread::scope(|s| {
        for _ in 0..threads.max(1) {
            s.spawn(|| {
                let mut buf = vec![];
                let mut found: Vec<Entry> = vec![];
                loop {
                    let mut g = shared.lock();
                    let (index, path) = loop {
                        if cancel.load(Ordering::Relaxed) {
                            wake.notify_all();
                            return;
                        }
                        if let Some(j) = g.queue.pop() {
                            g.busy += 1;
                            break j;
                        }
                        if g.busy == 0 {
                            wake.notify_all();
                            return;
                        }
                        wake.wait(&mut g);
                    };
                    drop(g);
                    let (mut own, mut files) = (0, 0);
                    let mut subs: Vec<Box<str>> = vec![];
                    let mut big: Vec<Big> = vec![];
                    let ok = read_dir(&format!("{path}\\"), &mut buf, |e| {
                        if e.dir {
                            subs.push(e.name.into());
                        } else {
                            found.push(e);
                        }
                    })
                    .is_ok();
                    let mut s = seen.lock();
                    found.retain(|e| s.first(e.id));
                    drop(s);
                    for e in found.drain(..) {
                        own += e.disk;
                        files += 1;
                        if e.disk >= BIG {
                            let path = format!(r"{}\{}", path.trim_start_matches(r"\\?\"), e.name);
                            big.push(Big { path, size: e.disk, modified: e.modified });
                        }
                    }
                    progress.files.fetch_add(files as u64, Ordering::Relaxed);
                    progress.bytes.fetch_add(own, Ordering::Relaxed);
                    let mut g = shared.lock();
                    g.busy -= 1;
                    g.denied += !ok as u32;
                    g.big.extend(big);
                    let next = g.dirs.len() as u32;
                    let d = &mut g.dirs[index as usize];
                    (d.own, d.size, d.files) = (own, own, files);
                    (d.first, d.count) = (next, subs.len() as u32);
                    for name in subs {
                        let i = g.dirs.len() as u32;
                        g.queue.push((i, format!(r"{path}\{name}")));
                        g.dirs.push(Dir::new(name, index));
                    }
                    wake.notify_all();
                }
            });
        }
    });
    if cancel.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let Shared { mut dirs, mut big, denied, .. } = shared.into_inner();
    big.sort_by_key(|b| std::cmp::Reverse(b.size));
    big.truncate(100);
    for i in (1..dirs.len()).rev() {
        let (size, files, parent) = (dirs[i].size, dirs[i].files, dirs[i].parent as usize);
        dirs[parent].size += size;
        dirs[parent].files += files;
    }
    Ok(Some(Tree { root: root.into(), dirs, big, denied }))
}

/// What makes a file unique: the drive and its number there. Two names of the same content (hard links) have the same one.
pub fn identity(path: &Path) -> Option<(u32, u64)> {
    let w = wide(&long(path));
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let h = CreateFileW(
            PCWSTR(w.as_ptr()),
            FILE_READ_ATTRIBUTES.0,
            share,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        );
        GetFileInformationByHandle(Handle(h.ok()?).raw(), &mut i).ok()?;
    }
    Some((i.dwVolumeSerialNumber, (i.nFileIndexHigh as u64) << 32 | i.nFileIndexLow as u64))
}

/// Goes through files up to `depth` levels below `root`. Folders without access are skipped.
pub fn walk(root: &Path, depth: usize, each: &mut impl FnMut(&Path, &Entry)) {
    fn go(dir: &Path, depth: usize, buf: &mut Vec<u64>, each: &mut impl FnMut(&Path, &Entry)) {
        let mut subs = vec![];
        let _ = read_dir(&format!("{}\\", long(dir).trim_end_matches('\\')), buf, |e| {
            if e.dir {
                subs.push(dir.join(&e.name));
            }
            each(&dir.join(&e.name), &e);
        });
        if depth > 0 {
            for s in subs {
                go(&s, depth - 1, buf, each);
            }
        }
    }
    go(root, depth, &mut vec![], each);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    #[test]
    fn two_names_of_the_same_file() {
        let d = temp_dir("identity");
        let (a, b, c) = (d.join("a.bin"), d.join("ação.bin"), d.join("c.bin"));
        std::fs::write(&a, b"x").unwrap();
        std::fs::copy(&a, &c).unwrap();
        std::fs::hard_link(&a, &b).unwrap();
        assert!(identity(&a).is_some());
        assert_eq!(identity(&a), identity(&b));
        assert_ne!(identity(&a), identity(&c));
        assert_eq!(identity(&d.join("missing")), None);
    }

    fn sample(name: &str) -> PathBuf {
        let r = temp_dir(name);
        std::fs::create_dir_all(r.join("a/b/c")).unwrap();
        std::fs::create_dir_all(r.join("empty")).unwrap();
        std::fs::write(r.join("root.bin"), vec![1u8; 10_000]).unwrap();
        std::fs::write(r.join("a/one.bin"), vec![1u8; 20_000]).unwrap();
        std::fs::write(r.join("a/b/c/two.bin"), vec![1u8; 50_000]).unwrap();
        r
    }

    #[test]
    fn adds_up_the_subfolders() {
        let r = sample("scan");
        let p = Progress::default();
        let t = scan(&r, 4, &p, &AtomicBool::new(false)).unwrap().unwrap();
        assert_eq!((t.dirs.len(), t.dirs[0].files, t.denied), (5, 3, 0));
        assert!(t.dirs.iter().enumerate().skip(1).all(|(i, d)| (d.parent as usize) < i));
        // The space on disk is a multiple of the block, so it's never below the content.
        assert!(t.dirs[0].size >= 80_000 && t.dirs[0].size < 200_000, "{}", t.dirs[0].size);
        let a = t.dirs.iter().find(|d| &*d.name == "a").unwrap();
        assert!(a.size >= 70_000 && a.own < a.size);
        assert_eq!(p.files.load(Ordering::Relaxed), 3);
        std::fs::remove_dir_all(r).unwrap();
    }

    #[test]
    fn each_file_counts_once() {
        let mut s = Seen::default();
        // The sequence in the high 16 bits doesn't change the position in the table.
        let id = |at: u64| (7 << 48) | at;
        assert!(s.first(id(100)) && !s.first(id(100)) && s.first(id(101)));
        assert!(s.first(id(5_000_000)) && !s.first(id(5_000_000)));
        assert!(s.first(Seen::LIMIT + 3) && !s.first(Seen::LIMIT + 3));
        assert!(s.first(0) && s.first(0));

        let r = sample("scan-links");
        std::fs::hard_link(r.join(r"a\one.bin"), r.join(r"empty\another-name.bin")).unwrap();
        let t = scan(&r, 2, &Progress::default(), &AtomicBool::new(false)).unwrap().unwrap();
        assert_eq!(t.dirs[0].files, 3);
        std::fs::remove_dir_all(r).unwrap();
    }

    #[test]
    fn cancels_and_reports_a_missing_folder() {
        let r = sample("scan-cancel");
        assert!(scan(&r, 2, &Progress::default(), &AtomicBool::new(true)).unwrap().is_none());
        assert!(scan(&r.join("nothing"), 2, &Progress::default(), &AtomicBool::new(false)).is_err());
        let mut found = vec![];
        walk(&r, 1, &mut |p, e| {
            if !e.dir {
                found.push((p.strip_prefix(&r).unwrap().to_string_lossy().into_owned(), e.size));
            }
        });
        found.sort();
        assert_eq!(found, [(r"a\one.bin".to_string(), 20_000), ("root.bin".to_string(), 10_000)]);
        std::fs::remove_dir_all(r).unwrap();
    }
}
