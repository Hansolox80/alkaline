use serde::Serialize;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The file that makes a copy portable, next to the executable. The .zip brings it and the installer doesn't.
pub const PORTABLE: &str = "portable.txt";

/// What the installer leaves beside the executable, and no other package has.
const UNINSTALLER: &str = "uninstall.exe";

/// How this copy came to the PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Package {
    Installed,
    /// From the .zip.
    Portable,
    /// An executable by itself, such as one just compiled.
    Loose,
}

impl Package {
    pub fn of_this() -> Self {
        Self::of(std::env::current_exe().unwrap_or_default().parent().unwrap_or(Path::new("")))
    }

    fn of(app: &Path) -> Self {
        match (app.join(PORTABLE).is_file(), app.join(UNINSTALLER).is_file()) {
            (true, _) => Self::Portable,
            (_, true) => Self::Installed,
            _ => Self::Loose,
        }
    }
}

/// Where alkaline keeps its files. Installed, everything but `local` is `%APPDATA%\alkaline\`.
///
/// The portable copy uses the `data` folder beside it: the settings go along to any PC, and what was measured in each
/// PC has a folder of its own, because the history of one says nothing about another.
#[derive(Clone, Debug)]
pub struct Paths {
    /// Histories and measurements of this PC.
    pub root: PathBuf,
    /// `config.json`.
    pub settings: PathBuf,
    /// What is needed to give Windows back its original state. Always in the account that was changed: anywhere else it
    /// would be wrong, and every copy of alkaline on this PC has to see the same list.
    pub undo: PathBuf,
    /// Big files that can be downloaded again: `%LOCALAPPDATA%\alkaline\`, which doesn't follow the person to other PCs.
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
        let roaming = of("APPDATA").unwrap_or_else(|| std::env::temp_dir().join("alkaline"));
        let local = of("LOCALAPPDATA").unwrap_or_else(|| roaming.clone());
        let exe = std::env::current_exe().unwrap_or_default();
        Self::of_copy(exe.parent().unwrap_or(Path::new("")), roaming, local, this_pc)
    }

    /// The folders of the copy of alkaline that is in `app`. `pc` tells one PC from another.
    pub(super) fn of_copy(app: &Path, roaming: PathBuf, local: PathBuf, pc: impl FnOnce() -> String) -> Self {
        if app.join(PORTABLE).is_file() {
            let settings = app.join("data");
            let root = settings.join(format!("pc-{}", pc()));
            // On a disc or in a folder of another account there is no place for them, and nothing would be saved.
            if can_write(&settings) && can_write(&root) {
                return Self { root, settings, undo: roaming, local };
            }
        }
        Self { local, ..Self::at(roaming) }
    }

    pub fn at(root: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&root);
        Self { local: root.clone(), settings: root.clone(), undo: root.clone(), root }
    }

    /// Where WebView2 keeps the files of a window, with the last options chosen in the screens. `None` = the place that
    /// Windows has for it, which every copy of alkaline in this account shares.
    pub fn browser(&self, window: &str) -> Option<PathBuf> {
        // Only in a folder chosen by hand is everything in the same place.
        (self.local == self.root).then(|| self.root.join("webview").join(window))
    }

    pub fn is_portable(&self) -> bool {
        self.settings != self.undo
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

/// Tells one installation of Windows from another, without its name or its real identifier.
fn this_pc() -> String {
    use super::reg::{read_str, Hive};
    let id = read_str(Hive::Hklm, r"SOFTWARE\Microsoft\Cryptography", "MachineGuid").unwrap_or_default();
    let hash = super::signature::sha256(id.as_bytes(), |_| true).ok().flatten().unwrap_or_default();
    hash.chars().take(8).collect()
}

/// Creates the folder if needed and tries it for real: the permissions of Windows don't tell about a protected drive.
fn can_write(dir: &Path) -> bool {
    let test = dir.join(format!("write-{}.tmp", std::process::id()));
    let ok = std::fs::create_dir_all(dir).is_ok() && std::fs::write(&test, b"").is_ok();
    let _ = std::fs::remove_file(test);
    ok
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
pub fn write_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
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
        // The folder of a long name of user comes in its short form (RUNNER~1), and the program works with the real one.
        let all = std::env::temp_dir();
        let real = all.canonicalize().unwrap_or(all).to_string_lossy().trim_start_matches(r"\\?\").to_string();
        PathBuf::from(real).join(format!("alkaline-test-{}", std::process::id()))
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
    fn a_portable_copy_keeps_its_files_beside_it() {
        let d = temp_dir("portable");
        let app = d.join("usb");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join(PORTABLE), "").unwrap();
        let (roaming, local) = (d.join("roaming"), d.join("local"));
        let p = Paths::of_copy(&app, roaming.clone(), local.clone(), || "1f".into());
        assert!(p.is_portable());
        assert_eq!((&p.settings, &p.root), (&app.join("data"), &app.join("data").join("pc-1f")));
        // Undoing only makes sense in the Windows that was changed.
        assert_eq!((&p.undo, &p.local), (&roaming, &local));
        assert!(!roaming.exists() && !local.exists(), "opening it leaves nothing in the account");
        // The settings go along; the history of a PC doesn't follow to the next one.
        let other = Paths::of_copy(&app, roaming, local, || "2e".into());
        assert!(other.settings == p.settings && other.root != p.root);
        assert_eq!(std::fs::read_dir(&p.root).unwrap().count(), 0, "the test of the folder leaves nothing behind");
        // The package has the mark, under the same name.
        assert!(Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts").join(PORTABLE).is_file());
    }

    #[test]
    fn a_folder_chosen_by_hand_also_holds_what_the_browser_keeps() {
        // Or a test would change the options that the person chose in the screens of their own alkaline.
        let d = temp_dir("by-hand");
        let p = Paths::at(d.clone());
        assert_eq!(p.browser("main"), Some(d.join("webview").join("main")));
        assert_ne!(p.browser("main"), p.browser("scene"), "different arguments can't share a folder");
        // The copies of the person use the place that Windows has for it, one per account.
        let app = d.join("app");
        let of = |app: &Path| Paths::of_copy(app, d.join("roaming"), d.join("local"), || "1f".into());
        assert_eq!(of(&app).browser("main"), None);
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join(PORTABLE), "").unwrap();
        assert!(of(&app).is_portable() && of(&app).browser("main").is_none());
    }

    #[test]
    fn without_the_mark_everything_stays_in_the_account() {
        let d = temp_dir("installed");
        let p = Paths::of_copy(&d.join("app"), d.join("roaming"), d.join("local"), || "1f".into());
        assert!(!p.is_portable() && !d.join("app").exists());
        assert!([&p.root, &p.settings, &p.undo].iter().all(|x| **x == d.join("roaming")));
        assert_eq!(p.local, d.join("local"));
    }

    #[test]
    fn a_copy_tells_how_it_came_to_the_pc() {
        let d = temp_dir("package");
        assert_eq!(Package::of(&d), Package::Loose);
        std::fs::write(d.join(UNINSTALLER), "").unwrap();
        assert_eq!(Package::of(&d), Package::Installed);
        // The mark also decides where the files stay, so it wins.
        std::fs::write(d.join(PORTABLE), "").unwrap();
        assert_eq!(Package::of(&d), Package::Portable);
        // The installer writes it under the same name.
        let installer = include_str!("../../installer/alkaline.nsi");
        assert!(installer.contains(&format!(r#"WriteUninstaller "$INSTDIR\{UNINSTALLER}""#)));
    }

    #[test]
    fn a_portable_copy_without_a_place_to_write_uses_the_account() {
        let d = temp_dir("portable-locked");
        std::fs::write(d.join(PORTABLE), "").unwrap();
        // A file where the folder should be is as good as a protected drive.
        std::fs::write(d.join("data"), "").unwrap();
        let p = Paths::of_copy(&d, d.join("roaming"), d.join("local"), || "1f".into());
        assert!(!p.is_portable() && p.root == d.join("roaming"));
    }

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
