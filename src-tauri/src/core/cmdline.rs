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

/// One argument as `CommandLineToArgvW` and the C runtime read it back. The backslashes before a quote count twice.
pub fn quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.into();
    }
    let mut out = String::from('"');
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            _ => {
                let n = if c == '"' { slashes * 2 + 1 } else { slashes };
                out.extend(std::iter::repeat_n('\\', n));
                out.push(c);
                slashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', slashes * 2));
    out.push('"');
    out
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
    // Only the ASCII letters: the lowercase of others, such as "İ", has another size, and the cut would miss.
    let cut = c.to_ascii_lowercase().find(".exe").map(|i| &c[..i + 4]);
    cut.or(options.first().copied()).map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::shake;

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
        // Letters whose lowercase has another size in bytes.
        for gone in [r"C:\İstanbul\İ.EXE", r"C:\GROẞ\ẞẞé.exe", r"C:\KELVIN K\Å.exe"] {
            assert_eq!(t(&format!("{gone}é /tray")), gone);
        }
    }

    #[test]
    fn a_quoted_argument_comes_back_the_same() {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::CommandLineToArgvW;
        let args =
            ["--tab", "hw.gpu", "", r"C:\Users\Ana Lívia\AppData\", r#"say "hi""#, r#"end\"#, r#"a\\"b c"#, "a\tb"];
        let line =
            std::iter::once("x.exe".to_string()).chain(args.iter().map(|a| quote(a))).collect::<Vec<_>>().join(" ");
        let w = wide(&line);
        let back: Vec<String> = unsafe {
            let mut n = 0;
            let list = CommandLineToArgvW(PCWSTR(w.as_ptr()), &mut n);
            std::slice::from_raw_parts(list, n as usize).iter().map(|p| p.to_string().unwrap()).collect()
        };
        assert_eq!(back[1..], args, "{line}");
        assert_eq!(quote("--tab"), "--tab");
    }

    #[test]
    fn expands_variables() {
        assert!(expand(r"%SystemRoot%\x").to_lowercase().ends_with(r"\windows\x"));
        assert_eq!(expand("no variable"), "no variable");
    }

    #[test]
    fn a_damaged_command_stops_nothing() {
        for good in [r#""C:\a b\c.exe" -x "%TEMP%""#, r"C:\Program Files\App\app.exe /min"] {
            shake::text(good, |c| drop((pick(c, &|_| false), quote(c), expand(c))));
        }
    }
}
