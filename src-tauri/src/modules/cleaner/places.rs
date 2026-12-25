//! Closed list of places that can be emptied. Nothing outside it is deleted.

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
    /// The same for the files, and the folders stay.
    FilesOlderThan(u64),
}

pub struct Place {
    pub id: &'static str,
    pub group: &'static str,
    pub title: Key,
    pub detail: Key,
    pub admin: bool,
    /// It doesn't come back by itself, so the person has to choose it.
    pub optional: bool,
    pub rule: Rule,
    /// Folders and files of this category that exist on this PC. Empty for the Recycle Bin, which belongs to every drive.
    pub found: Vec<PathBuf>,
}

pub const BIN: &str = "bin";

/// Roots used to build the paths. Kept apart for the tests.
#[derive(Default)]
pub struct Roots {
    pub local: Option<PathBuf>,
    pub local_low: Option<PathBuf>,
    pub windows: Option<PathBuf>,
    pub shared: Option<PathBuf>,
    pub steam: Vec<PathBuf>,
}

impl Roots {
    pub fn real() -> Self {
        Self {
            local: folders::local(),
            local_low: folders::local_low(),
            windows: folders::windows(),
            shared: folders::program_data(),
            steam: steam_libraries(),
        }
    }
}

pub fn all() -> Vec<Place> {
    let mut l = build(&Roots::real());
    l.push(bin());
    l
}

fn bin() -> Place {
    Place {
        id: BIN,
        group: "optional",
        title: Key::clean_bin,
        detail: Key::clean_bin_detail,
        admin: false,
        optional: true,
        rule: Rule::All,
        found: vec![],
    }
}

fn build(r: &Roots) -> Vec<Place> {
    let local = |l: &[&str]| -> Vec<PathBuf> { l.iter().filter_map(|p| Some(r.local.as_ref()?.join(p))).collect() };
    let low = |l: &[&str]| -> Vec<PathBuf> { l.iter().filter_map(|p| Some(r.local_low.as_ref()?.join(p))).collect() };
    let win = |l: &[&str]| -> Vec<PathBuf> { l.iter().filter_map(|p| Some(r.windows.as_ref()?.join(p))).collect() };
    let shared = |l: &[&str]| -> Vec<PathBuf> { l.iter().filter_map(|p| Some(r.shared.as_ref()?.join(p))).collect() };
    const REPORTS: [&str; 2] = [r"Microsoft\Windows\WER\ReportArchive", r"Microsoft\Windows\WER\ReportQueue"];
    let shaders = Key::clean_shaders;
    let list = [
        Place {
            id: "nvidia",
            group: "shaders",
            title: Key::clean_nvidia,
            detail: shaders,
            admin: false,
            optional: false,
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
            optional: false,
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
            optional: false,
            rule: Rule::All,
            found: low(&[r"Intel\ShaderCache"]),
        },
        Place {
            id: "directx",
            group: "shaders",
            title: Key::clean_directx,
            detail: shaders,
            admin: false,
            optional: false,
            rule: Rule::All,
            found: local(&["D3DSCache"]),
        },
        Place {
            id: "steam",
            group: "shaders",
            title: Key::clean_steam,
            detail: Key::clean_steam_detail,
            admin: false,
            optional: false,
            rule: Rule::All,
            found: r.steam.iter().map(|l| l.join(r"steamapps\shadercache")).collect(),
        },
        Place {
            id: "temp",
            group: "temp",
            title: Key::clean_temp,
            detail: Key::clean_temp_detail,
            admin: false,
            optional: false,
            rule: Rule::OlderThan(24),
            found: local(&["Temp"]),
        },
        Place {
            id: "wintemp",
            group: "temp",
            title: Key::clean_wintemp,
            detail: Key::clean_wintemp_detail,
            admin: true,
            optional: false,
            rule: Rule::OlderThan(24),
            found: win(&["Temp"]),
        },
        Place {
            id: "update",
            group: "update",
            title: Key::clean_update,
            detail: Key::clean_update_detail,
            admin: true,
            optional: false,
            rule: Rule::OlderThan(24 * 10),
            found: win(&[r"SoftwareDistribution\Download"]),
        },
        Place {
            id: "reports",
            group: "optional",
            title: Key::clean_reports,
            detail: Key::clean_reports_detail,
            admin: false,
            optional: true,
            rule: Rule::OlderThan(24 * 7),
            found: [local(&["CrashDumps"]), local(&REPORTS)].concat(),
        },
        Place {
            id: "dumps",
            group: "optional",
            title: Key::clean_dumps,
            detail: Key::clean_dumps_detail,
            admin: true,
            optional: true,
            // The folders of `LiveKernelReports` belong to Windows. `Minidump` stays out: it's small and the Crashes
            // screen reads it.
            rule: Rule::FilesOlderThan(24 * 7),
            found: [win(&["MEMORY.DMP", "LiveKernelReports"]), shared(&REPORTS)].concat(),
        },
    ];
    list.into_iter()
        .map(|p| Place { found: p.found.into_iter().filter(|f| f.exists()).collect(), ..p })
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
        for p in [
            r"Local\NVIDIA\DXCache",
            r"Low\NVIDIA\PerDriverVersion\DXCache",
            r"Local\Temp",
            r"D\steamapps\shadercache",
            r"Local\CrashDumps",
            r"Windows\Minidump",
        ] {
            std::fs::create_dir_all(d(p)).unwrap();
        }
        std::fs::write(d(r"Windows\MEMORY.DMP"), b"x").unwrap();
        let roots = Roots {
            local: Some(d("Local")),
            local_low: Some(d("Low")),
            windows: Some(d("Windows")),
            shared: Some(d("Shared")),
            steam: vec![d("Steam"), d("D")],
        };
        let l = build(&roots);
        assert_eq!(l.iter().map(|p| p.id).collect::<Vec<_>>(), ["nvidia", "steam", "temp", "reports", "dumps"]);
        // The small dumps are the ones that explain the blue screens.
        assert_eq!(l[4].found, [d(r"Windows\MEMORY.DMP")]);
        assert_eq!((l[0].found.len(), l[1].found.len()), (2, 1));
        // Nothing that belongs to the system goes without Admin.
        assert!(build(&Roots { windows: folders::windows(), ..Roots::default() }).iter().all(|p| p.admin));
        std::fs::remove_dir_all(r).unwrap();
    }

    #[test]
    fn what_does_not_come_back_waits_for_the_person() {
        let of = |optional| all().iter().filter(|p| p.optional == optional).map(|p| p.group).collect::<Vec<_>>();
        assert!(of(true).contains(&"optional") && of(true).iter().all(|g| *g == "optional"));
        assert!(!of(false).contains(&"optional"));
    }

    #[test]
    fn steam_libraries_from_the_file() {
        let t = "\"libraryfolders\"\n{\n \"0\"\n {\n  \"path\"\t\t\"C:\\\\Steam\"\n  \"label\"\t\"\"\n }\n \"1\" { \n \"path\" \"D:\\\\Games\" \n }\n}";
        assert_eq!(libraries(t), [PathBuf::from(r"C:\Steam"), PathBuf::from(r"D:\Games")]);
    }
}
