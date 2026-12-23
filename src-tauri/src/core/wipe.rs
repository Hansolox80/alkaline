//! Deletes disposable files (logs, caches, temporary files) and counts exactly what was freed.

use super::scan;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Freed {
    pub bytes: u64,
    pub files: u64,
    /// Files in use or protected, left in place.
    pub kept: u64,
    pub kept_bytes: u64,
}

impl Freed {
    pub fn add(&mut self, o: Freed) {
        self.bytes += o.bytes;
        self.files += o.files;
        self.kept += o.kept;
        self.kept_bytes += o.kept_bytes;
    }
}

/// Deletes the content of a folder and keeps the folder. `keep` receives each item and may preserve it; from a
/// preserved folder, only the content goes. An open installer may have just created it.
///
/// Junctions and links are never followed: nothing outside `dir` is touched.
pub fn empty_dir(dir: &Path, keep: &dyn Fn(&scan::Entry) -> bool) -> Freed {
    fn go(dir: &Path, buf: &mut Vec<u64>, keep: &dyn Fn(&scan::Entry) -> bool, out: &mut Freed) -> bool {
        let mut items: Vec<scan::Entry> = vec![];
        let ok =
            scan::read_dir(&format!("{}\\", scan::long(dir).trim_end_matches('\\')), buf, |e| items.push(e)).is_ok();
        let mut empty = ok;
        for e in items {
            let p = dir.join(&e.name);
            if e.dir {
                let clear = go(&p, buf, keep, out);
                if clear && !keep(&e) {
                    empty &= std::fs::remove_dir(scan::long(&p)).is_ok();
                } else {
                    empty = false;
                }
            } else if keep(&e) {
                empty = false;
            } else {
                empty &= remove(&p, e.disk, out);
            }
        }
        empty
    }
    let mut out = Freed::default();
    if dir.parent().is_some() {
        go(dir, &mut vec![], keep, &mut out);
    }
    out
}

pub fn remove_files(files: &[PathBuf]) -> Freed {
    let mut out = Freed::default();
    for f in files {
        // Only ordinary files: a symbolic link would delete the reference, not the space that was counted.
        if let Ok(m) = std::fs::symlink_metadata(f) {
            if m.is_file() {
                remove(f, m.len(), &mut out);
            }
        }
    }
    out
}

fn remove(p: &Path, bytes: u64, out: &mut Freed) -> bool {
    let long = scan::long(p);
    let mut ok = std::fs::remove_file(&long).is_ok();
    if !ok {
        // Read-only prevents deletion, but doesn't mean that the file is in use.
        if let Ok(m) = std::fs::metadata(&long) {
            let mut a = m.permissions();
            if a.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                a.set_readonly(false);
                ok = std::fs::set_permissions(&long, a).is_ok() && std::fs::remove_file(&long).is_ok();
            }
        }
    }
    if ok {
        out.bytes += bytes;
        out.files += 1;
    } else {
        out.kept += 1;
        out.kept_bytes += bytes;
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    #[test]
    fn empties_and_keeps_what_is_in_use() {
        let r = temp_dir("wipe");
        let d = r.join("cache");
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::write(d.join("a/b/x.bin"), vec![0u8; 9000]).unwrap();
        std::fs::write(d.join("new.log"), b"1").unwrap();
        std::fs::write(d.join("in-use.bin"), vec![0u8; 5000]).unwrap();
        std::fs::write(r.join("outside.txt"), b"stays").unwrap();
        // Without delete sharing, the way a program that is using the file does it.
        use std::os::windows::fs::OpenOptionsExt;
        let lock = std::fs::OpenOptions::new().read(true).share_mode(1).open(d.join("in-use.bin")).unwrap();
        let f = empty_dir(&d, &|e| e.name == "new.log");
        assert_eq!((f.files, f.kept), (1, 1), "{f:?}");
        assert!(f.bytes >= 9000 && f.kept_bytes >= 5000);
        assert!(d.exists() && !d.join("a").exists() && d.join("new.log").exists() && r.join("outside.txt").exists());
        drop(lock);
        let f = remove_files(&[d.join("in-use.bin"), d.join("nothing"), r.clone()]);
        assert_eq!((f.files, f.bytes, f.kept), (1, 5000, 0));
        std::fs::remove_dir_all(r).unwrap();
    }

    #[test]
    fn refuses_the_root_of_a_drive() {
        assert_eq!(empty_dir(Path::new(r"Q:\"), &|_| false), Freed::default());
    }
}
