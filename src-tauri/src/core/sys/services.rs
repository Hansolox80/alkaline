//! Windows services: how each one starts, and stopping and starting them.

use crate::core::error::{ApiError, Res};
#[cfg(test)]
use crate::core::pretend;
use crate::core::win::{pwstr, wide};
use crate::i18n::{msg, Key};
use serde::{Deserialize, Serialize};
use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_SERVICE_DOES_NOT_EXIST;
use windows::Win32::System::Services::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    Automatic,
    /// Automatic, but only a couple of minutes after Windows starts.
    Delayed,
    /// Starts when a program or Windows asks for it.
    Manual,
    Disabled,
}

impl Start {
    pub fn name(self) -> Key {
        match self {
            Self::Automatic => Key::service_automatic,
            Self::Delayed => Key::service_delayed,
            Self::Manual => Key::service_manual,
            Self::Disabled => Key::service_disabled,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub start: Start,
    pub running: bool,
}

struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

/// `Ok(None)` when this Windows doesn't have the service.
fn open(name: &str, access: u32) -> Res<Option<Handle>> {
    let n = wide(name);
    unsafe {
        let manager = Handle(OpenSCManagerW(None, None, SC_MANAGER_CONNECT)?);
        match OpenServiceW(manager.0, PCWSTR(n.as_ptr()), access) {
            Ok(h) => Ok(Some(Handle(h))),
            Err(e) if e.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}

fn must(name: &str, access: u32) -> Res<Handle> {
    open(name, access)?.ok_or_else(|| ApiError::unsupported(msg::service_missing(name)))
}

/// Start type and name, straight from the service manager.
fn config(h: &Handle) -> Res<(SERVICE_START_TYPE, String)> {
    unsafe {
        let mut size = 0;
        let _ = QueryServiceConfigW(h.0, None, 0, &mut size);
        let mut buf = vec![0u64; (size as usize).div_ceil(8).max(8)];
        let c = buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
        QueryServiceConfigW(h.0, Some(c), (buf.len() * 8) as u32, &mut size)?;
        Ok(((*c).dwStartType, pwstr((*c).lpDisplayName)))
    }
}

fn is_delayed(h: &Handle) -> bool {
    let mut buf = [0u8; 8];
    let mut size = 0;
    let what = SERVICE_CONFIG_DELAYED_AUTO_START_INFO;
    unsafe { QueryServiceConfig2W(h.0, what, Some(&mut buf), &mut size) }.is_ok() && buf[..4] != [0; 4]
}

pub fn state(name: &str) -> Res<Option<State>> {
    #[cfg(test)]
    if let Some(s) = pretend::get(&format!("service:{name}")) {
        return Ok(s);
    }
    let Some(h) = open(name, SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS)? else {
        return Ok(None);
    };
    let start = match config(&h)?.0 {
        SERVICE_AUTO_START if is_delayed(&h) => Start::Delayed,
        SERVICE_DEMAND_START => Start::Manual,
        SERVICE_DISABLED => Start::Disabled,
        // Drivers that load with Windows also count as automatic.
        _ => Start::Automatic,
    };
    let mut s = SERVICE_STATUS::default();
    unsafe { QueryServiceStatus(h.0, &mut s)? };
    Ok(Some(State { start, running: s.dwCurrentState == SERVICE_RUNNING }))
}

/// The name that Windows shows, in its language.
pub fn label(name: &str) -> String {
    let read = || config(&open(name, SERVICE_QUERY_CONFIG).ok()??).ok();
    read().map(|c| c.1).filter(|l| !l.is_empty()).unwrap_or_else(|| name.to_string())
}

pub fn set_start(name: &str, start: Start) -> Res<()> {
    #[cfg(test)]
    if let Some(Some(s)) = pretend::get::<Option<State>>(&format!("service:{name}")) {
        pretend::put(&format!("service:{name}"), &Some(State { start, ..s }));
        return Ok(());
    }
    let h = must(name, SERVICE_CHANGE_CONFIG | SERVICE_QUERY_CONFIG)?;
    #[cfg(test)]
    pretend::stop("a service");
    let kind = match start {
        Start::Automatic | Start::Delayed => SERVICE_AUTO_START,
        Start::Manual => SERVICE_DEMAND_START,
        Start::Disabled => SERVICE_DISABLED,
    };
    unsafe {
        let same = SERVICE_NO_CHANGE;
        ChangeServiceConfigW(
            h.0,
            ENUM_SERVICE_TYPE(same),
            kind,
            SERVICE_ERROR(same),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )?;
        // Written only when it's different: otherwise Windows creates a value that the service didn't have.
        if kind == SERVICE_AUTO_START && is_delayed(&h) != (start == Start::Delayed) {
            let late = SERVICE_DELAYED_AUTO_START_INFO { fDelayedAutostart: (start == Start::Delayed).into() };
            let what = SERVICE_CONFIG_DELAYED_AUTO_START_INFO;
            ChangeServiceConfig2W(h.0, what, Some((&raw const late).cast()))?;
        }
    }
    Ok(())
}

/// Asks the service to start or to stop. Windows may refuse: another service may depend on it, and then the start type
/// only counts from the next restart on.
pub fn run(name: &str, on: bool) -> Res<()> {
    #[cfg(test)]
    if let Some(Some(s)) = pretend::get::<Option<State>>(&format!("service:{name}")) {
        pretend::put(&format!("service:{name}"), &Some(State { running: on, ..s }));
        return Ok(());
    }
    let h = must(name, if on { SERVICE_START } else { SERVICE_STOP })?;
    #[cfg(test)]
    pretend::stop("a service");
    unsafe {
        if on {
            StartServiceW(h.0, None)?;
        } else {
            let mut s = SERVICE_STATUS::default();
            ControlService(h.0, SERVICE_CONTROL_STOP, &mut s)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_services_of_this_windows() {
        assert_eq!(state("alkaline-no-such-service").unwrap(), None);
        // The service that the calls themselves need, on any Windows.
        let rpc = state("RpcSs").unwrap().unwrap();
        assert!(rpc.start != Start::Disabled, "{rpc:?}");
        assert!(!label("RpcSs").is_empty());
        assert_eq!(label("alkaline-no-such-service"), "alkaline-no-such-service");
    }

    #[test]
    fn a_service_that_does_not_exist_cannot_change() {
        assert_eq!(set_start("alkaline-no-such-service", Start::Manual).unwrap_err().code, "unsupported");
        assert_eq!(run("alkaline-no-such-service", false).unwrap_err().code, "unsupported");
    }
}
