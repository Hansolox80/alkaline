//! Verificação de privilégios e relançamento como Administrador.

use super::error::{ApiError, Res};
use super::win::{wide, Handle};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_CANCELLED, HANDLE, LUID};
use windows::Win32::Security::{
    AdjustTokenPrivileges, GetTokenInformation, LookupPrivilegeValueW, TokenElevation, LUID_AND_ATTRIBUTES,
    SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_ELEVATION, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let token = Handle(token);
        let mut e = TOKEN_ELEVATION::default();
        let mut n = 0;
        GetTokenInformation(
            token.raw(),
            TokenElevation,
            Some(&mut e as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut n,
        )
        .is_ok()
            && e.TokenIsElevated != 0
    }
}

/// Habilita um privilégio já concedido ao token elevado (ex.: `SeDebugPrivilege`).
pub fn enable_privilege(name: &str) -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let token = Handle(token);
        let mut luid = LUID::default();
        let n = wide(name);
        if LookupPrivilegeValueW(None, PCWSTR(n.as_ptr()), &mut luid).is_err() {
            return false;
        }
        let tp = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
        };
        AdjustTokenPrivileges(token.raw(), false, Some(&tp), 0, None, None).is_ok()
            && windows::Win32::Foundation::GetLastError().is_ok()
    }
}

/// Abre uma nova instância elevada na mesma aba. Quem chama deve encerrar o processo atual em seguida.
pub fn relaunch_as_admin(tab: &str) -> Res<()> {
    let tab: String = tab.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/')).collect();
    run_as_admin(&format!("--tab \"{tab}\" --wait-pid {}", std::process::id()), false)
}

/// Roda este mesmo programa como Administrador, com a pergunta do Windows. Com `wait`, só volta quando ele terminar.
pub fn run_as_admin(params: &str, wait: bool) -> Res<()> {
    let exe = std::env::current_exe()?;
    let file = wide(&exe.to_string_lossy());
    let params = wide(params);
    let verb = wide("runas");
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    match unsafe { ShellExecuteExW(&mut info) } {
        Ok(()) => {
            let process = Handle(info.hProcess);
            if wait && !process.raw().is_invalid() {
                unsafe { WaitForSingleObject(process.raw(), INFINITE) };
            }
            Ok(())
        }
        Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => {
            Err(ApiError::new("A solicitação de Administrador foi cancelada."))
        }
        Err(e) => Err(e.into()),
    }
}
