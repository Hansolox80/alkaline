//! WebView2, the Microsoft component that draws the interface. Windows 11 already brings it. On some Windows 10 PCs
//! it's missing, and then the app downloads the official installer, but only if the person accepts.

use crate::core::http::Client;
use crate::core::signature::{hold, signer};
use crate::core::win::{shell_open, wide};
use crate::core::{ApiError, Res};
use crate::i18n::{msg, Text};
use std::io::Write;
use std::path::Path;
use std::process::Command;
use windows::core::PCWSTR;
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO};

const SETUP: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";
const PAGE: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

fn present() -> bool {
    tauri::webview_version().is_ok()
}

/// Before opening the window. `false` = without the component the app has no way to open.
pub fn ensure() -> bool {
    if present() {
        return true;
    }
    if !ask(msg::webview_ask()) {
        return false;
    }
    let why = match install(false) {
        Ok(()) if present() => return true,
        Ok(()) => msg::webview_nothing(),
        Err(e) => e.message,
    };
    if ask(msg::webview_failed(why)) {
        let _ = shell_open(PAGE);
    }
    false
}

/// Used by alkaline's installer: the person already asked to install.
pub fn prepare(quiet: bool) -> bool {
    present() || (install(quiet).is_ok() && present())
}

fn ask(text: Text) -> bool {
    let (text, title) = (wide(&text.to_string()), wide("alkaline"));
    let style = MB_YESNO | MB_ICONWARNING | MB_SETFOREGROUND;
    unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), style) == IDYES }
}

/// Downloads the official installer (about 2 MB), checks its signature and runs it. Without `quiet`, its window shows
/// the progress.
fn install(quiet: bool) -> Res<()> {
    let dir = std::env::temp_dir().join(format!("alkaline-webview2-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("MicrosoftEdgeWebview2Setup.exe");
    let r = download(&file).and_then(|()| {
        let _hold = hold(&file)?;
        signed_by_microsoft(&file)?;
        let mut c = Command::new(&file);
        if quiet {
            c.arg("/silent");
        }
        match c.arg("/install").status()?.code().unwrap_or(-1) {
            0 => Ok(()),
            code => Err(ApiError::new(msg::webview_code(format!("0x{code:08X}")))),
        }
    });
    let _ = std::fs::remove_dir_all(&dir);
    r
}

fn download(to: &Path) -> Res<()> {
    const MAX: usize = 32 << 20;
    let mut r = Client::new(SETUP, 20_000)?.request("GET", "", "", &[])?;
    if r.status != 200 {
        return Err(ApiError::new(msg::webview_status(r.status)));
    }
    let (mut f, mut buf, mut total) = (std::fs::File::create(to)?, vec![0; 64 << 10], 0);
    loop {
        let n = r.read(&mut buf)?;
        total += n;
        if n == 0 {
            return Ok(f.sync_all()?);
        }
        if total > MAX {
            return Err(ApiError::new(msg::webview_too_big()));
        }
        f.write_all(&buf[..n])?;
    }
}

fn signed_by_microsoft(file: &Path) -> Res<()> {
    let signer = signer(file).unwrap_or_default();
    if signer == "Microsoft Corporation" {
        Ok(())
    } else {
        Err(ApiError::new(msg::webview_unsigned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unsigned_file_does_not_run() {
        assert!(signed_by_microsoft(&std::env::current_exe().unwrap()).is_err());
        assert!(signed_by_microsoft(Path::new(r"C:\does-not-exist.exe")).is_err());
    }

    /// Only downloads and checks, without running.
    #[test]
    #[ignore = "uses the internet and needs a real Windows"]
    fn the_official_installer_is_signed() {
        let file = std::env::temp_dir().join("alkaline-webview2-test.exe");
        download(&file).unwrap();
        assert_eq!(signer(&file).as_deref(), Some("Microsoft Corporation"));
        std::fs::remove_file(&file).unwrap();
    }
}
