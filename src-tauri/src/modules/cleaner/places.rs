//! Closed list of folders that can be emptied. Nothing outside it is deleted.

use crate::core::folders;
use crate::core::reg::{self, Hive};
use crate::i18n::Key;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rule {
    /// Cache rebuilt by the driver or by the game: everything can go.
    All,
    /// Only what hasn't changed for this many hours: open programs use the new files.
    OlderThan(u64),
}

pub struct Place {
    pub id: &'static str,
    pub group: &'static str,
    pub title: Key,
    pub detail: Key,
    pub admin: bool,
    pub rule: Rule,
    /// Folders of this category that exist on this PC.
    pub found: Vec<PathBuf>,
}

/// Roots used to build the paths. Kept apart for the tests.
#[derive(Default)]
pub struct Roots {
    pub local: Option<PathBuf>,
    pub local_low: Option<PathBuf>,
    pub windows: Option<PathBuf>,
    pub steam: Vec<PathBuf>,
}

impl Roots {
    pub fn real() -> Self {
        Self {
            local: folders::local(),
            local_low: folders::local_low(),
            windows: folders::windows(),
            steam: steam_libraries(),
        }
    }
}

pub fn all() -> Vec<Place> {
    build(&Roots::real())
}

fn build(r: &Roots) -> Vec<Place> {
    let local = |l: &[&str]| -> Vec<PathBuf> { l.iter().filter_map(|p| Some(r.local.as_ref()?.join(p))).collect() };
    let low = |l: &[&str]| -> Vec<PathBuf> { l.iter().filter_map(|p| Some(r.local_low.as_ref()?.join(p))).collect() };
    let win = |p: &str| -> Vec<PathBuf> { r.windows.iter().map(|w| w.join(p)).collect() };
    let shaders = Key::clean_shaders;
    let list = [
        Place {
            id: "nvidia",
            group: "shaders",
            title: Key::clean_nvidia,
            detail: shaders,
            admin: false,
            rule: Rule::All,
            found: [
                local(&[r"NVIDIA\DXCache", r"NVIDIA\GLCache", r"NVIDIA Corporation\NV_Cache"]),
                low(&[r"NVIDIA\PerDriverVersion\DXCache", r"NVIDIA\PerDriverVersion\GLCache"]),
            ]
            .concat(),
        },
        Place {
            id: "amd",
            group: "shaders",
            title: Key::clean_amd,
            detail: shaders,
            admin: false,
            rule: Rule::All,
            found: [
                local(&[
                    r"AMD\DxCache",
                    r"AMD\DxcCache",
                    r"AMD\GLCache",
                    r"AMD\VkCache",
                    r"AMD\OglpCache",
                    r"AMD\Dx9Cache",
                ]),
                low(&[r"AMD\DxCache", r"AMD\DxcCache"]),
            ]
            .concat(),
        },
        Place {
            id: "intel",
            group: "shaders",
            title: Key::clean_intel,
            detail: shaders,
            admin: false,
            rule: Rule::All,
            found: low(&[r"Intel\ShaderCache"]),
        },
        Place {
            id: "directx",
            group: "shaders",
            title: Key::clean_directx,
            detail: shaders,
            admin: false,
            rule: Rule::All,
            found: local(&["D3DSCache"]),
        },
        Place {
            id: "steam",
            group: "shaders",
            title: Key::clean_steam,
            detail: Key::clean_steam_detail,
            admin: false,
            rule: Rule::All,
            found: r.steam.iter().map(|l| l.join(r"steamapps\shadercache")).collect(),
        },
        Place {
            id: "temp",
            group: "temp",
            title: Key::clean_temp,
            detail: Key::clean_temp_detail,
            admin: false,
            rule: Rule::OlderThan(24),
            found: local(&["Temp"]),
        },
        Place {
            id: "wintemp",
            group: "temp",
            title: Key::clean_wintemp,
            detail: Key::clean_wintemp_detail,
            admin: true,
            rule: Rule::OlderThan(24),
            found: win("Temp"),
        },
        Place {
            id: "update",
            group: "update",
            title: Key::clean_update,
            detail: Key::clean_update_detail,
            admin: true,
            rule: Rule::OlderThan(24 * 10),
            found: win(r"SoftwareDistribution\Download"),
        },
    ];
    list.into_iter()
        .map(|p| Place { found: p.found.into_iter().filter(|f| f.is_dir()).collect(), ..p })
        .filter(|p| !p.found.is_empty())
        .collect()
}

/// Steam libraries on any drive.
fn steam_libraries() -> Vec<PathBuf> {
    let root =
        reg::read_str(Hive::Hkcu, r"Software\Valve\Steam", "SteamPath").map(|p| PathBuf::from(p.replace('/', r"\")));
    let Some(root) = root.filter(|p| p.is_dir()) else { return vec![] };
    let text = std::fs::read_to_string(root.join(r"steamapps\libraryfolders.vdf")).unwrap_or_default();
    let mut out = vec![root];
    for p in libraries(&text) {
        if !out.iter().any(|o| o.as_os_str().eq_ignore_ascii_case(&p)) {
            out.push(p);
        }
    }
    out
}

/// Only the lines `"path"  "D:\\SteamLibrary"` matter here.
fn libraries(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|l| {
            let mut q = l.split('"').skip(1).step_by(2);
            (q.next()? == "path").then(|| q.next())?
        })
        .map(|p| PathBuf::from(p.replace(r"\\", r"\")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    #[test]
    fn only_shows_what_exists() {
        let r = temp_dir("places");
        let d = |p: &str| r.join(p);
        for p in
            [r"Local\NVIDIA\DXCache", r"Low\NVIDIA\PerDriverVersion\DXCache", r"Local\Temp", r"D\steamapps\shadercache"]
        {
            std::fs::create_dir_all(d(p)).unwrap();
        }
        let roots = Roots {
            local: Some(d("Local")),
            local_low: Some(d("Low")),
            windows: Some(d("Windows")),
            steam: vec![d("Steam"), d("D")],
        };
        let l = build(&roots);
        assert_eq!(l.iter().map(|p| p.id).collect::<Vec<_>>(), ["nvidia", "steam", "temp"]);
        assert_eq!((l[0].found.len(), l[1].found.len()), (2, 1));
        // Nothing that belongs to the system goes without Admin.
        assert!(build(&Roots { windows: folders::windows(), ..Roots::default() }).iter().all(|p| p.admin));
        std::fs::remove_dir_all(r).unwrap();
    }

    #[test]
    fn steam_libraries_from_the_file() {
        let t = "\"libraryfolders\"\n{\n \"0\"\n {\n  \"path\"\t\t\"C:\\\\Steam\"\n  \"label\"\t\"\"\n }\n \"1\" { \n \"path\" \"D:\\\\Games\" \n }\n}";
        assert_eq!(libraries(t), [PathBuf::from(r"C:\Steam"), PathBuf::from(r"D:\Jogos")]);
    }
}
