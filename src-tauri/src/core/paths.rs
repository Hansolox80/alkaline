use std::io::Write;
use std::path::{Path, PathBuf};

/// Everything alkaline saves lives in `%APPDATA%\alkaline\`. Big files that can be downloaded again live in
/// `%LOCALAPPDATA%\alkaline\`, which doesn't follow the person to other PCs.
#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
    pub local: PathBuf,
}

/// A file that ships with the app: next to the executable (portable and installed). Only in development does the source
/// folder count too: on any other PC, someone could create that path and the elevated app would run whatever was in it.
pub fn beside_exe(name: &str) -> Option<PathBuf> {
    let near = std::env::current_exe().ok()?.parent()?.join(name);
    let dev = || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources").join(name);
    [Some(near), cfg!(debug_assertions).then(dev)].into_iter().flatten().find(|p| p.is_file())
}

impl Paths {
    pub fn discover() -> Self {
        // A data folder chosen by hand holds everything.
        if let Some(chosen) = std::env::var_os("ALKALINE_DATA_DIR") {
            return Self::at(PathBuf::from(chosen));
        }
        let of = |var: &str| std::env::var_os(var).map(|p| PathBuf::from(p).join("alkaline"));
        let root = of("APPDATA").unwrap_or_else(|| std::env::temp_dir().join("alkaline"));
        let local = of("LOCALAPPDATA").unwrap_or_else(|| root.clone());
        Self { local, ..Self::at(root) }
    }

    pub fn at(root: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&root);
        Self { local: root.clone(), root }
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    pub fn dir(&self, name: &str) -> PathBuf {
        let p = self.root.join(name);
        let _ = std::fs::create_dir_all(&p);
        p
    }
}

/// An antivirus or a backup may hold the file for an instant. Insists for up to a second before giving up.
pub fn insist<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    for _ in 0..20 {
        match f() {
            // Access denied, sharing violation and lock violation.
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                std::thread::sleep(std::time::Duration::from_millis(50))
            }
            r => return r,
        }
    }
    f()
}

/// Writes to a temporary file, flushes and renames: a power cut never leaves half a file behind.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    // Two requests for the same file would use the same temporary one, and one would take the other's.
    static TURN: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let _turn = TURN.lock();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    insist(|| std::fs::rename(&tmp, path))
}

/// Texts are saved as messages, so that they can be shown later in another language.
pub fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    let data = crate::i18n::saving(|| serde_json::to_vec_pretty(value)).map_err(std::io::Error::other)?;
    write_atomic(path, &data)
}

/// Reads JSON. If the file exists but is damaged, keeps a `.corrupt` copy and returns `None`.
pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let data = insist(|| std::fs::read(path)).ok()?;
    match serde_json::from_slice(&data) {
        Ok(v) => Some(v),
        Err(_) => {
            let _ = std::fs::copy(path, path.with_extension("corrupt"));
            None
        }
    }
}

/// An empty folder for one test. All of them go away when the tests end.
#[cfg(test)]
pub fn temp_dir(tag: &str) -> PathBuf {
    extern "C" {
        fn atexit(f: extern "C" fn()) -> i32;
    }
    extern "C" fn clean() {
        let _ = std::fs::remove_dir_all(&*ALL);
    }
    static ALL: std::sync::LazyLock<PathBuf> = std::sync::LazyLock::new(|| {
        unsafe { atexit(clean) };
        std::env::temp_dir().join(format!("alkaline-test-{}", std::process::id()))
    });
    let p = ALL.join(tag);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simultaneous_writes_do_not_trample_each_other() {
        let f = temp_dir("together").join("a.json");
        std::thread::scope(|s| {
            for n in 0..6u32 {
                let f = &f;
                s.spawn(move || (0..25).for_each(|_| write_json(f, &vec![n; 200]).unwrap()));
            }
        });
        let v: Vec<u32> = read_json(&f).unwrap();
        assert!(v.len() == 200 && v.iter().all(|x| *x == v[0]));
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_tmp() {
        let d = temp_dir("atomic");
        let f = d.join("a.json");
        write_json(&f, &vec![1, 2]).unwrap();
        write_json(&f, &vec![3]).unwrap();
        assert_eq!(read_json::<Vec<i32>>(&f), Some(vec![3]));
        assert!(!f.with_extension("tmp").exists());
    }

    #[test]
    fn damaged_json_is_preserved() {
        let d = temp_dir("corrupt");
        let f = d.join("a.json");
        std::fs::write(&f, b"{oops").unwrap();
        assert_eq!(read_json::<Vec<i32>>(&f), None);
        assert!(f.with_extension("corrupt").exists());
    }
}
