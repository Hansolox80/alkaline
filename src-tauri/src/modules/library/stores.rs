//! Where each store records the installed games.

use super::vdf::Vdf;
use crate::core::folders;
use crate::core::reg::{self, Hive};
use crate::core::win::package_family;
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    /// "store:code"
    pub id: String,
    pub name: String,
    pub store: &'static str,
    pub path: PathBuf,
    /// Size reported by the store.
    pub declared: Option<u64>,
    /// Last played, in ms since 1970.
    pub last_played: Option<u64>,
    /// Address or program that starts the game. Without it, alkaline opens the executable in the folder.
    pub launch: Option<String>,
    #[serde(skip)]
    pub launch_args: String,
    /// Code of the game inside the store.
    #[serde(skip)]
    pub key: String,
    /// Steam library where it is (`...\steamapps`).
    #[serde(skip)]
    pub library: Option<PathBuf>,
}

impl Game {
    fn new(store: &'static str, key: &str, name: &str, path: PathBuf) -> Self {
        Self {
            id: format!("{store}:{key}"),
            name: name.trim().into(),
            store,
            path,
            declared: None,
            last_played: None,
            launch: None,
            launch_args: String::new(),
            key: key.into(),
            library: None,
        }
    }

    /// Steam Workshop content downloaded for this game, which stays outside its folder.
    pub fn workshop(&self) -> Option<PathBuf> {
        Some(self.library.as_ref()?.join(r"workshop\content").join(&self.key)).filter(|p| p.is_dir())
    }
}

/// All the games found, without repetition, in alphabetical order.
pub fn all() -> Vec<Game> {
    let mut out = vec![];
    if let Some(root) = steam_root() {
        out.extend(steam(&root));
    }
    if let Some(d) = folders::program_data() {
        out.extend(epic(&d.join(r"Epic\EpicGamesLauncher\Data\Manifests")));
        out.extend(riot(&d.join("Riot Games")));
    }
    out.extend(folders::local().and_then(|d| roblox(&d)));
    out.extend(gog());
    out.extend(ea());
    out.extend(ubisoft());
    out.extend(rockstar());
    out.extend(battlenet());
    for d in drives() {
        out.extend(xbox(&d));
    }
    tidy(out)
}

/// Removes folders that no longer exist and the same installation recorded by two stores.
fn tidy(mut list: Vec<Game>) -> Vec<Game> {
    let mut seen = std::collections::HashSet::new();
    list.retain(|g| {
        let key = g.path.to_string_lossy().trim_end_matches('\\').to_lowercase();
        !g.name.is_empty() && !key.is_empty() && g.path.is_dir() && seen.insert(key)
    });
    list.sort_by_key(|g| g.name.to_lowercase());
    list
}

fn drives() -> Vec<PathBuf> {
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| format!("{}:\\", (b'A' + i) as char))
        .filter(|d| {
            let w = crate::core::win::wide(d);
            unsafe { GetDriveTypeW(windows::core::PCWSTR(w.as_ptr())) == FIXED }
        })
        .map(PathBuf::from)
        .collect()
}

/* ───────────── Steam ───────────── */

pub fn steam_root() -> Option<PathBuf> {
    reg::read_str(Hive::Hkcu, r"Software\Valve\Steam", "SteamPath")
        .or_else(|| reg::read_str(Hive::Hklm, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"))
        .map(|p| PathBuf::from(p.replace('/', r"\")))
        .filter(|p| p.is_dir())
}

pub fn steam(root: &Path) -> Vec<Game> {
    let mut libs = vec![root.to_path_buf()];
    if let Ok(t) = std::fs::read_to_string(root.join(r"steamapps\libraryfolders.vdf")) {
        let v = Vdf::parse(&t);
        for (_, f) in v.get("libraryfolders").map(Vdf::items).unwrap_or_default() {
            if let Some(p) = f.text("path") {
                libs.push(p.into());
            }
        }
    }
    let mut out = vec![];
    for lib in libs {
        let apps = lib.join("steamapps");
        for e in std::fs::read_dir(&apps).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if n.starts_with("appmanifest_") && n.ends_with(".acf") {
                if let Ok(t) = std::fs::read_to_string(e.path()) {
                    out.extend(steam_game(&t, &apps));
                }
            }
        }
    }
    out
}

fn steam_game(acf: &str, apps: &Path) -> Option<Game> {
    let v = Vdf::parse(acf);
    let s = v.get("AppState")?;
    let (id, name, dir) = (s.text("appid")?, s.text("name")?, s.text("installdir")?);
    // Components of Steam itself, not games.
    let tool = id == "228980" || ["Proton ", "Steam Linux Runtime", "SteamVR"].iter().any(|t| name.starts_with(t));
    // Bit 4 = fully installed.
    let installed = s.text("StateFlags").and_then(|f| f.parse::<u32>().ok()).is_none_or(|f| f & 4 != 0);
    if tool || !installed {
        return None;
    }
    let number = |k: &str| s.text(k).and_then(|t| t.parse::<u64>().ok()).filter(|n| *n > 0);
    Some(Game {
        declared: number("SizeOnDisk"),
        last_played: number("LastPlayed").map(|s| s * 1000),
        launch: Some(format!("steam://rungameid/{id}")),
        library: Some(apps.into()),
        ..Game::new("steam", id, name, apps.join("common").join(dir))
    })
}

/* ───────────── Epic ───────────── */

pub fn epic(manifests: &Path) -> Vec<Game> {
    files(manifests, "item").iter().filter_map(|p| epic_game(&std::fs::read_to_string(p).ok()?)).collect()
}

fn epic_game(json: &str) -> Option<Game> {
    let v: Value = serde_json::from_str(json).ok()?;
    let t = |k: &str| v[k].as_str().filter(|s| !s.is_empty());
    let (app, name, dir) = (t("AppName")?, t("DisplayName")?, t("InstallLocation")?);
    // Add-on content points to the main game.
    let dlc = t("MainGameAppName").is_some_and(|m| m != app);
    if dlc || v["bIsIncompleteInstall"].as_bool() == Some(true) {
        return None;
    }
    let launch = match (t("CatalogNamespace"), t("CatalogItemId")) {
        (Some(n), Some(i)) => format!("{n}%3A{i}%3A{app}"),
        _ => app.into(),
    };
    Some(Game {
        declared: v["InstallSize"].as_u64().filter(|n| *n > 0),
        launch: Some(format!("com.epicgames.launcher://apps/{launch}?action=launch&silent=true")),
        ..Game::new("epic", app, name, dir.replace('/', r"\").into())
    })
}

fn files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)))
        .collect()
}

/* ───────────── Registry: GOG, EA, Ubisoft, Rockstar, Battle.net ───────────── */

const WOW: &str = r"SOFTWARE\WOW6432Node";
const UNINSTALL: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

fn hklm(path: &str, name: &str) -> Option<String> {
    reg::read_str(Hive::Hklm, path, name).filter(|s| !s.trim().is_empty())
}

fn folder_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn gog() -> Vec<Game> {
    let base = format!(r"{WOW}\GOG.com\Games");
    let get = |id: String| {
        let k = format!(r"{base}\{id}");
        if hklm(&k, "dependsOn").is_some() {
            return None;
        }
        let g = Game::new("gog", &id, &hklm(&k, "gameName")?, hklm(&k, "path")?.into());
        Some(Game { launch: hklm(&k, "exe"), ..g })
    };
    reg::subkeys(Hive::Hklm, &base).into_iter().filter_map(get).collect()
}

fn ea() -> Vec<Game> {
    let mut out = vec![];
    for base in [format!(r"{WOW}\EA Games"), r"SOFTWARE\EA Games".into(), format!(r"{WOW}\Electronic Arts")] {
        for title in reg::subkeys(Hive::Hklm, &base) {
            let k = format!(r"{base}\{title}");
            if let Some(dir) = hklm(&k, "Install Dir") {
                let name = hklm(&k, "DisplayName").unwrap_or_else(|| title.clone());
                out.push(Game::new("ea", &title, &name, dir.trim_end_matches('\\').into()));
            }
        }
    }
    out
}

fn ubisoft() -> Vec<Game> {
    let base = format!(r"{WOW}\Ubisoft\Launcher\Installs");
    let get = |id: String| {
        let dir =
            PathBuf::from(hklm(&format!(r"{base}\{id}"), "InstallDir")?.replace('/', r"\").trim_end_matches('\\'));
        let name =
            hklm(&format!(r"{UNINSTALL}\Uplay Install {id}"), "DisplayName").unwrap_or_else(|| folder_name(&dir));
        Some(Game { launch: Some(format!("uplay://launch/{id}/0")), ..Game::new("ubisoft", &id, &name, dir) })
    };
    reg::subkeys(Hive::Hklm, &base).into_iter().filter_map(get).collect()
}

fn rockstar() -> Vec<Game> {
    let base = format!(r"{WOW}\Rockstar Games");
    let get = |title: String| {
        let dir = hklm(&format!(r"{base}\{title}"), "InstallFolder")?;
        let tool = ["Launcher", "Rockstar Games Social Club"].contains(&title.as_str());
        (!tool).then(|| Game::new("rockstar", &title, &title, dir.trim_end_matches('\\').into()))
    };
    reg::subkeys(Hive::Hklm, &base).into_iter().filter_map(get).collect()
}

fn battlenet() -> Vec<Game> {
    let get = |k: String| {
        let p = format!(r"{UNINSTALL}\{k}");
        let ours = hklm(&p, "Publisher").is_some_and(|v| v.starts_with("Blizzard Entertainment"));
        let name = hklm(&p, "DisplayName").filter(|n| ours && n != "Battle.net")?;
        Some(Game::new("battlenet", &k, &name, hklm(&p, "InstallLocation")?.into()))
    };
    reg::subkeys(Hive::Hklm, UNINSTALL).into_iter().filter_map(get).collect()
}

/* ───────────── Riot ───────────── */

pub fn riot(base: &Path) -> Vec<Game> {
    let client = std::fs::read_to_string(base.join("RiotClientInstalls.json")).ok().and_then(|t| riot_client(&t));
    std::fs::read_dir(base.join("Metadata"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let key = e.file_name().to_string_lossy().into_owned();
            let yaml = std::fs::read_to_string(e.path().join(format!("{key}.product_settings.yaml"))).ok()?;
            Some(with_client(riot_game(&key, &yaml)?, client.as_deref()))
        })
        .collect()
}

/// Path of the Riot Client in use.
fn riot_client(json: &str) -> Option<String> {
    let v: Value = serde_json::from_str(json).ok()?;
    let path = ["rc_default", "rc_live"].iter().find_map(|k| v[k].as_str().filter(|s| !s.is_empty()))?;
    Some(path.replace('/', r"\"))
}

/// Riot's games only open through the Riot Client. The metadata folder is called "product.channel".
fn with_client(g: Game, client: Option<&str>) -> Game {
    match (client, g.key.clone().split_once('.')) {
        (Some(c), Some((product, line))) => Game {
            launch: Some(c.into()),
            launch_args: format!("--launch-product={product} --launch-patchline={line}"),
            ..g
        },
        _ => g,
    }
}

fn riot_game(key: &str, yaml: &str) -> Option<Game> {
    // A simple "key: value" file; it doesn't need a complete YAML reader.
    let get = |k: &str| {
        yaml.lines()
            .find_map(|l| l.trim().strip_prefix(k)?.strip_prefix(':'))
            .map(|v| v.trim().trim_matches(['"', '\'']).replace('/', r"\"))
            .filter(|v| !v.is_empty())
    };
    let name = get("shortcut_name").map(|n| n.trim_end_matches(".lnk").to_string());
    let name = name.unwrap_or_else(|| key.split('.').next().unwrap_or(key).to_string());
    if key.starts_with("riot_client") {
        return None;
    }
    Some(Game::new("riot", key, &name, get("product_install_full_path")?.into()))
}

/* ───────────── Roblox ───────────── */

/// Roblox doesn't come from a store: each version gets a folder of its own, and the newest is the one that runs.
pub fn roblox(local: &Path) -> Option<Game> {
    let (_, exe) = std::fs::read_dir(local.join(r"Roblox\Versions"))
        .ok()?
        .flatten()
        .map(|e| e.path().join("RobloxPlayerBeta.exe"))
        .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
        .max()?;
    let dir = exe.parent()?.to_path_buf();
    Some(Game { launch: Some(exe.to_string_lossy().into_owned()), ..Game::new("roblox", "player", "Roblox", dir) })
}

/* ───────────── Xbox ───────────── */

/// The Xbox App writes `.GamingRoot` in the root of each drive in use, with the name of the games folder.
pub fn xbox(drive: &Path) -> Vec<Game> {
    let mut roots = std::fs::read(drive.join(".GamingRoot")).map(|b| gaming_roots(&b)).unwrap_or_default();
    if roots.is_empty() {
        roots.push("XboxGames".into());
    }
    let mut out = vec![];
    for r in roots {
        for e in std::fs::read_dir(drive.join(r)).into_iter().flatten().flatten() {
            let content = e.path().join("Content");
            let xml = std::fs::read_to_string(content.join("MicrosoftGame.config")).unwrap_or_default();
            if content.is_dir() && !xml.is_empty() {
                let folder = e.file_name().to_string_lossy().into_owned();
                let name = xbox_name(&xml).unwrap_or_else(|| folder.clone());
                out.push(Game { launch: xbox_app(&xml), ..Game::new("xbox", &folder, &name, content) });
            }
        }
    }
    out
}

/// "RGBX", count (u32) and, for each folder, a UTF-16 text ending in zero.
fn gaming_roots(b: &[u8]) -> Vec<String> {
    if !b.starts_with(b"RGBX") || b.len() < 8 {
        return vec![];
    }
    let w: Vec<u16> = b[8..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    w.split(|c| *c == 0)
        .filter(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        // Only plain folders inside the drive itself.
        .filter(|s| !s.contains("..") && !s.contains(':'))
        .map(|s| s.trim_start_matches('\\').to_string())
        .collect()
}

/// Address of the game in the Windows list of applications, the same one used by the Start menu.
fn xbox_app(xml: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')).ok()?;
    let id = doc.descendants().find(|n| n.has_tag_name("Identity"))?;
    let exe = doc
        .descendants()
        .find(|n| n.has_tag_name("Executable") && n.attribute("TargetDeviceFamily").is_none_or(|f| f == "PC"));
    let app = exe.and_then(|e| e.attribute("Id")).unwrap_or("Game");
    let family = package_family(id.attribute("Name")?, id.attribute("Publisher")?)?;
    Some(format!(r"shell:AppsFolder\{family}!{app}"))
}

fn xbox_name(xml: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')).ok()?;
    let v = doc.descendants().find(|n| n.has_tag_name("ShellVisuals"))?.attribute("DefaultDisplayName")?;
    // "ms-resource:..." is a reference, not the name.
    (!v.starts_with("ms-resource") && !v.is_empty()).then(|| v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;
    use crate::core::shake;

    #[test]
    fn steam_with_two_libraries() {
        let r = temp_dir("steam");
        let (a, b) = (r.join("Steam"), r.join("Other"));
        std::fs::create_dir_all(a.join(r"steamapps\common\Counter-Strike Global Offensive")).unwrap();
        std::fs::create_dir_all(b.join(r"steamapps\common\Hades")).unwrap();
        let esc = |p: &Path| p.to_string_lossy().replace('\\', r"\\");
        std::fs::write(
            a.join(r"steamapps\libraryfolders.vdf"),
            format!(
                r#""libraryfolders" {{ "0" {{ "path" "{}" }} "1" {{ "path" "{}" }} "2" {{ "path" "Q:\\nothing" }} }}"#,
                esc(&a),
                esc(&b)
            ),
        )
        .unwrap();
        let acf = |id: &str, name: &str, dir: &str, flags: u32| {
            format!(
                r#""AppState" {{ "appid" "{id}" "name" "{name}" "StateFlags" "{flags}" "installdir" "{dir}" "SizeOnDisk" "1234" "LastPlayed" "1700000000" }}"#
            )
        };
        let w = |lib: &Path, id: &str, t: String| {
            std::fs::write(lib.join(format!(r"steamapps\appmanifest_{id}.acf")), t).unwrap()
        };
        w(&a, "730", acf("730", "Counter-Strike 2", "Counter-Strike Global Offensive", 4));
        w(&a, "228980", acf("228980", "Steamworks Common Redistributables", "Shared", 4));
        w(&b, "1145360", acf("1145360", "Hades", "Hades", 4));
        w(&b, "10", acf("10", "Downloading", "Downloading", 1026));
        w(&b, "11", acf("11", "Folder gone", "Gone", 4));
        let l = tidy(steam(&a));
        assert_eq!(l.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Counter-Strike 2", "Hades"]);
        assert_eq!((l[0].declared, l[0].last_played), (Some(1234), Some(1_700_000_000_000)));
        assert_eq!(l[0].launch.as_deref(), Some("steam://rungameid/730"));
        assert!(l[1].path.ends_with(r"Other\steamapps\common\Hades"));
        std::fs::remove_dir_all(r).unwrap();
    }

    #[test]
    fn epic_ignores_dlc_and_half_installed_games() {
        let base = r#""AppName":"Sugar","DisplayName":"Rocket League","InstallLocation":"D:/Epic/rocketleague","InstallSize":25000,"CatalogNamespace":"ns","CatalogItemId":"it""#;
        let g = epic_game(&format!("{{{base}}}")).unwrap();
        assert_eq!((g.id.as_str(), g.declared), ("epic:Sugar", Some(25000)));
        assert_eq!(g.path, PathBuf::from(r"D:\Epic\rocketleague"));
        assert_eq!(g.launch.unwrap(), "com.epicgames.launcher://apps/ns%3Ait%3ASugar?action=launch&silent=true");
        assert!(epic_game(&format!(r#"{{{base},"MainGameAppName":"Other"}}"#)).is_none());
        assert!(epic_game(&format!(r#"{{{base},"bIsIncompleteInstall":true}}"#)).is_none());
        assert!(epic_game("not json").is_none());
    }

    #[test]
    fn roblox_uses_the_newest_version() {
        let r = temp_dir("roblox");
        assert!(roblox(&r).is_none());
        for v in ["version-a", "version-b"] {
            let d = r.join(r"Roblox\Versions").join(v);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("RobloxPlayerBeta.exe"), v).unwrap();
        }
        let old = std::fs::File::options().write(true).open(r.join(r"Roblox\Versions\version-b\RobloxPlayerBeta.exe"));
        old.unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
        // Folder of a version without the game (just the Studio, for example).
        std::fs::create_dir_all(r.join(r"Roblox\Versions\version-c")).unwrap();
        let g = roblox(&r).unwrap();
        assert!(g.path.ends_with("version-a"), "{:?}", g.path);
        std::fs::remove_dir_all(r).unwrap();
    }

    #[test]
    fn riot_and_xbox() {
        let y = "product_install_full_path: \"C:/Riot Games/VALORANT/live\"\nshortcut_name: \"VALORANT.lnk\"\n";
        let g = riot_game("valorant.live", y).unwrap();
        assert_eq!((g.name.as_str(), g.path), ("VALORANT", PathBuf::from(r"C:\Riot Games\VALORANT\live")));
        assert!(riot_game("riot_client.", y).is_none());
        let client = riot_client(r#"{"rc_default":"C:/Riot Games/Riot Client/RiotClientServices.exe"}"#).unwrap();
        let g = with_client(riot_game("valorant.live", y).unwrap(), Some(&client));
        assert_eq!(g.launch.as_deref(), Some(r"C:\Riot Games\Riot Client\RiotClientServices.exe"));
        assert_eq!(g.launch_args, "--launch-product=valorant --launch-patchline=live");

        let mut b = b"RGBX\x01\0\0\0".to_vec();
        b.extend("Games\0".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(gaming_roots(&b), ["Games"]);
        assert!(gaming_roots(b"RGB").is_empty());

        let r = temp_dir("xbox");
        let c = r.join(r"XboxGames\Forza Horizon 5\Content");
        std::fs::create_dir_all(&c).unwrap();
        std::fs::write(
            c.join("MicrosoftGame.config"),
            r#"<?xml version="1.0"?><Game>
              <Identity Name="Microsoft.WindowsStore" Publisher="CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US"/>
              <ExecutableList><Executable Name="a.exe" TargetDeviceFamily="XboxOne" Id="X"/><Executable Name="b.exe" TargetDeviceFamily="PC" Id="Forza"/></ExecutableList>
              <ShellVisuals DefaultDisplayName="Forza Horizon 5"/></Game>"#,
        )
        .unwrap();
        let l = xbox(&r);
        assert_eq!((l.len(), l[0].name.as_str()), (1, "Forza Horizon 5"));
        assert_eq!(l[0].launch.as_deref(), Some(r"shell:AppsFolder\Microsoft.WindowsStore_8wekyb3d8bbwe!Forza"));
        std::fs::remove_dir_all(r).unwrap();
    }

    #[test]
    fn a_damaged_file_of_a_store_stops_nothing() {
        let mut b = b"RGBX\x01\0\0\0".to_vec();
        b.extend("Games\0".encode_utf16().flat_map(u16::to_le_bytes));
        shake::bytes(&b, |b| drop(gaming_roots(b)));
        let xml = r#"<?xml version="1.0"?><Game><Identity Name="A.B" Publisher="CN=A, C=US"/>
            <ExecutableList><Executable Name="b.exe" TargetDeviceFamily="PC" Id="B"/></ExecutableList>
            <ShellVisuals DefaultDisplayName="The game"/></Game>"#;
        assert!(xbox_app(xml).is_some() && xbox_name(xml).is_some());
        shake::text(xml, |x| drop((xbox_app(x), xbox_name(x))));
        let yaml = "product_install_full_path: \"C:/Riot Games/VALORANT/live\"\nshortcut_name: \"VALORANT.lnk\"\n";
        shake::text(yaml, |y| drop(riot_game("valorant.live", y)));
        shake::text("valorant.live", |k| drop(riot_game(k, yaml)));
        let epic = r#"{"AppName":"Sugar","DisplayName":"Rocket League","InstallLocation":"D:/Epic/rocketleague","InstallSize":25000}"#;
        shake::text(epic, |j| drop(epic_game(j)));
        let acf = r#""AppState" { "appid" "730" "name" "CS" "StateFlags" "4" "installdir" "cs" "SizeOnDisk" "1234" }"#;
        shake::text(acf, |a| drop(steam_game(a, Path::new(r"C:\none"))));
    }
}
