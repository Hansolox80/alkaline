//! AI programs on this PC: where they are, which version, whether they are open and in which port they answer.

use crate::core::reg::{self, Hive};
use crate::core::{folders, ip, runtime, win, Ctx, Res};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Id {
    Ollama,
    Lmstudio,
    Llama,
    Jan,
    Gpt4all,
    Koboldcpp,
    Comfyui,
    Webui,
    Openwebui,
}

#[derive(Clone, Copy)]
enum Base {
    Local,
    Roaming,
    Profile,
    Programs,
}

pub struct Known {
    pub id: Id,
    pub name: &'static str,
    /// Names of its processes, in lowercase.
    exes: &'static [&'static str],
    /// How its name starts in the list of installed programs of Windows.
    title: &'static str,
    /// Where its installer puts the main file.
    places: &'static [(Base, &'static str)],
    /// How the name of the folder starts when it comes in a ZIP or from Git, and the file to look for inside.
    folder: Option<(&'static [&'static str], &'static str)>,
    /// Ports that it uses by default.
    pub ports: &'static [u16],
    pub page: &'static str,
}

pub static KNOWN: [Known; 9] = [
    Known {
        id: Id::Ollama,
        name: "Ollama",
        exes: &["ollama.exe", "ollama app.exe"],
        title: "Ollama",
        places: &[(Base::Local, r"Programs\Ollama\ollama.exe")],
        folder: None,
        ports: &[11434],
        page: "https://ollama.com/download",
    },
    Known {
        id: Id::Lmstudio,
        name: "LM Studio",
        exes: &["lm studio.exe", "llmster.exe"],
        title: "LM Studio",
        places: &[(Base::Local, r"Programs\LM Studio\LM Studio.exe"), (Base::Programs, r"LM Studio\LM Studio.exe")],
        folder: None,
        ports: &[1234],
        page: "https://lmstudio.ai/download",
    },
    Known {
        id: Id::Llama,
        name: "llama.cpp",
        exes: &["llama-server.exe", "llama-cli.exe", "llama.exe"],
        title: "llama.cpp",
        places: &[],
        folder: Some((&["llama-b", "llama.cpp"], "llama-server.exe")),
        ports: &[9931, 8080],
        page: "https://github.com/ggml-org/llama.cpp/releases",
    },
    Known {
        id: Id::Jan,
        name: "Jan",
        exes: &["jan.exe"],
        title: "Jan",
        places: &[(Base::Local, r"Programs\jan\Jan.exe"), (Base::Local, r"Jan\Jan.exe")],
        folder: None,
        ports: &[1337],
        page: "https://jan.ai",
    },
    Known {
        id: Id::Gpt4all,
        name: "GPT4All",
        exes: &[],
        title: "GPT4All",
        places: &[(Base::Profile, r"gpt4all\bin\chat.exe"), (Base::Local, r"nomic.ai\GPT4All\bin\chat.exe")],
        folder: None,
        ports: &[4891],
        page: "https://www.nomic.ai/gpt4all",
    },
    Known {
        id: Id::Koboldcpp,
        name: "KoboldCpp",
        exes: &["koboldcpp"],
        title: "KoboldCpp",
        places: &[],
        folder: Some((&["koboldcpp"], "koboldcpp.exe")),
        ports: &[5001],
        page: "https://github.com/LostRuins/koboldcpp/releases",
    },
    Known {
        id: Id::Comfyui,
        name: "ComfyUI",
        exes: &["comfyui.exe", "comfy desktop.exe"],
        title: "Comfy",
        places: &[
            (Base::Local, r"Programs\@comfyorgcomfyui-electron\ComfyUI.exe"),
            (Base::Local, r"Programs\Comfy Desktop\Comfy Desktop.exe"),
            (Base::Local, r"Comfy-Desktop"),
        ],
        folder: Some((&["comfyui"], "")),
        ports: &[8188, 8000],
        page: "https://www.comfy.org/download",
    },
    Known {
        id: Id::Webui,
        name: "Stable Diffusion WebUI / Forge",
        exes: &[],
        title: "Stable Diffusion WebUI",
        places: &[],
        folder: Some((&["stable-diffusion-webui", "webui_forge", "sd-webui", "sd.webui"], "")),
        ports: &[7860],
        page: "https://github.com/AUTOMATIC1111/stable-diffusion-webui",
    },
    Known {
        id: Id::Openwebui,
        name: "Open WebUI",
        exes: &["open-webui.exe", "open webui.exe"],
        title: "Open WebUI",
        places: &[(Base::Local, r"Programs\open-webui\Open WebUI.exe"), (Base::Roaming, "open-webui")],
        folder: Some((&["open-webui"], "")),
        ports: &[8080, 3000],
        page: "https://docs.openwebui.com",
    },
];

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Program {
    pub id: Id,
    pub name: &'static str,
    pub installed: bool,
    pub running: bool,
    pub version: Option<String>,
    pub path: Option<String>,
    /// Ports where it answers now, and whether other devices can see them.
    pub ports: Vec<Port>,
    pub page: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Port {
    pub port: u16,
    pub open: bool,
}

/// A row of the list of installed programs of Windows.
#[derive(Clone, Debug, Default)]
struct Installed {
    title: String,
    version: Option<String>,
    folder: Option<String>,
}

fn installed() -> Vec<Installed> {
    const KEY: &str = r"Microsoft\Windows\CurrentVersion\Uninstall";
    let roots = [
        (Hive::Hkcu, format!(r"SOFTWARE\{KEY}")),
        (Hive::Hklm, format!(r"SOFTWARE\{KEY}")),
        (Hive::Hklm, format!(r"SOFTWARE\WOW6432Node\{KEY}")),
    ];
    let mut out = vec![];
    for (hive, root) in roots {
        for sub in reg::subkeys(hive, &root) {
            let key = format!(r"{root}\{sub}");
            let text = |name: &str| reg::read_str(hive, &key, name).filter(|v| !v.trim().is_empty());
            let Some(title) = text("DisplayName") else { continue };
            // Without the folder, the icon is usually the program itself: "C:\...\app.exe,0".
            let icon = || {
                let i = text("DisplayIcon")?;
                let i = i.trim_matches('"').split(',').next()?.trim_matches('"').to_string();
                Path::new(&i).parent().map(|p| p.to_string_lossy().into_owned())
            };
            let folder = text("InstallLocation").map(|f| f.trim_matches('"').to_string()).or_else(icon);
            out.push(Installed { title, version: text("DisplayVersion"), folder });
        }
    }
    out
}

fn base(b: Base) -> Option<PathBuf> {
    match b {
        Base::Local => folders::local(),
        Base::Roaming => folders::roaming(),
        Base::Profile => std::env::var_os("USERPROFILE").map(PathBuf::from),
        Base::Programs => folders::program_files(),
    }
}

/// Folders where people unpack programs: the profile, the usual ones inside it and the root of each drive.
fn loose_folders() -> Vec<PathBuf> {
    let mut out = vec![];
    if let Some(p) = base(Base::Profile) {
        out.extend(["", "Desktop", "Documents", "Downloads", "AI", "IA"].iter().map(|d| p.join(d)));
    }
    let fixed = crate::core::sys::storage::volumes().into_iter().filter(|v| v.kind == "fixed");
    for v in fixed {
        out.extend(["", "AI", "IA"].iter().map(|d| PathBuf::from(format!(r"{}\{d}", v.letter))));
    }
    out
}

/// Entries of the loose folders, read once for all the programs.
fn loose() -> Vec<PathBuf> {
    let read = |d: PathBuf| std::fs::read_dir(d).ok().into_iter().flatten().flatten().map(|e| e.path());
    loose_folders().into_iter().flat_map(read).collect()
}

fn unpacked(k: &Known, all: &[PathBuf]) -> Option<PathBuf> {
    let (starts, file) = k.folder?;
    let named = |p: &&PathBuf| {
        let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        starts.iter().any(|s| n.starts_with(s))
    };
    all.iter().filter(named).find_map(|p| {
        if p.is_file() {
            let exe = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
            return (exe && !file.is_empty()).then(|| p.clone());
        }
        let inside = p.join(file);
        (file.is_empty() || inside.is_file()).then_some(if file.is_empty() { p.clone() } else { inside })
    })
}

/// Copy of llama.cpp that winget installs, or the one in the PATH.
fn llama_elsewhere() -> Option<PathBuf> {
    let packages = folders::local()?.join(r"Microsoft\WinGet\Packages");
    let of_winget = std::fs::read_dir(packages).ok().into_iter().flatten().flatten().map(|e| e.path());
    let mut found = of_winget
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("ggml.llamacpp")))
        .map(|p| p.join(runtime::SERVER));
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut on_path = std::env::split_paths(&path).map(|p| p.join(runtime::SERVER)).filter(|p| p.is_absolute());
    found.find(|p| p.is_file()).or_else(|| on_path.find(|p| p.is_file()))
}

/// Does the process belong to the program?
fn owns(k: &Known, name: &str, path: &str) -> bool {
    let (n, p) = (name.to_lowercase(), path.to_lowercase());
    let by_name = k.exes.iter().any(|e| if e.ends_with(".exe") { n == *e } else { n.starts_with(e) });
    // Python and "chat.exe" say nothing; the folder does.
    let generic = n.starts_with("python") || n == "chat.exe";
    let by_folder = match k.id {
        Id::Gpt4all => p.contains("gpt4all"),
        _ => k.folder.is_some_and(|(starts, _)| starts.iter().any(|s| p.contains(&format!(r"\{s}")))),
    };
    by_name || (generic && by_folder)
}

/// The program that a process belongs to.
pub fn of_process(name: &str, path: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|k| owns(k, name, path))
}

pub fn list(ctx: &Ctx) -> Vec<Program> {
    let table = installed();
    let loose = loose();
    let listening = ip::listeners();
    // The path is only read for the names that need it.
    let processes: Vec<(u32, String, String)> = win::processes()
        .into_iter()
        .map(|p| {
            let n = p.name.to_lowercase();
            let known = KNOWN.iter().any(|k| owns(k, &p.name, ""));
            let path =
                if known || n.starts_with("python") || n == "chat.exe" { win::process_path(p.pid) } else { None };
            (p.pid, p.name, path.unwrap_or_default())
        })
        .collect();
    let ours = runtime::builds(&ctx.paths);
    let of = |k: &Known| {
        let mine: Vec<&(u32, String, String)> = processes.iter().filter(|(_, n, p)| owns(k, n, p)).collect();
        let row = table.iter().find(|i| i.title.to_lowercase().starts_with(&k.title.to_lowercase()));
        let place = k.places.iter().find_map(|(b, p)| base(*b).map(|x| x.join(p)).filter(|p| p.exists()));
        let folder = || row.and_then(|r| r.folder.clone()).map(PathBuf::from).filter(|p| p.is_dir());
        let built = || ours.first().filter(|_| k.id == Id::Llama).map(|b| b.exe(runtime::SERVER));
        let elsewhere = || if k.id == Id::Llama { llama_elsewhere() } else { None };
        let path = place
            .or_else(folder)
            .or_else(built)
            .or_else(elsewhere)
            .or_else(|| unpacked(k, &loose))
            .or_else(|| mine.iter().find(|p| !p.2.is_empty()).map(|p| PathBuf::from(&p.2)));
        let version = row.and_then(|r| r.version.clone()).or_else(|| {
            if let (Some(b), Some(p)) = (ours.first(), &path) {
                if p.starts_with(&b.dir) {
                    return Some(b.tag.clone());
                }
            }
            let exe = path.as_ref().filter(|p| p.is_file())?;
            win::file_info(&exe.to_string_lossy()).version
        });
        let ports = listening
            .iter()
            .filter(|l| mine.iter().any(|p| p.0 == l.pid))
            .map(|l| Port { port: l.port, open: l.open })
            .collect();
        Program {
            id: k.id,
            name: k.name,
            installed: path.is_some() || row.is_some(),
            running: !mine.is_empty(),
            version: version.filter(|v| !v.trim().is_empty()),
            path: path.map(|p| p.to_string_lossy().into_owned()),
            ports,
            page: k.page,
        }
    };
    KNOWN.iter().map(of).collect()
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Program>> {
    Ok(list(ctx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    fn known(id: Id) -> &'static Known {
        KNOWN.iter().find(|k| k.id == id).unwrap()
    }

    #[test]
    fn recognizes_processes_by_name_and_by_folder() {
        let of = |n: &str, p: &str| of_process(n, p).map(|k| k.id);
        assert_eq!(of("ollama app.exe", ""), Some(Id::Ollama));
        assert_eq!(of("LM Studio.exe", ""), Some(Id::Lmstudio));
        assert_eq!(of("koboldcpp_nocuda.exe", r"C:\Users\x\koboldcpp_nocuda.exe"), Some(Id::Koboldcpp));
        assert_eq!(of("python.exe", r"D:\ComfyUI_windows_portable\python_embeded\python.exe"), Some(Id::Comfyui));
        assert_eq!(of("python.exe", r"C:\AI\stable-diffusion-webui-forge\venv\Scripts\python.exe"), Some(Id::Webui));
        assert_eq!(of("chat.exe", r"C:\Users\x\gpt4all\bin\chat.exe"), Some(Id::Gpt4all));
        // The same names in other places belong to other programs.
        assert_eq!(of("chat.exe", r"C:\Program Files\Other\chat.exe"), None);
        assert_eq!(of("python.exe", r"C:\Python314\python.exe"), None);
        assert_eq!(of("january.exe", ""), None);
    }

    #[test]
    fn finds_programs_that_were_only_unpacked() {
        let dir = temp_dir("ai-programs");
        let comfy = dir.join("ComfyUI_windows_portable");
        std::fs::create_dir_all(&comfy).unwrap();
        std::fs::write(dir.join("koboldcpp-1.99.exe"), b"").unwrap();
        std::fs::write(dir.join("koboldcpp notes.txt"), b"").unwrap();
        std::fs::create_dir_all(dir.join("llama.cpp")).unwrap();
        let all: Vec<PathBuf> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();
        assert_eq!(unpacked(known(Id::Comfyui), &all), Some(comfy));
        assert_eq!(unpacked(known(Id::Koboldcpp), &all), Some(dir.join("koboldcpp-1.99.exe")));
        // The source code of llama.cpp isn't the program.
        assert_eq!(unpacked(known(Id::Llama), &all), None);
        std::fs::write(dir.join("llama.cpp").join("llama-server.exe"), b"").unwrap();
        assert_eq!(unpacked(known(Id::Llama), &all), Some(dir.join("llama.cpp").join("llama-server.exe")));
        assert_eq!(unpacked(known(Id::Ollama), &all), None);
    }

    #[test]
    fn lists_every_program_once() {
        let ctx = Ctx::new(crate::core::paths::Paths::at(temp_dir("ai-programs-list")));
        let l = list(&ctx);
        assert_eq!(l.len(), KNOWN.len());
        assert!(l.iter().all(|p| p.page.starts_with("https://")));
        assert!(l.iter().all(|p| p.installed || p.path.is_none()));
    }
}
