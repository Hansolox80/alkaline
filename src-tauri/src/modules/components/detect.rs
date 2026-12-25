//! What is already on this PC. It only reads: files, the registry and what the programs say about themselves.

use super::catalog::{item, Id, LLAMA};
use super::online::Online;
use crate::core::fmt::newer;
use crate::core::providers::sidecar::{self, FIRST_PAWNIO};
use crate::core::providers::ProviderState;
use crate::core::reg::{self, Hive, RegValue};
use crate::core::runtime::{self, Backend, Build};
use crate::core::{apps, win, Ctx};
use crate::i18n::{msg, Text};
use serde::Serialize;

/// The AI programs built with recent compilers close by themselves with an older runtime.
const VC_FLOOR: &str = "14.40";
/// What current graphics programs, llama.cpp included, ask for.
const VULKAN_FLOOR: &str = "1.3";
/// .NET Framework 4.7.2.
const DOTNET_FLOOR: u32 = 461_808;
const DISPLAY: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Installed,
    Missing,
    /// It works, and there is a newer one.
    Outdated,
    /// It can't be installed from here.
    Blocked,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub state: State,
    pub version: Option<String>,
    /// Something about this PC that the person needs to know.
    pub note: Option<Text>,
    /// Missing, or too old for what needs it: "Install all missing" includes it.
    pub pending: bool,
}

impl Found {
    fn new(state: State, version: Option<String>) -> Self {
        Self { state, version, note: None, pending: state == State::Missing }
    }

    /// Installed, and outdated if `latest` is newer.
    fn installed(version: String, latest: Option<&str>) -> Self {
        let old = latest.is_some_and(|l| newer(l, &version));
        Self::new(if old { State::Outdated } else { State::Installed }, Some(version))
    }

    fn too_old(version: String) -> Self {
        Self { pending: true, ..Self::new(State::Outdated, Some(version)) }
    }

    fn note(self, note: Option<Text>) -> Self {
        Self { note, ..self }
    }
}

/// Newest version known: what the official pages said, or what this alkaline already knew.
pub fn latest(id: Id, online: &Online) -> Option<String> {
    let ours = item(id).version.map(str::to_string);
    let theirs = match id {
        Id::Pawnio => online.pawnio.clone(),
        Id::Openrgb => online.openrgb.as_ref().map(|n| n.version.clone()),
        Id::Llama => return Some(online.llama.as_ref().map_or_else(|| LLAMA.to_string(), |r| r.tag.clone())),
        _ => None,
    };
    theirs.filter(|t| ours.as_ref().is_none_or(|o| newer(t, o))).or(ours)
}

pub fn look(ctx: &Ctx, id: Id, online: &Online) -> Found {
    let latest = latest(id, online);
    let latest = latest.as_deref();
    match id {
        Id::Pawnio => {
            let state = ctx.hub.sidecar.lock().state();
            pawnio(sidecar::pawnio_version(), latest, ctx.elevated, state)
        }
        Id::Webview2 => {
            tauri::webview_version().map_or(Found::new(State::Missing, None), |v| Found::installed(v, None))
        }
        Id::Llama => llama(&runtime::builds(&ctx.paths), super::best(), latest),
        Id::Openrgb => match apps::openrgb() {
            Some(exe) => {
                let version = win::file_info(&exe.to_string_lossy()).version;
                version.map_or(Found::new(State::Installed, None), |v| Found::installed(clean(&v), latest))
            }
            None => Found::new(State::Missing, None),
        },
        Id::Vcredist => vcredist(vc_version()),
        Id::Sensors => {
            const KEY: &str = r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full";
            sensors(reg::read_u32(Hive::Hklm, KEY, "Release"), sidecar::executable().is_some())
        }
        Id::Vulkan => vulkan(runtime::vulkan_version(), vulkan_drivers()),
    }
}

/// "14.44.35211.00" and "v1.1" without what isn't the version.
fn clean(v: &str) -> String {
    v.trim_start_matches(['v', 'V']).split([' ', '+', '-']).next().unwrap_or_default().to_string()
}

fn pawnio(version: Option<String>, latest: Option<&str>, elevated: bool, sidecar: ProviderState) -> Found {
    let Some(v) = version else { return Found::new(State::Missing, None) };
    if newer(FIRST_PAWNIO, &v) {
        return Found::too_old(v);
    }
    let note = match sidecar {
        ProviderState::Active => None,
        _ if !elevated => Some(msg::comp_needs_full_mode()),
        _ => Some(msg::comp_not_reading()),
    };
    Found::installed(v, latest).note(note)
}

fn llama(builds: &[Build], best: Backend, latest: Option<&str>) -> Found {
    let Some(b) = builds.iter().find(|b| b.backend == best).or(builds.first()) else {
        return Found::new(State::Missing, None);
    };
    let old = latest.and_then(runtime::number).is_some_and(|n| n > b.number());
    let note = (b.backend != best).then(|| msg::comp_llama_better(best.label(), b.backend.label()));
    Found::new(if old { State::Outdated } else { State::Installed }, Some(format!("{} · {}", b.tag, b.backend.label())))
        .note(note)
}

fn vc_version() -> Option<String> {
    [
        r"SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\X64",
        r"SOFTWARE\WOW6432Node\Microsoft\VisualStudio\14.0\VC\Runtimes\X64",
    ]
    .iter()
    .filter(|k| reg::read_u32(Hive::Hklm, k, "Installed") == Some(1))
    .find_map(|k| reg::read_str(Hive::Hklm, k, "Version"))
}

fn vcredist(version: Option<String>) -> Found {
    let Some(v) = version.map(|v| clean(&v)) else { return Found::new(State::Missing, None) };
    if newer(VC_FLOOR, &v) {
        return Found::too_old(v).note(Some(msg::comp_vc_old(VC_FLOOR)));
    }
    Found::installed(v, None)
}

fn sensors(release: Option<u32>, bundled: bool) -> Found {
    if !bundled {
        return Found::new(State::Blocked, None).note(Some(msg::comp_no_sidecar()));
    }
    match release.filter(|r| *r >= DOTNET_FLOOR) {
        Some(r) => Found::new(State::Installed, Some(format!(".NET {}", dotnet_name(r)))),
        None => Found::new(State::Missing, None),
    }
}

/// Lowest `Release` of each version, as in the documentation of Microsoft.
fn dotnet_name(release: u32) -> &'static str {
    match release {
        533_320.. => "4.8.1",
        528_040.. => "4.8",
        _ => "4.7.2",
    }
}

/// How many graphics drivers announce Vulkan. Reading the registry doesn't wake up a card that is asleep, and loading
/// Vulkan would.
fn vulkan_drivers() -> usize {
    let listed = |path: &str| match reg::read(Hive::Hklm, path, "VulkanDriverName") {
        Ok(Some(RegValue::MultiSz(l))) => l.iter().any(|s| !s.is_empty()),
        Ok(Some(v)) => v.as_str().is_some_and(|s| !s.is_empty()),
        _ => false,
    };
    let cards = reg::subkeys(Hive::Hklm, DISPLAY).iter().filter(|k| listed(&format!(r"{DISPLAY}\{k}"))).count();
    // Each value is a driver; 0 means that it's on.
    let others = reg::values(Hive::Hklm, r"SOFTWARE\Khronos\Vulkan\Drivers");
    cards + others.iter().filter(|(_, v)| v.as_u32() == Some(0)).count()
}

fn vulkan(version: Option<String>, drivers: usize) -> Found {
    let Some(v) = version.map(|v| clean(&v)) else { return Found::new(State::Missing, None) };
    if newer(VULKAN_FLOOR, &v) {
        return Found::too_old(v);
    }
    // Newer ones come with the graphics driver, and there is no gain in having the last one.
    Found::installed(v, None).note(Some(match drivers {
        0 => msg::comp_vulkan_no_driver(),
        n => msg::comp_vulkan_drivers(n),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn pawnio_needs_a_version_that_the_sensors_understand() {
        let of = |v: Option<&str>, elevated, state| pawnio(v.map(Into::into), Some("2.2.0"), elevated, state);
        assert_eq!(of(None, true, ProviderState::MissingComponent), Found::new(State::Missing, None));
        let old = of(Some("2.0.1"), true, ProviderState::Failed);
        assert_eq!((old.state, old.pending), (State::Outdated, true));
        let previous = of(Some("2.1.0"), true, ProviderState::Active);
        assert_eq!((previous.state, previous.pending, previous.note), (State::Outdated, false, None));
        let standard = of(Some("2.2.0"), false, ProviderState::RequiresAdmin);
        assert_eq!((standard.state, standard.note), (State::Installed, Some(msg::comp_needs_full_mode())));
    }

    #[test]
    fn the_visual_c_runtime_has_a_minimum() {
        assert!(vcredist(None).pending);
        let old = vcredist(Some("v14.38.33135.00".into()));
        assert_eq!((old.state, old.pending, old.version.as_deref()), (State::Outdated, true, Some("14.38.33135.00")));
        let ok = vcredist(Some("v14.44.35211.00".into()));
        assert_eq!((ok.state, ok.pending), (State::Installed, false));
    }

    #[test]
    fn deep_sensors_need_the_program_and_dotnet() {
        assert_eq!(sensors(Some(533_325), false).state, State::Blocked);
        assert_eq!(sensors(Some(461_310), true).state, State::Missing);
        assert_eq!(sensors(None, true).state, State::Missing);
        assert_eq!(sensors(Some(461_814), true).version.as_deref(), Some(".NET 4.7.2"));
        assert_eq!(sensors(Some(533_325), true).version.as_deref(), Some(".NET 4.8.1"));
    }

    #[test]
    fn vulkan_without_a_driver_is_told() {
        assert_eq!(vulkan(None, 0).state, State::Missing);
        assert!(vulkan(Some("1.1.70.0".into()), 1).pending);
        let ok = vulkan(Some("1.4.341.0".into()), 2);
        assert_eq!((ok.state, ok.note), (State::Installed, Some(msg::comp_vulkan_drivers(2))));
        assert_eq!(vulkan(Some("1.4.341.0".into()), 0).note, Some(msg::comp_vulkan_no_driver()));
    }

    #[test]
    fn the_ai_engine_says_when_another_build_would_be_faster() {
        let b = |tag: &str, backend| Build { tag: tag.into(), backend, bytes: 1, dir: PathBuf::new() };
        assert!(llama(&[], Backend::Cpu, Some("b13368")).pending);
        let cpu = llama(&[b("b13368", Backend::Cpu)], Backend::Cuda13, Some("b13368"));
        assert_eq!((cpu.state, cpu.version.as_deref()), (State::Installed, Some("b13368 · CPU")));
        assert!(cpu.note.is_some());
        let both = [b("b13400", Backend::Cpu), b("b13368", Backend::Vulkan)];
        let old = llama(&both, Backend::Vulkan, Some("b13400"));
        assert_eq!((old.state, old.pending, old.note), (State::Outdated, false, None));
    }

    #[test]
    fn the_newest_version_known_wins() {
        let online = Online { pawnio: Some("2.3.0".into()), ..Default::default() };
        assert_eq!(latest(Id::Pawnio, &online).as_deref(), Some("2.3.0"));
        assert_eq!(latest(Id::Pawnio, &Online::default()).as_deref(), Some("2.2.0"));
        let older = Online { pawnio: Some("2.1.0".into()), ..Default::default() };
        assert_eq!(latest(Id::Pawnio, &older).as_deref(), Some("2.2.0"));
        assert_eq!(latest(Id::Webview2, &online), None);
        assert_eq!(latest(Id::Llama, &online).as_deref(), Some(LLAMA));
    }
}
