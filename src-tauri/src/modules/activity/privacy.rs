//! Who is using (or was the last to use) the microphone and the camera, according to Windows' privacy log.

use crate::core::reg::{self, Hive, RegValue};
use crate::core::win::{boot_time_ms, file_info};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;

const STORE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Access {
    /// "microphone" or "webcam"
    device: &'static str,
    app: String,
    in_use: bool,
    started: u64,
    stopped: Option<u64>,
}

/// FILETIME (100 ns since 1601) → ms since 1970.
fn ms(ft: u64) -> u64 {
    (ft / 10_000).saturating_sub(11_644_473_600_000)
}

fn qword(hive: Hive, key: &str, name: &str) -> Option<u64> {
    match reg::read(hive, key, name).ok().flatten()? {
        RegValue::Qword(v) => Some(v),
        _ => None,
    }
}

/// "C:#Program Files#App#app.exe" → description of the file, or the name of the executable. A program that updates itself
/// into a new folder leaves the old one in the log, without the file.
fn desktop_name(key: &str) -> String {
    use parking_lot::Mutex;
    static CACHE: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    let path = key.replace('#', "\\");
    let mut g = CACHE.lock();
    g.get_or_insert_with(HashMap::new)
        .entry(key.to_string())
        .or_insert_with(|| {
            let file =
                || Path::new(path.rsplit('\\').next().unwrap_or(&path)).file_stem().map(|n| n.to_string_lossy().into());
            file_info(&path).description.or_else(file).unwrap_or_else(|| path.clone())
        })
        .clone()
}

/// "Microsoft.WindowsCamera_8wekyb3d8bbwe" → "WindowsCamera"
fn package_name(key: &str) -> String {
    let n = key.split('_').next().unwrap_or(key);
    n.rsplit('.').next().unwrap_or(n).to_string()
}

/// Is it in use since `start`? Windows writes the end when the program lets go of the device: whoever crashed, or was running
/// when the PC went off, would seem to be listening until today. `exe` isn't known in the apps of the Store.
fn is_open(start: u64, stop: u64, boot: u64, exe: Option<&str>, running: &HashSet<String>) -> bool {
    stop == 0 && start >= boot && exe.is_none_or(|e| running.contains(&e.to_lowercase()))
}

/// How many programs each device keeps.
const MOST: usize = 12;

/// Each program once per device, with its newest use, and the ones in use first.
fn newest(mut all: Vec<Access>) -> Vec<Access> {
    all.sort_by_key(|a| (!a.in_use, std::cmp::Reverse(a.stopped.unwrap_or(a.started))));
    let mut seen: HashSet<(&str, String)> = HashSet::new();
    let mut kept: HashMap<&str, usize> = HashMap::new();
    all.retain(|a| {
        let n = kept.entry(a.device).or_default();
        let shown = *n < MOST && seen.insert((a.device, a.app.to_lowercase()));
        *n += shown as usize;
        shown
    });
    all
}

/// `running` has the names of the processes that exist now, in lowercase.
pub fn list(running: &HashSet<String>) -> Vec<Access> {
    let boot = boot_time_ms();
    let mut out = vec![];
    for device in ["microphone", "webcam"] {
        // System services use HKLM; the person's programs use HKCU.
        for hive in [Hive::Hkcu, Hive::Hklm] {
            let root = format!(r"{STORE}\{device}");
            let packed = reg::subkeys(hive, &root).into_iter().filter(|k| k != "NonPackaged");
            let desktop = format!(r"{root}\NonPackaged");
            let all = packed.map(|k| (format!(r"{root}\{k}"), package_name(&k), None)).chain(
                reg::subkeys(hive, &desktop).into_iter().map(|k| {
                    let exe = k.rsplit('#').next().map(str::to_string);
                    (format!(r"{desktop}\{k}"), desktop_name(&k), exe)
                }),
            );
            for (key, app, exe) in all {
                let Some(start) = qword(hive, &key, "LastUsedTimeStart").filter(|v| *v > 0) else { continue };
                let stop = qword(hive, &key, "LastUsedTimeStop").unwrap_or(0);
                out.push(Access {
                    device,
                    app,
                    in_use: is_open(ms(start), stop, boot, exe.as_deref(), running),
                    started: ms(start),
                    stopped: (stop > 0).then(|| ms(stop)),
                });
            }
        }
    }
    newest(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_ended_without_warning_is_not_in_use() {
        let running = HashSet::from(["discord.exe".to_string()]);
        let open = |start, stop, exe| is_open(start, stop, 100, exe, &running);
        assert!(open(200, 0, Some("Discord.exe")));
        assert!(!open(200, 250, Some("Discord.exe")));
        // The PC was turned off, or stopped with a blue screen, in the middle of a call.
        assert!(!open(50, 0, Some("Discord.exe")));
        // The program crashed.
        assert!(!open(200, 0, Some("obs64.exe")));
        // An app of the Store has no executable in the log.
        assert!(open(200, 0, None));
    }

    #[test]
    fn a_program_that_updated_into_another_folder_appears_once() {
        let used =
            |device, app: &str, in_use, started, stopped| Access { device, app: app.into(), in_use, started, stopped };
        let all = newest(vec![
            used("microphone", "Discord", false, 100, Some(150)),
            used("microphone", "OBS Studio", false, 50, Some(60)),
            used("webcam", "Discord", false, 500, Some(600)),
            used("microphone", "discord", true, 80, None),
        ]);
        let seen: Vec<_> = all.iter().map(|a| (a.device, a.app.as_str(), a.in_use)).collect();
        assert_eq!(
            seen,
            [("microphone", "discord", true), ("webcam", "Discord", false), ("microphone", "OBS Studio", false)]
        );
    }

    #[test]
    fn many_programs_with_the_microphone_do_not_hide_who_used_the_camera() {
        let one = |device, n: u64| Access {
            device,
            app: format!("App {n}"),
            in_use: false,
            started: n,
            stopped: Some(n + 1),
        };
        let all = newest((0..60).map(|n| one("microphone", 1000 + n)).chain([one("webcam", 1)]).collect());
        assert_eq!(all.iter().filter(|a| a.device == "webcam").count(), 1);
        assert_eq!(all.iter().filter(|a| a.device == "microphone").count(), MOST);
        assert_eq!(all[0].app, "App 1059");
    }

    #[test]
    fn names_and_dates() {
        assert_eq!(package_name("Microsoft.WindowsCamera_8wekyb3d8bbwe"), "WindowsCamera");
        assert_eq!(desktop_name("C:#not#there#discord.exe"), "discord");
        assert_eq!(desktop_name("C:#not#there#Tool.EXE"), "Tool");
        assert_eq!(ms(133_444_736_000_000_000), 1_700_000_000_000);
    }
}
