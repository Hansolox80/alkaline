//! Local log of internal failures. The executable has no console: without this file, a failure in the background would
//! go unnoticed. It never leaves this PC.

use super::branding::{APP_NAME, APP_VERSION};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const FILE: &str = "errors.log";
const MAX: u64 = 256 << 10;

pub fn install(root: &Path) {
    static ONCE: OnceLock<()> = OnceLock::new();
    let file = root.join(FILE);
    ONCE.get_or_init(|| {
        let default = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            default(info);
            let thread = std::thread::current();
            let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
            add(&file, &format!("[{}] {at}: {}", thread.name().unwrap_or("?"), text(info.payload())));
        }));
    });
}

fn text(p: &(dyn std::any::Any + Send)) -> &str {
    p.downcast_ref::<&str>().copied().or_else(|| p.downcast_ref::<String>().map(String::as_str)).unwrap_or("?")
}

fn add(file: &Path, line: &str) {
    let big = std::fs::metadata(file).is_ok_and(|m| m.len() > MAX);
    let mut o = std::fs::OpenOptions::new();
    if big {
        o.write(true).truncate(true);
    } else {
        o.create(true).append(true);
    }
    if let Ok(mut f) = o.open(file) {
        let _ = writeln!(f, "{} {APP_NAME} {APP_VERSION} {line}", now());
    }
}

/// Local time, the way the person reads it.
fn now() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// The file, if a failure was ever logged.
pub fn existing(root: &Path) -> Option<PathBuf> {
    Some(root.join(FILE)).filter(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    #[test]
    fn logs_and_starts_over_when_too_big() {
        let d = temp_dir("errors");
        assert!(existing(&d).is_none());
        let f = d.join(FILE);
        add(&f, "[a] x.rs:1: first");
        add(&f, "[b] y.rs:2: second");
        let t = std::fs::read_to_string(&f).unwrap();
        assert_eq!(t.lines().count(), 2);
        assert!(t.starts_with("20") && t.contains("[a] x.rs:1: first"), "{t}");
        std::fs::write(&f, vec![b'x'; MAX as usize + 1]).unwrap();
        add(&f, "[c] z.rs:3: fresh start");
        assert_eq!(std::fs::read_to_string(existing(&d).unwrap()).unwrap().lines().count(), 1);
    }

    #[test]
    fn a_failure_in_another_thread_goes_to_the_file() {
        let d = temp_dir("errors-hook");
        install(&d);
        let t = std::thread::Builder::new().name("example".into()).spawn(|| panic!("on purpose")).unwrap();
        assert!(t.join().is_err());
        let t = std::fs::read_to_string(existing(&d).unwrap()).unwrap();
        let l = t.lines().find(|l| l.contains("[example]")).unwrap_or_else(|| panic!("{t}"));
        assert!(l.contains("errlog.rs:") && l.ends_with(": on purpose"), "{l}");
    }

    #[test]
    fn messages_of_any_type() {
        assert_eq!(text(&"fixed"), "fixed");
        assert_eq!(text(&"built".to_string()), "built");
        assert_eq!(text(&7), "?");
    }
}
