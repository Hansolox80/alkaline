//! Sends files to the Recycle Bin. A file that doesn't fit there stays where it is: nothing is deleted for good without
//! the person knowing.

use super::reg::{self, Hive};
use super::win::{from_wide, wide};
use super::{ApiError, Res};
use crate::i18n::msg;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows::core::{implement, Ref, Result, HRESULT, PCWSTR};
use windows::Win32::Foundation::E_ABORT;
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::WindowsProgramming::DRIVE_FIXED;
use windows::Win32::UI::Shell::*;

/// Windows asks this before each deletion. The answer is "no" when the file would go straight to nothing.
#[implement(IFileOperationProgressSink)]
struct OnlyToTheBin(Arc<AtomicBool>);

impl IFileOperationProgressSink_Impl for OnlyToTheBin_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0 {
            return Ok(());
        }
        self.0.store(true, Ordering::SeqCst);
        Err(E_ABORT.into())
    }
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

/// Space that the Recycle Bin of the drive of this file may use, in bytes. `None` = the drive has none, or the person
/// chose to delete right away.
pub fn room(file: &Path) -> Option<u64> {
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";
    let path = wide(&file.to_string_lossy());
    let (mut root, mut volume) = ([0u16; 260], [0u16; 64]);
    unsafe {
        GetVolumePathNameW(PCWSTR(path.as_ptr()), &mut root).ok()?;
        // Pen drives, memory cards and network folders have no Recycle Bin.
        if GetDriveTypeW(PCWSTR(root.as_ptr())) != DRIVE_FIXED {
            return None;
        }
        GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut volume).ok()?;
    }
    let volume = from_wide(&volume);
    let id = &volume[volume.find('{')?..=volume.find('}')?];
    let key = format!(r"{KEY}\{id}");
    if reg::read_u32(Hive::Hkcu, &key, "NukeOnDelete") == Some(1) {
        return None;
    }
    // Without a number of its own, Windows uses about 5 % of the drive.
    let chosen = reg::read_u32(Hive::Hkcu, &key, "MaxCapacity").map(|mb| mb as u64 * 1024 * 1024);
    chosen.or_else(|| super::win::drive_size(file).map(|total| total / 20))
}

/// Bytes and items in the Recycle Bin of this person, on every drive.
pub fn contents() -> Res<(u64, u64)> {
    let mut i = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(None, &mut i)? };
    Ok((i.i64Size.max(0) as u64, i.i64NumItems.max(0) as u64))
}

/// Deletes for good everything in the Recycle Bin of this person. No test may call it: it would delete real files.
pub fn empty() -> Res<()> {
    in_shell(|| unsafe {
        SHEmptyRecycleBinW(None, None, SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND)?;
        Ok(())
    })
}

/// The shell wants a thread of its own, like the open and save dialogs.
fn in_shell<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    let run = move || {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        let r = f();
        unsafe { CoUninitialize() };
        r
    };
    std::thread::spawn(run).join().map_err(|_| ApiError::new(msg::recycle_failed()))?
}

/// `false` = it doesn't fit in the Recycle Bin and stayed where it was.
pub fn send(file: &Path) -> Res<bool> {
    let size = std::fs::metadata(file)?.len();
    if room(file).is_none_or(|r| size > r) {
        return Ok(false);
    }
    let file = file.to_path_buf();
    in_shell(move || unsafe { recycle(&file) })
}

unsafe fn recycle(file: &Path) -> Res<bool> {
    let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
    op.SetOperationFlags(
        FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOFX_RECYCLEONDELETE | FOFX_ADDUNDORECORD | FOFX_EARLYFAILURE,
    )?;
    let name = wide(&file.to_string_lossy());
    let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None)?;
    let refused = Arc::new(AtomicBool::new(false));
    let sink: IFileOperationProgressSink = OnlyToTheBin(refused.clone()).into();
    op.DeleteItem(&item, &sink)?;
    let done = op.PerformOperations();
    if refused.load(Ordering::SeqCst) {
        return Ok(false);
    }
    done?;
    if op.GetAnyOperationsAborted()?.as_bool() || file.exists() {
        return Err(ApiError::new(msg::recycle_failed()));
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    #[test]
    fn every_fixed_drive_has_a_limit() {
        let dir = temp_dir("recycle-room");
        let f = dir.join("a.bin");
        std::fs::write(&f, b"x").unwrap();
        // The drive of the tests may be of any kind, but the answer is never zero.
        assert_ne!(room(&f), Some(0));
        assert_eq!(room(Path::new(r"\\does-not-exist\share\a.bin")), None);
        assert!(send(&dir.join("missing.bin")).is_err());
    }

    #[test]
    fn counts_what_is_in_the_bin() {
        let (bytes, items) = contents().unwrap();
        assert!(items > 0 || bytes == 0, "{bytes} bytes in {items} items");
    }

    /// Leaves a 1-byte file in the Recycle Bin of the account, so it only runs when asked: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn what_does_not_fit_stays_in_place() {
        let dir = temp_dir("recycle");
        let small = dir.join("alkaline-recycle-test.txt");
        std::fs::write(&small, b"x").unwrap();
        assert!(send(&small).unwrap());
        assert!(!small.exists());
        // An empty file with the size of a very large one, which takes no space.
        let big = dir.join("alkaline-recycle-big.bin");
        let made = std::process::Command::new("fsutil").args(["file", "createnew"]).arg(&big).arg("0").output();
        assert!(made.unwrap().status.success());
        let _ = std::process::Command::new("fsutil").args(["sparse", "setflag"]).arg(&big).output();
        let huge = crate::core::win::drive_size(&big).unwrap() * 2;
        let f = std::fs::OpenOptions::new().write(true).open(&big).unwrap();
        if f.set_len(huge).is_err() {
            return;
        }
        drop(f);
        assert!(!send(&big).unwrap(), "caught by its size");
        let direct = big.clone();
        let asked = in_shell(move || unsafe { recycle(&direct) });
        assert!(!asked.unwrap_or(false), "caught by the question of Windows");
        assert!(big.exists());
        std::fs::remove_file(&big).unwrap();
    }
}
