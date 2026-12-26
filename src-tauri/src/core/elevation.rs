//! Checks privileges and restarts the app as Administrator.

use super::cmdline::quote;
use super::error::{ApiError, Res};
use super::win::{from_wide, pwstr, wide, Handle};
use crate::i18n::msg;
use serde::Serialize;
use std::path::Path;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, HANDLE, LUID};
use windows::Win32::Security::{
    AdjustTokenPrivileges, GetTokenInformation, LookupPrivilegeValueW, TokenElevation, TokenElevationType,
    TokenElevationTypeDefault, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_ELEVATION,
    TOKEN_ELEVATION_TYPE, TOKEN_INFORMATION_CLASS, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::RemoteDesktop::{
    WTSFreeMemory, WTSQuerySessionInformationW, WTSUserName, WTS_CURRENT_SESSION,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken, WaitForSingleObject, INFINITE};
use windows::Win32::System::WindowsProgramming::GetUserNameW;
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Marks the copy opened by a request for Administrator. It never asks again: a refusal can't turn into a loop.
pub const ATTEMPT: &str = "--elevated-attempt";

/// One value about the account and the rights of this process. `T` has to be the type that goes with `class`.
unsafe fn token_info<T: Default>(class: TOKEN_INFORMATION_CLASS) -> Option<T> {
    let mut token = HANDLE::default();
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
    let token = Handle(token);
    let mut v = T::default();
    let mut n = 0;
    let size = std::mem::size_of::<T>() as u32;
    GetTokenInformation(token.raw(), class, Some(&mut v as *mut _ as *mut _), size, &mut n).ok()?;
    Some(v)
}

pub fn is_elevated() -> bool {
    // The visual checks also look at the app as most people open it, and under Wine everybody is an administrator.
    #[cfg(debug_assertions)]
    if std::env::var_os("ALKALINE_STANDARD").is_some() {
        return false;
    }
    unsafe { token_info::<TOKEN_ELEVATION>(TokenElevation) }.is_some_and(|e| e.TokenIsElevated != 0)
}

/// Can this account confirm the Windows prompt by itself? On a standard account, Windows asks for the password of an
/// administrator. `None` = Windows didn't say.
pub fn admin_account() -> Option<bool> {
    let kind = unsafe { token_info::<TOKEN_ELEVATION_TYPE>(TokenElevationType) }?;
    // Only the accounts of administrators have two tokens, one with the rights and one without.
    Some(kind != TokenElevationTypeDefault || is_elevated())
}

/// The two accounts involved when the app runs under one and the person uses the PC with another.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Accounts {
    pub app: String,
    pub person: String,
}

/// On a standard account, Windows asks for an administrator's password and the app then runs under that account. The
/// personal settings and the history are the ones of that account. `None` = it's the same one.
pub fn other_account() -> Option<Accounts> {
    let app = unsafe {
        let mut name = [0u16; 257];
        GetUserNameW(Some(PWSTR(name.as_mut_ptr())), &mut (name.len() as u32)).ok()?;
        from_wide(&name)
    };
    let person = unsafe {
        let (mut name, mut size) = (PWSTR::null(), 0);
        WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSUserName, &mut name, &mut size).ok()?;
        let text = pwstr(name);
        WTSFreeMemory(name.0 as *mut _);
        text
    };
    differ(app, person)
}

fn differ(app: String, person: String) -> Option<Accounts> {
    (!person.is_empty() && app.to_lowercase() != person.to_lowercase()).then_some(Accounts { app, person })
}

/// Enables a privilege already granted to the elevated token (such as `SeDebugPrivilege`).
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

/// Opens a new elevated instance on the same tab. The caller must close the current process right after. `setup` is the
/// step of the first setup to go on from, and the data folder with the choices made so far.
pub fn relaunch_as_admin(tab: &str, setup: Option<(u8, &Path)>) -> Res<()> {
    let tab: String = tab.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/')).collect();
    let mut args = vec!["--tab".to_string(), tab];
    if let Some((step, data)) = setup {
        args.extend(["--setup-step".into(), step.to_string(), "--setup-from".into(), data.display().to_string()]);
    }
    reopen_as_admin(&args)
}

/// Opens an elevated copy with the same arguments. It waits for this process to leave before taking its place.
pub fn reopen_as_admin(args: &[String]) -> Res<()> {
    run_as_admin(&handover(args, std::process::id()), false)
}

fn handover(args: &[String], pid: u32) -> String {
    let mut out = vec![];
    let mut rest = args.iter();
    while let Some(a) = rest.next() {
        match a.as_str() {
            // It was the turn of this process to wait. The copy waits for this one.
            "--wait-pid" => drop(rest.next()),
            ATTEMPT => {}
            _ => out.push(quote(a)),
        }
    }
    out.extend(["--wait-pid".into(), pid.to_string(), ATTEMPT.into()]);
    out.join(" ")
}

/// Runs this same program as Administrator, with the Windows prompt. With `wait`, it only returns when that one ends.
pub fn run_as_admin(params: &str, wait: bool) -> Res<()> {
    let process = open_as_admin(params)?;
    if wait && !process.raw().is_invalid() {
        unsafe { WaitForSingleObject(process.raw(), INFINITE) };
    }
    Ok(())
}

/// The same, returning the process that opened.
pub fn open_as_admin(params: &str) -> Res<Handle> {
    #[cfg(test)]
    crate::core::pretend::stop("it would ask for Administrator");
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
        Ok(()) => Ok(Handle(info.hProcess)),
        Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Err(ApiError::new(msg::elevation_cancelled())),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_elevated_copy_gets_the_same_arguments_and_one_attempt() {
        let args = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(handover(&[], 7), "--wait-pid 7 --elevated-attempt");
        let line = handover(&args(&["--tab", "hw.gpu", "--wait-pid", "3", "--webview-args", "--a=1 --b=2"]), 7);
        assert_eq!(line, r#"--tab hw.gpu --webview-args "--a=1 --b=2" --wait-pid 7 --elevated-attempt"#);
        // Repeating the request doesn't pile up flags.
        assert_eq!(handover(&args(&["--elevated-attempt"]), 7).matches(ATTEMPT).count(), 1);
    }

    #[test]
    fn whoever_is_elevated_has_an_administrator_account() {
        if is_elevated() {
            assert_eq!(admin_account(), Some(true));
        } else {
            assert!(admin_account().is_some());
        }
    }

    #[test]
    fn account_other_than_the_persons() {
        let d = |a: &str, p: &str| differ(a.into(), p.into());
        assert_eq!(d("Ana", "ANA"), None);
        // Without an answer from Windows, there is nothing to warn about.
        assert_eq!(d("Ana", ""), None);
        assert_eq!(d("Dad", "Ana"), Some(Accounts { app: "Dad".into(), person: "Ana".into() }));
        // The tests run under the account of whoever is at the PC.
        assert_eq!(other_account(), None);
    }
}
