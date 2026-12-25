//! Native open and save dialogs. They run on their own STA thread so they don't freeze the window.

use super::error::{ApiError, Res};
use super::win::{pwstr, wide};
use crate::i18n::{msg, Text};
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, FileSaveDialog, IFileDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, MessageBoxW, IDYES, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO,
};

/// A question for before the app has a window. `true` = yes.
pub fn confirm(text: &Text) -> bool {
    let (text, title) = (wide(&text.to_string()), wide("alkaline"));
    let style = MB_YESNO | MB_ICONWARNING | MB_SETFOREGROUND;
    unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), style) == IDYES }
}

pub enum Pick {
    Save { default_name: String, ext: String },
    Open { label: Text, pattern: String },
    Folder,
}

/// `Ok(None)` when the person cancels.
pub fn pick(what: Pick) -> Res<Option<PathBuf>> {
    let owner = unsafe { GetForegroundWindow() }.0 as isize;
    std::thread::spawn(move || unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let r = show(what, HWND(owner as *mut _));
        CoUninitialize();
        r
    })
    .join()
    .map_err(|_| ApiError::new(msg::dialog_failed()))?
}

unsafe fn show(what: Pick, owner: HWND) -> Res<Option<PathBuf>> {
    let clsid = match what {
        Pick::Save { .. } => &FileSaveDialog,
        _ => &FileOpenDialog,
    };
    let dlg: IFileDialog = CoCreateInstance(clsid, None, CLSCTX_INPROC_SERVER)?;
    let mut opts = dlg.GetOptions()? | FOS_FORCEFILESYSTEM;
    // The strings have to live until Show ends.
    let mut keep: Vec<Vec<u16>> = vec![];
    match &what {
        Pick::Save { default_name, ext } => {
            keep.push(wide(default_name));
            keep.push(wide(ext));
            keep.push(wide(&ext.to_uppercase()));
            keep.push(wide(&format!("*.{ext}")));
            dlg.SetFileName(PCWSTR(keep[0].as_ptr()))?;
            dlg.SetDefaultExtension(PCWSTR(keep[1].as_ptr()))?;
            dlg.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: PCWSTR(keep[2].as_ptr()),
                pszSpec: PCWSTR(keep[3].as_ptr()),
            }])?;
        }
        Pick::Open { label, pattern } => {
            keep.push(wide(&label.to_string()));
            keep.push(wide(pattern));
            dlg.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: PCWSTR(keep[0].as_ptr()),
                pszSpec: PCWSTR(keep[1].as_ptr()),
            }])?;
        }
        Pick::Folder => opts |= FOS_PICKFOLDERS,
    }
    dlg.SetOptions(opts)?;
    if let Err(e) = dlg.Show(Some(owner)) {
        return if e.code() == ERROR_CANCELLED.to_hresult() { Ok(None) } else { Err(e.into()) };
    }
    let p = dlg.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
    let s = pwstr(p);
    CoTaskMemFree(Some(p.0 as *const _));
    Ok(Some(PathBuf::from(s)))
}
