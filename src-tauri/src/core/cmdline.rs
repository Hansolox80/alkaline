//! Command lines saved in the registry and in tasks: which program they really open.

use super::win::{from_wide, wide};
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;

/// Replaces `%ProgramFiles%` and other variables with their current value.
pub fn expand(s: &str) -> String {
    let src = wide(s);
    let mut buf = vec![0u16; 4096];
    let n = unsafe { ExpandEnvironmentStringsW(PCWSTR(src.as_ptr()), Some(&mut buf)) } as usize;
    if n == 0 || n > buf.len() {
        return s.to_string();
    }
    from_wide(&buf)
}

/// Program of a command line. Without quotes, Windows tries each space until it finds a file.
pub fn program(command: &str) -> Option<PathBuf> {
    pick(&expand(command), &|p| p.is_file())
}

fn pick(command: &str, exists: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    let c = command.trim();
    if let Some(rest) = c.strip_prefix('"') {
        return Some(PathBuf::from(rest.split('"').next()?)).filter(|p| !p.as_os_str().is_empty());
    }
    let ends = c.char_indices().filter(|(_, ch)| *ch == ' ').map(|(i, _)| i).chain([c.len()]);
    let options: Vec<&str> = ends.map(|i| &c[..i]).filter(|s| !s.trim().is_empty()).collect();
    for o in &options {
        for p in [PathBuf::from(o), PathBuf::from(format!("{o}.exe"))] {
            if exists(&p) {
                return Some(p);
            }
        }
    }
    // None of them exists: the part up to ".exe" is what looks most like a program.
    let cut = c.to_lowercase().find(".exe").map(|i| &c[..i + 4]);
    cut.or(options.first().copied()).map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_program() {
        let files = [r"C:\Program Files\App\app.exe", r"C:\a\b.exe"];
        let exists = |p: &Path| files.iter().any(|f| Path::new(f) == p);
        let t = |c: &str| pick(c, &exists).unwrap().to_string_lossy().into_owned();
        assert_eq!(t(r#""C:\Program Files\App\app.exe" --bg"#), files[0]);
        assert_eq!(t(r"C:\Program Files\App\app.exe --bg /x"), files[0]);
        assert_eq!(t(r"C:\a\b -silent"), files[1]);
        assert_eq!(t(r"C:\Gone Away\x.exe /tray"), r"C:\Gone Away\x.exe");
        assert!(pick("  ", &exists).is_none());
    }

    #[test]
    fn expands_variables() {
        assert!(expand(r"%SystemRoot%\x").to_lowercase().ends_with(r"\windows\x"));
        assert_eq!(expand("no variable"), "no variable");
    }
}
