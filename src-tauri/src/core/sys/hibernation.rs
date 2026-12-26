//! Hibernation: saves the memory to `hiberfil.sys` and turns the PC off. Fast Startup depends on it.

use crate::core::error::Res;
use crate::core::folders;
#[cfg(test)]
use crate::core::pretend;
use crate::core::reg::{read_u32, Hive};
use crate::core::win::{run_hidden, system_exe};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use windows::Win32::System::Power::{GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES};

const KEY: &str = r"SYSTEM\CurrentControlSet\Control\Power";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub on: bool,
    /// 1 = reduced, only for Fast Startup; 2 = full. Missing = Windows decides.
    pub kind: Option<u32>,
    /// Size of the file in % of the memory, when it isn't the one of Windows.
    pub percent: Option<u32>,
}

fn capabilities() -> SYSTEM_POWER_CAPABILITIES {
    let mut c = SYSTEM_POWER_CAPABILITIES::default();
    unsafe {
        let _ = GetPwrCapabilities(&mut c);
    }
    c
}

/// The firmware of this PC knows how to hibernate.
pub fn supported() -> bool {
    #[cfg(test)]
    if let Some(v) = pretend::get("hibernation:supported") {
        return v;
    }
    capabilities().SystemS4
}

pub fn state() -> State {
    #[cfg(test)]
    if let Some(s) = pretend::get("hibernation:state") {
        return s;
    }
    let value = |name| read_u32(Hive::Hklm, KEY, name).filter(|v| *v != 0);
    State { on: capabilities().HiberFilePresent, kind: value("HiberFileType"), percent: value("HiberFileSizePercent") }
}

/// What `powercfg` has to be told, in order, to leave hibernation as `s` says.
fn orders(s: State) -> Vec<Vec<String>> {
    if !s.on {
        return vec![vec!["off".into()]];
    }
    let mut out = vec![vec!["on".into()]];
    // A size only goes with the full file, and 40% is the smallest that Windows accepts.
    if let Some(p) = s.percent.filter(|p| s.kind != Some(1) && (40..=100).contains(p)) {
        out.push(vec!["/size".into(), p.to_string()]);
    }
    match s.kind {
        Some(1) => out.push(vec!["/type".into(), "reduced".into()]),
        Some(2) => out.push(vec!["/type".into(), "full".into()]),
        _ => {}
    }
    out
}

pub fn set(s: State) -> Res<()> {
    #[cfg(test)]
    if pretend::put("hibernation:state", &s) {
        return Ok(());
    }
    for order in orders(s) {
        let mut args = vec!["/hibernate"];
        args.extend(order.iter().map(String::as_str));
        run_hidden(&system_exe("powercfg.exe"), &args, Duration::from_secs(60))?;
    }
    Ok(())
}

/// Space that `hiberfil.sys` takes. The size comes from the list of the folder: Windows doesn't let anyone open the file.
pub fn file_size() -> Option<u64> {
    #[cfg(test)]
    if let Some(n) = pretend::get("hibernation:file") {
        return Some(n);
    }
    let drive = folders::windows()?.parent()?.to_path_buf();
    let files = std::fs::read_dir(drive).ok()?;
    files.flatten().find(|f| f.file_name().eq_ignore_ascii_case("hiberfil.sys"))?.metadata().ok().map(|m| m.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undoing_gives_back_the_type_and_the_size_of_the_file() {
        let said = |on, kind, percent| {
            orders(State { on, kind, percent }).iter().map(|o| o.join(" ")).collect::<Vec<_>>().join("; ")
        };
        assert_eq!(said(false, Some(2), Some(60)), "off");
        assert_eq!(said(true, None, None), "on");
        assert_eq!(said(true, Some(1), None), "on; /type reduced");
        assert_eq!(said(true, Some(2), Some(75)), "on; /size 75; /type full");
        // Windows refuses a size together with the reduced type.
        assert_eq!(said(true, Some(1), Some(20)), "on; /type reduced");
    }
}
