//! Diálogos nativos de abrir/salvar. Rodam em thread STA própria para não travar a janela.

use super::error::{ApiError, Res};
use super::win::{pwstr, wide};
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
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

pub enum Pick {
    Save { default_name: String, ext: String },
    Open { label: String, pattern: String },
    Folder,
}

/// `Ok(None)` quando o usuário cancela.
pub fn pick(what: Pick) -> Res<Option<PathBuf>> {
    let owner = unsafe { GetForegroundWindow() }.0 as isize;
    std::thread::spawn(move || unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let r = show(what, HWND(owner as *mut _));
        CoUninitialize();
        r
    })
    .join()
    .map_err(|_| ApiError::new("O diálogo de arquivo falhou"))?
}

unsafe fn show(what: Pick, owner: HWND) -> Res<Option<PathBuf>> {
    let clsid = match what {
        Pick::Save { .. } => &FileSaveDialog,
        _ => &FileOpenDialog,
    };
    let dlg: IFileDialog = CoCreateInstance(clsid, None, CLSCTX_INPROC_SERVER)?;
    let mut opts = dlg.GetOptions()? | FOS_FORCEFILESYSTEM;
    // As strings precisam viver até o fim do Show.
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
            keep.push(wide(label));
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
