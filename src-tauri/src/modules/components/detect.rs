//! What is already on this PC. It only reads: files, the registry and what the programs say about themselves.

use super::catalog::{item, Id};
use super::online::Online;
use super::receipt::{self, Newest, Receipt};
use super::version::{newer, plain};
use crate::core::providers::sidecar::{self, FIRST_PAWNIO};
use crate::core::providers::ProviderState;
use crate::core::reg::{self, Hive, RegValue};
use crate::core::runtime::{self, Backend, Build};
use crate::core::{ai_programs, apps, folders, win, Ctx};
use crate::i18n::{msg, Text};
use serde::Serialize;
use std::path::PathBuf;

/// The AI programs built with recent compilers close by themselves with an older runtime.
const VC_FLOOR: &str = "14.40";
/// What current graphics programs, llama.cpp included, ask for.
const VULKAN_FLOOR: &str = "1.3";
/// .NET Framework 4.7.2.
const DOTNET_FLOOR: u32 = 461_808;
const DISPLAY: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
const SOFTWARE_COMPONENTS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{5c4c3332-344d-483c-8739-259e934c9cc8}";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Installed,
    Missing,
    /// It works, and there is a newer one.
    Outdated,
    /// Installed, and Windows needs a restart to finish.
    Restart,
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
    pub fn new(state: State, version: Option<String>) -> Self {
        Self { state, version, note: None, pending: state == State::Missing }
    }

    /// It's here. The receipt of alkaline counts first, and then what the program declares.
    fn judge(declared: &[Option<String>], receipt: Option<&Receipt>, newest: Option<&Newest>) -> Self {
        let told = |v: &&String| super::version::normalize_component_version(v).is_some();
        let tag = receipt.and_then(|r| r.installed_tag.as_ref());
        let Some(here) = tag.filter(told).or_else(|| declared.iter().flatten().find(told)) else {
            // There is nothing to compare: an update offered now would be offered again after installing it.
            return Self::new(State::Installed, None).note(Some(msg::comp_no_version()));
        };
        let same = receipt.zip(newest).is_some_and(|(r, n)| r.is(n));
        let old = !same && newest.is_some_and(|n| newer(&n.tag, here));
        Self::new(if old { State::Outdated } else { State::Installed }, Some(plain(here)))
    }

    fn too_old(version: String) -> Self {
        Self { pending: true, ..Self::new(State::Outdated, Some(version)) }
    }

    fn note(self, note: Option<Text>) -> Self {
        Self { note, ..self }
    }
}

/// The newest release that the button can really install: the one of the official page or the one in the catalog.
pub fn newest(id: Id, online: &Online, engine: Backend) -> Option<Newest> {
    if id == Id::Llama {
        let e = super::engine(engine, online);
        return Some(Newest { sha256: e.packages.first().map(|p| p.sha256.clone()), tag: e.tag });
    }
    let ours = item(id);
    let ours = ours.tag.map(|t| Newest { tag: t.into(), sha256: ours.sha256().map(Into::into) });
    let theirs = match id {
        Id::Pawnio => online.pawnio.clone(),
        Id::Openrgb => {
            online.openrgb.as_ref().map(|n| Newest { tag: n.tag.clone(), sha256: Some(n.package.sha256.clone()) })
        }
        _ => None,
    };
    theirs.filter(|t| ours.as_ref().is_none_or(|o| newer(&t.tag, &o.tag))).or(ours)
}

/// The main file of a component, to recognize later the one that alkaline installed.
pub fn file(ctx: &Ctx, id: Id) -> Option<PathBuf> {
    let system = |name: &str| Some(folders::windows()?.join("System32").join(name));
    let path = match id {
        Id::Pawnio => sidecar::pawnio_folder()?.join("PawnIOLib.dll"),
        Id::Llama => runtime::builds(&ctx.paths).first()?.exe(runtime::SERVER),
        Id::Openrgb => apps::openrgb()?,
        Id::Vcredist => system("vcruntime140.dll")?,
        Id::Sensors => folders::windows()?.join(r"Microsoft.NET\Framework64\v4.0.30319\clr.dll"),
        Id::Vulkan => runtime::vulkan_loader()?,
        // It updates itself, and moves to another folder each time.
        Id::Webview2 => return None,
    };
    path.is_file().then_some(path)
}

pub fn look(ctx: &Ctx, id: Id, online: &Online) -> Found {
    let receipt = receipt::find(&ctx.paths, id);
    if let Some(r) = receipt.as_ref().filter(|r| r.restart == Some(win::boot_id())) {
        let version = r.installed_tag.as_deref().map(plain);
        return Found::new(State::Restart, version).note(Some(msg::comp_restart()));
    }
    let receipt = receipt.filter(|r| r.install_path.is_some() && file(ctx, id).is_some_and(|f| r.describes(&f)));
    let receipt = receipt.as_ref();
    match id {
        Id::Pawnio => {
            let state = ctx.hub.sidecar.lock().state();
            let newest = newest(id, online, Backend::Cpu);
            pawnio(sidecar::pawnio_version(), receipt, newest.as_ref(), ctx.elevated, state)
        }
        Id::Webview2 => {
            tauri::webview_version().map_or(Found::new(State::Missing, None), |v| Found::judge(&[Some(v)], None, None))
        }
        Id::Llama => {
            let best = super::best();
            let others = ai_programs::engines(&ai_programs::recent(ctx));
            llama(&runtime::builds(&ctx.paths), best, newest(id, online, best).as_ref(), &others)
        }
        Id::Openrgb => {
            let exe = apps::openrgb();
            let listed = apps::installed().into_iter().find(|p| p.title.eq_ignore_ascii_case("OpenRGB"));
            if exe.is_none() && listed.is_none() {
                return Found::new(State::Missing, None);
            }
            let own = exe.and_then(|e| win::file_info(&e.to_string_lossy()).version);
            let newest = newest(id, online, Backend::Cpu);
            openrgb(own, listed.and_then(|p| p.version), receipt, newest.as_ref())
        }
        Id::Vcredist => vcredist(vc_version()),
        Id::Sensors => {
            const KEY: &str = r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full";
            sensors(reg::read_u32(Hive::Hklm, KEY, "Release"), sidecar::executable().is_some())
        }
        Id::Vulkan => vulkan(runtime::vulkan_version(), vulkan_drivers()),
    }
}

fn pawnio(
    version: Option<String>,
    receipt: Option<&Receipt>,
    newest: Option<&Newest>,
    elevated: bool,
    sidecar: ProviderState,
) -> Found {
    let Some(v) = version else { return Found::new(State::Missing, None) };
    let found = Found::judge(&[Some(v.clone())], receipt, newest);
    if newer(FIRST_PAWNIO, found.version.as_deref().unwrap_or(&v)) {
        return Found::too_old(v);
    }
    let note = match sidecar {
        ProviderState::Active => None,
        _ if !elevated => Some(msg::comp_needs_full_mode()),
        _ => Some(msg::comp_not_reading()),
    };
    match note {
        Some(n) => found.note(Some(n)),
        None => found,
    }
}

/// `own` is what the program declares and `listed` is what Windows wrote down when it was installed. The official
/// releases declare "0.0.0.0" in the program, and only the list of Windows has the real one.
fn openrgb(own: Option<String>, listed: Option<String>, receipt: Option<&Receipt>, newest: Option<&Newest>) -> Found {
    Found::judge(&[own, listed], receipt, newest)
}

fn names(all: &[&str]) -> Vec<Text> {
    all.iter().map(|n| Text::plain(*n)).collect()
}

/// `others` = programs of this PC that already run AI models. With one of them, nothing here depends on llama.cpp.
fn llama(builds: &[Build], best: Backend, newest: Option<&Newest>, others: &[&str]) -> Found {
    let Some(b) = builds.iter().find(|b| b.backend == best).or(builds.first()) else {
        let missing = Found::new(State::Missing, None);
        return match others {
            [] => missing,
            _ => Found { pending: false, ..missing }.note(Some(msg::comp_llama_optional(names(others), others.len()))),
        };
    };
    let old = newest.is_some_and(|n| newer(&n.tag, &b.tag));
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
    let Some(v) = version else { return Found::new(State::Missing, None) };
    if newer(VC_FLOOR, &v) {
        return Found::too_old(plain(&v)).note(Some(msg::comp_vc_old(VC_FLOOR)));
    }
    Found::judge(&[Some(v)], None, None)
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
    // The card itself or a part of its driver says where the file is, and sometimes both do.
    let mut files: Vec<String> = [DISPLAY, SOFTWARE_COMPONENTS]
        .iter()
        .flat_map(|class| reg::subkeys(Hive::Hklm, class).into_iter().map(move |k| format!(r"{class}\{k}")))
        .flat_map(|key| match reg::read(Hive::Hklm, &key, "VulkanDriverName") {
            Ok(Some(RegValue::MultiSz(list))) => list,
            Ok(Some(v)) => v.as_str().map(str::to_string).into_iter().collect(),
            _ => vec![],
        })
        .collect();
    // Here each value is a driver; 0 means that it's on.
    let others = reg::values(Hive::Hklm, r"SOFTWARE\Khronos\Vulkan\Drivers");
    files.extend(others.into_iter().filter(|(_, v)| v.as_u32() == Some(0)).map(|(file, _)| file));
    files.retain(|f| !f.is_empty());
    files.iter_mut().for_each(|f| f.make_ascii_lowercase());
    files.sort_unstable();
    files.dedup();
    files.len()
}

fn vulkan(version: Option<String>, drivers: usize) -> Found {
    let Some(v) = version else { return Found::new(State::Missing, None) };
    if newer(VULKAN_FLOOR, &v) {
        return Found::too_old(plain(&v));
    }
    // Newer ones come with the graphics driver, and there is no gain in having the last one.
    Found::judge(&[Some(v)], None, None).note(Some(match drivers {
        0 => msg::comp_vulkan_no_driver(),
        n => msg::comp_vulkan_drivers(n),
    }))
}

#[cfg(test)]
mod tests {
    use super::super::catalog::{Package, LLAMA};
    use super::super::online::{Newer, Release};
    use super::*;

    fn tag(tag: &str) -> Newest {
        Newest { tag: tag.into(), sha256: Some(format!("hash of {tag}")) }
    }

    /// The receipt of a release that alkaline installed.
    fn receipt(tag: &str) -> Receipt {
        Receipt::new(Id::Openrgb, Some(tag), Some(&format!("hash of {tag}")), None, 1)
    }

    /// The official OpenRGB 1.1 installs a program that declares the version 0.0.0.0. Compared with 1.1, it was always
    /// old, and the same update came back after every installation.
    #[test]
    fn openrgb_without_a_version_does_not_ask_for_the_same_update_forever() {
        let zeros = || Some("0.0.0.0".to_string());
        // Installed by alkaline, by hand with the entry of Windows, and by hand from a .zip, without any entry.
        let ours = openrgb(zeros(), None, Some(&receipt("release_0.9")), Some(&tag("release_0.9")));
        assert_eq!((ours.state, ours.version.as_deref(), ours.note), (State::Installed, Some("0.9"), None));
        let listed = openrgb(zeros(), Some("1.1.0".into()), None, Some(&tag("release_1.1")));
        assert_eq!((listed.state, listed.version.as_deref()), (State::Installed, Some("1.1.0")));
        for own in [zeros(), None, Some(String::new())] {
            let unknown = openrgb(own, None, None, Some(&tag("release_1.1")));
            assert_eq!((unknown.state, unknown.version, unknown.pending), (State::Installed, None, false));
            assert_eq!(unknown.note, Some(msg::comp_no_version()));
        }
    }

    #[test]
    fn a_real_update_is_offered_and_ends_after_installing_it() {
        let zeros = || Some("0.0.0.0".to_string());
        let (old, new) = (receipt("release_1.1"), tag("release_1.2"));
        let before = openrgb(zeros(), Some("1.1.0".into()), Some(&old), Some(&new));
        assert_eq!((before.state, before.version.as_deref(), before.pending), (State::Outdated, Some("1.1"), false));
        // Even if the entry of Windows still tells the old version, what alkaline installed is the new one.
        let after = openrgb(zeros(), Some("1.1.0".into()), Some(&receipt("release_1.2")), Some(&new));
        assert_eq!((after.state, after.version.as_deref()), (State::Installed, Some("1.2")));
        // The same file with another name of release.
        let same = Newest { tag: "release_9".into(), sha256: old.asset_sha256.clone() };
        assert_eq!(openrgb(zeros(), None, Some(&old), Some(&same)).state, State::Installed);
        // Without a receipt, an old version that says so is still found.
        assert_eq!(openrgb(zeros(), Some("1.0".into()), None, Some(&new)).state, State::Outdated);
    }

    #[test]
    fn pawnio_needs_a_version_that_the_sensors_understand() {
        let of =
            |v: Option<&str>, elevated, state| pawnio(v.map(Into::into), None, Some(&tag("2.2.0")), elevated, state);
        assert_eq!(of(None, true, ProviderState::MissingComponent), Found::new(State::Missing, None));
        let old = of(Some("2.0.1"), true, ProviderState::Failed);
        assert_eq!((old.state, old.pending), (State::Outdated, true));
        let previous = of(Some("2.1.0"), true, ProviderState::Active);
        assert_eq!((previous.state, previous.pending, previous.note), (State::Outdated, false, None));
        let standard = of(Some("2.2.0"), false, ProviderState::RequiresAdmin);
        assert_eq!((standard.state, standard.note), (State::Installed, Some(msg::comp_needs_full_mode())));
        // An installer that keeps the old number in Windows doesn't come back forever either.
        let late =
            pawnio(Some("2.2.0".into()), Some(&receipt("2.3.0")), Some(&tag("2.3.0")), true, ProviderState::Active);
        assert_eq!((late.state, late.version.as_deref()), (State::Installed, Some("2.3.0")));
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

    /// https://github.com/KhronosGroup/Vulkan-Loader/blob/main/docs/LoaderDriverInterface.md
    #[test]
    fn a_vulkan_driver_is_found_in_every_place_where_windows_keeps_them() {
        const LISTED: &str = r"SOFTWARE\Khronos\Vulkan\Drivers";
        let write = |key: &str, name: &str, value: RegValue| reg::write(Hive::Hklm, key, name, &value).unwrap();
        let files = |paths: &[&str]| RegValue::MultiSz(paths.iter().map(|p| p.to_string()).collect());
        let (card, part) = (format!(r"{DISPLAY}\0000"), format!(r"{SOFTWARE_COMPONENTS}\0042"));
        // Turned off, a driver isn't loaded.
        write(LISTED, r"C:\listed.json", RegValue::Dword(1));
        write(&part, "DriverDesc", RegValue::Sz("Realtek Audio Universal Service".into()));
        write(&card, "VulkanDriverName", files(&[r"C:\drivers\card.json"]));
        assert_eq!(vulkan_drivers(), 1);
        write(&part, "VulkanDriverName", files(&[r"C:\drivers\part.json"]));
        assert_eq!(vulkan_drivers(), 2);
        // The same driver announced by the card and by a part of it is one.
        write(&part, "VulkanDriverName", files(&[r"c:\Drivers\CARD.json", ""]));
        assert_eq!(vulkan_drivers(), 1);
        write(LISTED, r"C:\listed.json", RegValue::Dword(0));
        assert_eq!(vulkan_drivers(), 2);
    }

    #[test]
    fn the_ai_engine_says_when_another_build_would_be_faster() {
        let b = |tag: &str, backend| Build { tag: tag.into(), backend, bytes: 1, dir: PathBuf::new() };
        assert!(llama(&[], Backend::Cpu, Some(&tag("b13368")), &[]).pending);
        let cpu = llama(&[b("b13368", Backend::Cpu)], Backend::Cuda13, Some(&tag("b13368")), &[]);
        assert_eq!((cpu.state, cpu.version.as_deref()), (State::Installed, Some("b13368 · CPU")));
        assert!(cpu.note.is_some());
        let both = [b("b13400", Backend::Cpu), b("b13368", Backend::Vulkan)];
        let old = llama(&both, Backend::Vulkan, Some(&tag("b13400")), &["Ollama"]);
        assert_eq!((old.state, old.pending, old.note), (State::Outdated, false, None));
    }

    #[test]
    fn whoever_already_has_ollama_is_not_told_to_install_llama_cpp() {
        let optional = llama(&[], Backend::Cpu, Some(&tag("b13368")), &["Ollama", "LM Studio"]);
        // It can still be installed, but nothing counts it as missing.
        assert_eq!((optional.state, optional.pending), (State::Missing, false));
        assert!(optional.note.is_some_and(|n| n.has("Ollama") && n.has("LM Studio")));
    }

    /// The newest release may still have no package for this PC. Offering it, the button would install the one of the
    /// catalog again and again.
    #[test]
    fn the_engine_never_promises_a_build_that_the_button_does_not_install() {
        let cpu = Package { file: "llama-b99999-bin-win-cpu-x64.zip".into(), sha256: "c1".into(), bytes: 1 };
        let online =
            Online { llama: Some(Release { tag: "b99999".into(), packages: vec![cpu] }), ..Default::default() };
        let of = |b| newest(Id::Llama, &online, b).unwrap();
        assert_eq!((of(Backend::Cuda13).tag.as_str(), of(Backend::Cpu).tag.as_str()), (LLAMA, "b99999"));
        assert_eq!(of(Backend::Cpu).sha256.as_deref(), Some("c1"));
        for b in Backend::ALL {
            assert_eq!(of(b).tag, super::super::engine(b, &online).tag);
        }
    }

    #[test]
    fn the_newest_version_known_wins() {
        let of = |id, online: &Online| newest(id, online, Backend::Cpu).map(|n| n.tag);
        let pawnio = |v: &str| Online { pawnio: Some(tag(v)), ..Default::default() };
        assert_eq!(of(Id::Pawnio, &pawnio("2.3.0")).as_deref(), Some("2.3.0"));
        assert_eq!(of(Id::Pawnio, &Online::default()).as_deref(), Some("2.2.0"));
        assert_eq!(of(Id::Pawnio, &pawnio("2.1.0")).as_deref(), Some("2.2.0"));
        assert_eq!(of(Id::Webview2, &Online::default()), None);
        assert_eq!(of(Id::Llama, &Online::default()).as_deref(), Some(LLAMA));
        let package = Package { file: "o.msi".into(), sha256: "o1".into(), bytes: 1 };
        let online = Online {
            openrgb: Some(Newer { tag: "release_1.2".into(), url: "u".into(), package }),
            ..Default::default()
        };
        let new = newest(Id::Openrgb, &online, Backend::Cpu).unwrap();
        assert_eq!((new.tag.as_str(), new.sha256.as_deref()), ("release_1.2", Some("o1")));
    }
}
