//! Sends files to the Recycle Bin. A file that doesn't fit there stays where it is: nothing is deleted for good without
//! the person knowing. Windows destroys what doesn't fit without a word, so the space is checked before.

use super::reg::{self, Hive};
use super::win::{from_wide, wide};
use super::{ApiError, Res};
use crate::i18n::msg;
use std::collections::HashMap;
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

#[derive(Default)]
struct Seen {
    refused: AtomicBool,
    lost: AtomicBool,
}

/// Windows asks this before each deletion. The answer is "no" when the file would go straight to nothing.
#[implement(IFileOperationProgressSink)]
struct OnlyToTheBin(Arc<Seen>);

impl IFileOperationProgressSink_Impl for OnlyToTheBin_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0 {
            return Ok(());
        }
        self.0.refused.store(true, Ordering::SeqCst);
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
    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, r: HRESULT, now: Ref<IShellItem>) -> Result<()> {
        // The place of the item inside the Recycle Bin. Windows gives none for what it deleted for good.
        if r.is_ok() && now.is_null() {
            self.0.lost.store(true, Ordering::SeqCst);
        }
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

/// What Windows has written down about the Recycle Bin of a drive.
#[derive(Default)]
struct Rules {
    /// Deletes right away, by choice of the person or of the company.
    off: bool,
    /// Size chosen by the person, in MB.
    chosen: Option<u32>,
    /// Largest part of the drive that the company allows, in %.
    most: Option<u32>,
}

impl Rules {
    fn room(&self, drive: Option<u64>) -> Option<u64> {
        // Without a number of its own, Windows uses a little more than 5 % of the drive.
        let own = self.chosen.map(|mb| mb as u64 * 1024 * 1024).or(drive.map(|d| d / 20))?;
        let most = self.most.zip(drive).map_or(u64::MAX, |(p, d)| d / 100 * p as u64);
        // A tenth is left over, because the limit isn't checked in the same way by every Windows.
        (!self.off).then(|| own.min(most) / 10 * 9)
    }
}

/// Folder where the drive of this file starts.
fn root(file: &Path) -> Option<[u16; 260]> {
    let (path, mut root) = (wide(&file.to_string_lossy()), [0u16; 260]);
    unsafe { GetVolumePathNameW(PCWSTR(path.as_ptr()), &mut root).ok()? };
    Some(root)
}

/// Space that the Recycle Bin of the drive of this file may use, in bytes. `None` = the drive has none, or the person
/// chose to delete right away.
pub fn room(file: &Path) -> Option<u64> {
    const OF_THE_DRIVES: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";
    const OF_THE_COMPANY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
    let (root, mut volume) = (root(file)?, [0u16; 64]);
    unsafe {
        // Pen drives, memory cards and network folders have no Recycle Bin.
        if GetDriveTypeW(PCWSTR(root.as_ptr())) != DRIVE_FIXED {
            return None;
        }
        GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut volume).ok()?;
    }
    let volume = from_wide(&volume);
    let key = format!(r"{OF_THE_DRIVES}\{}", &volume[volume.find('{')?..=volume.find('}')?]);
    let person = |name: &str| reg::read_u32(Hive::Hkcu, &key, name);
    let company = |name: &str| [Hive::Hklm, Hive::Hkcu].iter().find_map(|h| reg::read_u32(*h, OF_THE_COMPANY, name));
    let rules = Rules {
        off: person("NukeOnDelete") == Some(1) || company("NoRecycleFiles") == Some(1),
        chosen: person("MaxCapacity"),
        most: company("RecycleBinSize"),
    };
    rules.room(super::win::drive_size(file))
}

/// What goes to the Recycle Bin in one go. When it fills up, Windows takes out the oldest files for good, and those
/// could be the first ones of the same batch.
#[derive(Default)]
pub struct Batch(HashMap<String, u64>);

impl Batch {
    /// Counts these files, which belong together. `false` = they don't fit and aren't counted.
    pub fn add(&mut self, files: &[impl AsRef<Path>]) -> bool {
        let size = |f: &Path| std::fs::metadata(f).map_or(0, |m| m.len());
        let Some(first) = files.first().map(AsRef::as_ref) else { return true };
        let drive = root(first).map(|r| from_wide(&r)).unwrap_or_default();
        self.adds(&drive, files.iter().map(|f| size(f.as_ref())).sum(), room(first))
    }

    fn adds(&mut self, drive: &str, bytes: u64, room: Option<u64>) -> bool {
        let sent = self.0.get(drive).copied().unwrap_or(0) + bytes;
        let fits = room.is_some_and(|r| sent <= r);
        if fits {
            self.0.insert(drive.to_string(), sent);
        }
        fits
    }
}

/// Bytes and items in the Recycle Bin of this person, on every drive.
pub fn contents() -> Res<(u64, u64)> {
    // On a thread that never started COM, the shell borrows the COM of the others and falls when the last one closes it.
    in_shell(|| {
        let mut i = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
        unsafe { SHQueryRecycleBinW(None, &mut i)? };
        Ok((i.i64Size.max(0) as u64, i.i64NumItems.max(0) as u64))
    })
}

/// Deletes for good everything in the Recycle Bin of this person. No test may call it: it would delete real files.
pub fn empty() -> Res<()> {
    #[cfg(test)]
    crate::core::pretend::stop("the recycle bin");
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
    let seen = Arc::new(Seen::default());
    let sink: IFileOperationProgressSink = OnlyToTheBin(seen.clone()).into();
    op.DeleteItem(&item, &sink)?;
    let done = op.PerformOperations();
    if seen.refused.load(Ordering::SeqCst) {
        return Ok(false);
    }
    done?;
    if seen.lost.load(Ordering::SeqCst) {
        return Err(ApiError::new(msg::recycle_lost()));
    }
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
    fn the_space_follows_the_choices_of_the_person_and_of_the_company() {
        const DRIVE: Option<u64> = Some(1000 << 30);
        let room = |r: Rules| r.room(DRIVE).map(|b| b >> 30);
        // Windows gives a little more than 5 % of the drive, and nothing goes close to the limit.
        assert_eq!(room(Rules::default()), Some(45));
        assert_eq!(room(Rules { chosen: Some(20 << 10), ..Default::default() }), Some(18));
        assert_eq!(room(Rules { off: true, chosen: Some(20 << 10), ..Default::default() }), None);
        assert_eq!(room(Rules { most: Some(1), chosen: Some(20 << 10), ..Default::default() }), Some(9));
        assert_eq!(room(Rules { most: Some(50), ..Default::default() }), Some(45));
        assert_eq!(Rules::default().room(None), None, "nothing is known about the drive");
    }

    #[test]
    fn a_batch_does_not_push_its_own_files_out_of_the_bin() {
        let mut b = Batch::default();
        assert!(b.adds("C:", 6, Some(10)));
        assert!(!b.adds("C:", 5, Some(10)), "the first file would leave the bin");
        assert!(b.adds("C:", 4, Some(10)));
        assert!(b.adds("D:", 10, Some(10)), "each drive has its own");
        assert!(!b.adds("E:", 1, None));
    }

    #[test]
    fn counts_what_is_in_the_bin() {
        let (bytes, items) = contents().unwrap();
        assert!(items > 0 || bytes == 0, "{bytes} bytes in {items} items");
    }

    /// When it goes wrong, the whole program ends with an access violation.
    #[test]
    fn counts_while_other_threads_open_and_close_com() {
        let done = Arc::new(AtomicBool::new(false));
        let stop = done.clone();
        let others = std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                drop(crate::core::audio::Meter::open());
            }
        });
        let all_ok = (0..20).all(|_| contents().is_ok());
        done.store(true, Ordering::SeqCst);
        others.join().unwrap();
        assert!(all_ok);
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
        // Windows says that it can recycle a file like this one and destroys it. It can't be undone, but it's told.
        let direct = big.clone();
        let asked = in_shell(move || unsafe { recycle(&direct) });
        match asked {
            Ok(sent) => assert!(!sent && big.exists(), "said that it's in the Recycle Bin"),
            Err(e) => assert_eq!(big.exists(), e.message != msg::recycle_lost(), "{e:?}"),
        }
        let _ = std::fs::remove_file(&big);
    }
}
