//! WebView2, o componente da Microsoft que desenha a interface. O Windows 11 já traz. Em alguns Windows 10 ele falta, e
//! aí o app baixa o instalador oficial, mas só se a pessoa aceitar.

use crate::core::http::Client;
use crate::core::win::{shell_open, wide};
use crate::core::{ApiError, Res};
use std::ffi::c_void;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::process::Command;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Security::Cryptography::{CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE};
use windows::Win32::Security::WinTrust::*;
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO};

const SETUP: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";
const PAGE: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

fn present() -> bool {
    tauri::webview_version().is_ok()
}

/// Antes de abrir a janela. `false` = sem o componente o app não tem como abrir.
pub fn ensure() -> bool {
    if present() {
        return true;
    }
    let yes = ask(
        "O alkaline usa o WebView2, da Microsoft, para desenhar a interface, e ele não está instalado neste PC.\n\n\
         Baixar e instalar agora? O download passa de 100 MB e vem direto da Microsoft.",
    );
    if !yes {
        return false;
    }
    let why = match install(false) {
        Ok(()) if present() => return true,
        Ok(()) => "O instalador terminou sem instalar o componente.".into(),
        Err(e) => e.message,
    };
    if ask(&format!("Não foi possível instalar o WebView2.\n\n{why}\n\nAbrir a página oficial da Microsoft?")) {
        let _ = shell_open(PAGE);
    }
    false
}

/// Usado pelo instalador do alkaline: a pessoa já pediu para instalar.
pub fn prepare(quiet: bool) -> bool {
    present() || (install(quiet).is_ok() && present())
}

fn ask(text: &str) -> bool {
    let (text, title) = (wide(text), wide("alkaline"));
    let style = MB_YESNO | MB_ICONWARNING | MB_SETFOREGROUND;
    unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), style) == IDYES }
}

/// Baixa o instalador oficial (cerca de 2 MB), confere a assinatura e roda. Sem `quiet`, a janela dele mostra o progresso.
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
            code => Err(ApiError::new(format!("O instalador da Microsoft devolveu o código 0x{code:08X}."))),
        }
    });
    let _ = std::fs::remove_dir_all(&dir);
    r
}

/// Com o arquivo aberto assim, ninguém o troca entre a conferência e a execução.
fn hold(file: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(file)
}

fn download(to: &Path) -> Res<()> {
    const MAX: usize = 32 << 20;
    let mut r = Client::new(SETUP, 20_000)?.request("GET", "", "", &[])?;
    if r.status != 200 {
        return Err(ApiError::new(format!("O servidor da Microsoft respondeu com o erro {}.", r.status)));
    }
    let (mut f, mut buf, mut total) = (std::fs::File::create(to)?, vec![0; 64 << 10], 0);
    loop {
        let n = r.read(&mut buf)?;
        total += n;
        if n == 0 {
            return Ok(f.sync_all()?);
        }
        if total > MAX {
            return Err(ApiError::new("O arquivo baixado é maior que o esperado."));
        }
        f.write_all(&buf[..n])?;
    }
}

fn signed_by_microsoft(file: &Path) -> Res<()> {
    let signer = signer(file).unwrap_or_default();
    if signer == "Microsoft Corporation" {
        Ok(())
    } else {
        Err(ApiError::new("O arquivo baixado não tem a assinatura da Microsoft e não foi executado."))
    }
}

/// Nome de quem assinou o arquivo, só se a assinatura for válida e confiável neste PC.
fn signer(file: &Path) -> Option<String> {
    let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let ptr = &mut data as *mut _ as *mut c_void;
    unsafe {
        let ok = WinVerifyTrust(HWND::default(), &mut action, ptr) == 0;
        let name = ok.then(|| signer_name(&*(ptr as *const WINTRUST_DATA))).flatten();
        (*(ptr as *mut WINTRUST_DATA)).dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(HWND::default(), &mut action, ptr);
        name
    }
}

unsafe fn signer_name(data: &WINTRUST_DATA) -> Option<String> {
    let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
    let chain = WTHelperGetProvSignerFromChain(provider.as_mut()?, 0, false, 0).as_ref()?;
    let cert = WTHelperGetProvCertFromChain(chain as *const _ as *mut _, 0).as_ref()?.pCert;
    let mut name = [0u16; 256];
    let n = CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut name)) as usize;
    Some(String::from_utf16_lossy(&name[..n.saturating_sub(1)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arquivo_sem_assinatura_nao_roda() {
        assert_eq!(signer(&std::env::current_exe().unwrap()), None);
        assert!(signed_by_microsoft(Path::new(r"C:\nao-existe.exe")).is_err());
    }

    #[test]
    fn arquivo_preso_ainda_executa() {
        let file = crate::core::folders::windows().unwrap().join(r"System32\hostname.exe");
        let _hold = hold(&file).unwrap();
        assert!(std::fs::OpenOptions::new().write(true).open(&file).is_err());
        assert!(Command::new(&file).output().unwrap().status.success());
    }

    /// Só baixa e confere, sem executar.
    #[test]
    #[ignore = "usa a internet e precisa do Windows de verdade"]
    fn instalador_oficial_e_assinado() {
        let file = std::env::temp_dir().join("alkaline-webview2-teste.exe");
        download(&file).unwrap();
        assert_eq!(signer(&file).as_deref(), Some("Microsoft Corporation"));
        std::fs::remove_file(&file).unwrap();
    }
}
