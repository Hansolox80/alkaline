//! Folders of the person and of the system, respecting redirections (Documents on OneDrive, for example).

use std::path::PathBuf;
use windows::core::GUID;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::*;

fn known(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.filter(|s| !s.is_empty()).map(PathBuf::from)
    }
}

pub fn documents() -> Option<PathBuf> {
    known(&FOLDERID_Documents)
}
pub fn downloads() -> Option<PathBuf> {
    known(&FOLDERID_Downloads)
}
pub fn saved_games() -> Option<PathBuf> {
    known(&FOLDERID_SavedGames)
}
/// `%LOCALAPPDATA%`
pub fn local() -> Option<PathBuf> {
    known(&FOLDERID_LocalAppData)
}
/// `%USERPROFILE%\AppData\LocalLow`
pub fn local_low() -> Option<PathBuf> {
    known(&FOLDERID_LocalAppDataLow)
}
/// `%APPDATA%`
pub fn roaming() -> Option<PathBuf> {
    known(&FOLDERID_RoamingAppData)
}
/// `C:\Program Files`
pub fn program_files() -> Option<PathBuf> {
    known(&FOLDERID_ProgramFiles)
}
/// `C:\ProgramData`
pub fn program_data() -> Option<PathBuf> {
    known(&FOLDERID_ProgramData)
}
/// `C:\Windows`
pub fn windows() -> Option<PathBuf> {
    known(&FOLDERID_Windows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_folders() {
        assert!(local().unwrap().is_absolute());
        assert!(windows().unwrap().join("System32").is_dir());
        assert!(program_data().is_some() && roaming().is_some());
    }
}
