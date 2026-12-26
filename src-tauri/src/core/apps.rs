//! Background programs: listing, closing them safely and opening them again.

use super::cmdline::expand;
use super::reg::{self, Hive};
use super::sys::protected::is_protected;
use super::win::{file_info, kill_process, process_path, processes, shell_open};
use super::{elevation, folders, procs, store, Res};
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Where OpenRGB is: installed for everyone, only for this account or, unpacked in any other folder, open right now.
pub fn openrgb() -> Option<PathBuf> {
    [r"%ProgramFiles%\OpenRGB\OpenRGB.exe", r"%LOCALAPPDATA%\Programs\OpenRGB\OpenRGB.exe"]
        .iter()
        .map(|p| PathBuf::from(expand(p)))
        .find(|p| p.is_file())
        .or_else(|| {
            let open = processes().into_iter().find(|p| p.name.eq_ignore_ascii_case("OpenRGB.exe"))?;
            process_path(open.pid).map(PathBuf::from)
        })
}

/// A row of the list of installed programs of Windows.
#[derive(Clone, Debug, Default)]
pub struct Installed {
    pub title: String,
    pub version: Option<String>,
    pub folder: Option<String>,
}

pub fn installed() -> Vec<Installed> {
    const KEY: &str = r"Microsoft\Windows\CurrentVersion\Uninstall";
    let roots = [
        (Hive::Hkcu, format!(r"SOFTWARE\{KEY}")),
        (Hive::Hklm, format!(r"SOFTWARE\{KEY}")),
        (Hive::Hklm, format!(r"SOFTWARE\WOW6432Node\{KEY}")),
    ];
    let mut out = vec![];
    for (hive, root) in roots {
        for sub in reg::subkeys(hive, &root) {
            let key = format!(r"{root}\{sub}");
            let text = |name: &str| reg::read_str(hive, &key, name).filter(|v| !v.trim().is_empty());
            let Some(title) = text("DisplayName") else { continue };
            // Without the folder, the icon is usually the program itself: "C:\...\app.exe,0".
            let icon = || {
                let i = text("DisplayIcon")?;
                let i = i.trim_matches('"').split(',').next()?.trim_matches('"').to_string();
                Path::new(&i).parent().map(|p| p.to_string_lossy().into_owned())
            };
            let folder = text("InstallLocation").map(|f| f.trim_matches('"').to_string()).or_else(icon);
            out.push(Installed { title, version: text("DisplayVersion"), folder });
        }
    }
    out
}

/// An open program that can be closed without affecting Windows.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct App {
    /// Name of the executable.
    pub exe: String,
    pub title: String,
    pub path: String,
    pub memory: u64,
    pub processes: u32,
    /// Has a window open right now.
    pub window: bool,
}

/// Processes of the current session, without the ones from Windows, the protected ones and alkaline's own.
fn mine() -> Vec<procs::Proc> {
    let l = procs::list(false);
    let me = std::process::id();
    let session = l.iter().find(|p| p.pid == me).map(|p| p.session);
    l.into_iter().filter(|p| Some(p.session) == session && p.pid != me && !is_protected(&p.name)).collect()
}

/// Name to show. The list refreshes every few seconds, and the name of a file doesn't change.
fn title(path: &str, exe: &str) -> String {
    static KNOWN: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    let mut g = KNOWN.lock();
    let known = g.get_or_insert_with(HashMap::new);
    if let Some(t) = known.get(path) {
        return t.clone();
    }
    let t = store::name_of(path).or_else(|| file_info(path).description);
    let t = t.unwrap_or_else(|| exe.trim_end_matches(".exe").to_string());
    known.insert(path.to_string(), t.clone());
    t
}

/// Parts of Windows installed outside its folder, and command-line tools.
fn is_system(path: &str) -> bool {
    let p = path.to_lowercase();
    // Without GameInput and the Xbox service, games stop receiving the controller's input.
    let parts = [
        r"\windows defender\",
        r"\windowsapps\microsoftwindows.",
        r"\usr\bin\",
        r"\gameinput\",
        r"\microsoft gameinput\",
        r"\xboxservice\",
    ];
    parts.iter().any(|x| p.contains(x))
}

pub fn running() -> Vec<App> {
    let windows = visible_windows();
    let mut by: HashMap<String, App> = HashMap::new();
    let win = folders::windows().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
    for p in mine() {
        let a = by.entry(p.name.to_lowercase()).or_insert_with(|| App {
            exe: p.name.clone(),
            title: String::new(),
            path: String::new(),
            memory: 0,
            processes: 0,
            window: false,
        });
        a.memory += p.memory;
        a.processes += 1;
        a.window |= windows.contains_key(&p.pid);
        if a.path.is_empty() {
            a.path = process_path(p.pid).unwrap_or_default();
        }
    }
    let mut out: Vec<App> = by
        .into_values()
        // Without a path it can't be opened again; inside the Windows folder it belongs to the system.
        .filter(|a| !a.path.is_empty() && !a.path.to_lowercase().starts_with(&win) && !is_system(&a.path))
        .map(|a| App { title: title(&a.path, &a.exe), ..a })
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.memory));
    out
}

/// Visible windows with a title, by process.
fn visible_windows() -> HashMap<u32, Vec<isize>> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let out = &mut *(l.0 as *mut HashMap<u32, Vec<isize>>);
        if IsWindowVisible(h).as_bool() && GetWindowTextLengthW(h) > 0 {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            out.entry(pid).or_default().push(h.0 as isize);
        }
        true.into()
    }
    let mut out = HashMap::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Closed {
    /// Paths of the programs that closed, to open them again later.
    pub closed: Vec<String>,
    /// Programs that stayed open, probably with something to save.
    pub kept: Vec<String>,
}

/// Asks each program to close. One that keeps a window open after the request may have unsaved work, and stays.
pub fn close(names: &[String]) -> Closed {
    let wanted: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    let targets: Vec<procs::Proc> = mine().into_iter().filter(|p| wanted.contains(&p.name.to_lowercase())).collect();
    if targets.is_empty() {
        return Closed::default();
    }
    let paths: HashMap<String, String> =
        targets.iter().filter_map(|p| Some((p.name.to_lowercase(), process_path(p.pid)?))).collect();
    let windows = visible_windows();
    let mut asked = false;
    for h in targets.iter().filter_map(|p| windows.get(&p.pid)).flatten() {
        asked = true;
        unsafe {
            let _ = PostMessageW(Some(HWND(*h as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    let alive = || -> Vec<procs::Proc> {
        let now = procs::list(false);
        targets.iter().filter(|t| now.iter().any(|p| p.pid == t.pid && p.created == t.created)).cloned().collect()
    };
    let t = Instant::now();
    while asked && t.elapsed() < Duration::from_secs(4) && !alive().is_empty() {
        std::thread::sleep(Duration::from_millis(200));
    }
    let left = alive();
    let windows = visible_windows();
    let holding: Vec<String> =
        left.iter().filter(|p| windows.contains_key(&p.pid)).map(|p| p.name.to_lowercase()).collect();
    for p in left.iter().filter(|p| !holding.contains(&p.name.to_lowercase())) {
        let _ = kill_process(p.pid);
    }
    let left: Vec<String> = alive().iter().map(|p| p.name.to_lowercase()).collect();
    let mut out = Closed::default();
    let mut seen = vec![];
    for p in &targets {
        let k = p.name.to_lowercase();
        if seen.contains(&k) {
            continue;
        }
        if left.contains(&k) {
            out.kept.push(p.name.clone());
        } else if let Some(path) = paths.get(&k) {
            out.closed.push(path.clone());
        }
        seen.push(k);
    }
    out
}

/// Opens the ones that haven't come back by themselves. Returns the ones that didn't open.
pub fn reopen(paths: &[String]) -> Vec<String> {
    let now: Vec<String> = procs::list(false).into_iter().map(|p| p.name.to_lowercase()).collect();
    let mut failed = vec![];
    for p in paths {
        let name = p.rsplit('\\').next().unwrap_or(p);
        if !now.contains(&name.to_lowercase()) && open_as_user(p).is_err() {
            failed.push(name.to_string());
        }
    }
    failed
}

/// When alkaline runs as Administrator, Explorer opens the program with the person's normal rights.
pub fn open_as_user(path: &str) -> Res<()> {
    if elevation::is_elevated() {
        std::process::Command::new("explorer.exe").raw_arg(format!("\"{path}\"")).spawn()?;
        return Ok(());
    }
    shell_open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_of_windows_stay_out() {
        assert!(is_system(r"C:\ProgramData\Microsoft\Windows Defender\Platform\4.18\x.exe"));
        assert!(is_system(r"C:\Program Files\WindowsApps\MicrosoftWindows.Client.WebExperience_1_x64__c\Widgets.exe"));
        assert!(is_system(r"C:\Program Files\XboxService\x64\XboxService.exe"));
        assert!(!is_system(r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1_x64__z\Spotify.exe"));
        assert_eq!(title(r"C:\not\there.exe", "there.exe"), "there");
    }

    #[test]
    fn closes_only_what_was_asked() {
        // `ping` with many attempts makes a program without a window. One that the person already had open would be
        // closed too.
        if procs::list(false).iter().any(|p| p.name.eq_ignore_ascii_case("ping.exe")) {
            return eprintln!("there is a ping running on this PC: test skipped");
        }
        let mut p = std::process::Command::new("ping.exe").args(["-n", "60", "127.0.0.1"]).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(close(&["does-not-exist.exe".into()]), Closed::default());
        // Protected ones never make the list.
        assert_eq!(close(&["explorer.exe".into(), "services.exe".into()]), Closed::default());
        let c = close(&["PING.EXE".into()]);
        assert_eq!((c.closed.len(), c.kept.len()), (1, 0), "{c:?}");
        assert!(c.closed[0].to_lowercase().ends_with("ping.exe"));
        assert!(p.wait().is_ok());
    }
}
