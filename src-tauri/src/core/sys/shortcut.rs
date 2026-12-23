//! Shortcuts (.lnk): where they point to and with which arguments.

use super::with_com;
use crate::core::win::{from_wide, wide};
use std::path::PathBuf;
use windows::core::{Interface, PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub target: String,
    pub args: String,
}

/// Reads several shortcuts at once. A file that isn't a shortcut, or has no program, becomes `None`.
pub fn resolve(files: Vec<PathBuf>) -> Vec<Option<Link>> {
    let n = files.len();
    with_com(move || Ok(files.iter().map(|f| unsafe { read(&f.to_string_lossy()) }).collect()))
        .unwrap_or_else(|_| vec![None; n])
}

unsafe fn read(path: &str) -> Option<Link> {
    let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
    let p = wide(path);
    link.cast::<IPersistFile>().ok()?.Load(PCWSTR(p.as_ptr()), STGM_READ).ok()?;
    let (mut target, mut args) = ([0u16; 1024], [0u16; 1024]);
    link.GetPath(&mut target, std::ptr::null_mut(), 0).ok()?;
    let _ = link.GetArguments(&mut args);
    let target = from_wide(&target);
    (!target.is_empty()).then(|| Link { target, args: from_wide(&args) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    #[test]
    fn reads_a_shortcut() {
        let r = temp_dir("lnk");
        let lnk = r.join("Program.lnk");
        let file = lnk.to_string_lossy().into_owned();
        with_com(move || unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let (t, a, f) = (wide(r"C:\windows\notepad.exe"), wide("/background"), wide(&file));
            l.SetPath(PCWSTR(t.as_ptr()))?;
            l.SetArguments(PCWSTR(a.as_ptr()))?;
            l.cast::<IPersistFile>()?.Save(PCWSTR(f.as_ptr()), true)?;
            Ok(())
        })
        .unwrap();
        std::fs::write(r.join("text.lnk"), "not a shortcut").unwrap();
        let l = resolve(vec![lnk, r.join("text.lnk"), r.join("nothing.lnk")]);
        let first = l[0].as_ref().unwrap();
        assert!(first.target.eq_ignore_ascii_case(r"C:\windows\notepad.exe"), "{first:?}");
        assert_eq!(first.args, "/background");
        assert_eq!((&l[1], &l[2]), (&None, &None));
        std::fs::remove_dir_all(r).unwrap();
    }
}
