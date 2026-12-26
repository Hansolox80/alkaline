//! The Windows of the tests: what a change writes stays in the memory of this process and is read back from there.
//!
//! Only in test builds. The functions of `core` that write to Windows hand the value over here, and the ones that read look
//! here first. A test can prepare any state of Windows and see a change applied, compared and undone, without touching the
//! PC that runs it.

use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

static STATE: Mutex<BTreeMap<String, Value>> = Mutex::new(BTreeMap::new());

pub fn get<T: DeserializeOwned>(what: &str) -> Option<T> {
    serde_json::from_value(STATE.lock().get(&what.to_lowercase())?.clone()).ok()
}

/// Always `true`: whoever writes ends there.
pub fn put<T: Serialize>(what: &str, value: &T) -> bool {
    STATE.lock().insert(what.to_lowercase(), serde_json::to_value(value).unwrap());
    true
}

/// What was written under `what`, without that part of the name.
pub fn under(what: &str) -> Vec<String> {
    let what = what.to_lowercase();
    STATE.lock().keys().filter_map(|k| k.strip_prefix(&what).map(String::from)).collect()
}

/// Stands right before the calls that change Windows for good. A test that gets here forgot to prepare what it changes: it
/// stops, and the PC that runs it stays as it was.
pub fn stop(what: &str) {
    panic!("a test would change the real Windows: {what}");
}

/// Forgets what starts with `what`: reading goes back to the real Windows.
pub fn forget(what: &str) {
    let what = what.to_lowercase();
    STATE.lock().retain(|k, _| !k.starts_with(&what));
}

#[cfg(test)]
mod tests {
    use super::stop;
    use std::path::Path;

    /// What changes Windows, a component or the PC. The names appear only where they are called.
    const CHANGES: [&str; 34] = [
        "ChangeDisplaySettingsExW",
        "ChangeServiceConfigW",
        "CM_Reenumerate_DevNode",
        "ControlService",
        "NtSetSystemInformation",
        "PowerDeleteScheme",
        "PowerDuplicateScheme",
        "PowerSetActiveScheme",
        "PowerWriteACValueIndex",
        "RegCreateKeyExW",
        "RegDeleteKeyExW",
        "RegDeleteValueW",
        "RegRestoreKeyW",
        "RegSetValueExW",
        "SetInterfaceDnsSettings",
        "SetupDiCallClassInstaller",
        "SHEmptyRecycleBinW",
        "ShellExecuteExW",
        "ShellExecuteW",
        "SPI_SETFILTERKEYS",
        "SPI_SETMOUSE",
        "StartServiceW",
        ".DeleteTask",
        ".RegisterTask",
        ".SetEnabled",
        "\"CreateRestorePoint\"",
        "\"defrag.exe\"",
        "\"ipconfig.exe\"",
        "\"powercfg.exe\"",
        "\"shutdown.exe\"",
        "\"--accept-package-agreements\"",
        "\"msiexec.exe\"",
        "n.set_fan(",
        "n.set_power_limit(",
    ];
    /// Where the tests write for real, to a place that is theirs.
    const THEIRS: [(&str, &str); 1] = [("core/reg.rs", "remove_empty")];

    fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
        for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()) {
            if f.is_dir() {
                sources(&f, out);
            } else if f.extension().is_some_and(|x| x == "rs") {
                out.push((f.to_string_lossy().replace('\\', "/"), std::fs::read_to_string(&f).unwrap()));
            }
        }
    }

    /// The functions of a file, with their names. Each one ends at the bracket with the indentation of its first line.
    fn functions(code: &str) -> Vec<(&str, String)> {
        let mut out: Vec<(&str, String)> = vec![];
        let mut end = None;
        // The tests come last in every file.
        for line in code.split("\nmod tests {").next().unwrap_or_default().lines() {
            let text = line.trim_start();
            let signature = text.split('(').next().unwrap_or_default();
            if end.is_none() && signature.split(' ').any(|w| w == "fn") && !line.ends_with('}') && !line.ends_with(';')
            {
                let name = signature.rsplit(' ').next().unwrap_or_default().split('<').next().unwrap_or_default();
                out.push((name, String::new()));
                end = Some(format!("{}}}", &line[..line.len() - text.len()]));
            }
            if let (Some(e), Some((_, body))) = (&end, out.last_mut()) {
                body.push_str(line);
                body.push('\n');
                if line == e {
                    end = None;
                }
            }
        }
        out
    }

    /// The tests also run on the PC of whoever develops alkaline. This one only reads the code: with a stop missing,
    /// calling the function would do the damage.
    #[test]
    fn everything_that_changes_windows_stops_before_it_in_a_test() {
        let mut files = vec![];
        sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let (mut found, mut open) = (std::collections::BTreeSet::new(), vec![]);
        for (file, code) in files.iter().filter(|(f, _)| !f.ends_with("core/pretend.rs")) {
            for (name, body) in functions(code) {
                for what in CHANGES.iter().filter(|c| body.contains(**c)) {
                    found.insert(*what);
                    // `put` ends the function: whoever asks with `get` first still needs a stop below.
                    let ends = ["pretend::stop(", "if pretend::put(", "|k| super::pretend::put("];
                    let guarded = ends.iter().any(|e| body.contains(e));
                    let theirs = THEIRS.iter().any(|(f, n)| file.ends_with(f) && *n == name);
                    if !guarded && !theirs {
                        open.push(format!("{}: {name} ({what})", file.rsplit("/src/").next().unwrap_or(file)));
                    }
                }
            }
        }
        assert!(open.is_empty(), "{open:#?}");
        let gone: Vec<_> = CHANGES.iter().filter(|c| !found.contains(**c)).collect();
        assert!(gone.is_empty(), "no longer in the code: {gone:?}");
    }

    #[test]
    #[should_panic(expected = "a test would change the real Windows: the recycle bin")]
    fn a_test_that_gets_there_stops() {
        stop("the recycle bin");
    }
}
