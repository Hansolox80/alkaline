//! AI programs on this PC: where they are, which version, whether they are open and in which port they answer.

use super::apps::installed;
use super::sys::storage;
use super::{folders, ip, runtime, win, Ctx};
use parking_lot::Mutex;
use serde::Serialize;
use std::path::PathBuf;
use std::time::{Duration, Instant};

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
    Textgen,
    Anythingllm,
    Lemonade,
    Invokeai,
    Swarmui,
    Fooocus,
    Sdnext,
    Stabilitymatrix,
    Pinokio,
    Sillytavern,
    Msty,
}

impl Id {
    /// It opens language models and answers other programs by itself: nobody needs another engine next to it.
    pub fn answers(self) -> bool {
        use Id::*;
        matches!(self, Ollama | Lmstudio | Llama | Jan | Gpt4all | Koboldcpp | Textgen | Lemonade)
    }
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

pub static KNOWN: [Known; 20] = [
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
    Known {
        id: Id::Textgen,
        name: "TextGen (oobabooga)",
        exes: &["textgen.exe"],
        title: "TextGen",
        places: &[],
        folder: Some((&["text-generation-webui", "textgen"], "")),
        ports: &[7860, 5000],
        page: "https://github.com/oobabooga/textgen/releases",
    },
    Known {
        id: Id::Anythingllm,
        name: "AnythingLLM",
        exes: &["anythingllm.exe"],
        title: "AnythingLLM",
        places: &[(Base::Local, r"Programs\AnythingLLM\AnythingLLM.exe")],
        folder: None,
        ports: &[3001],
        page: "https://anythingllm.com/desktop",
    },
    Known {
        id: Id::Lemonade,
        name: "Lemonade",
        exes: &["lemonadeserver.exe", "lemonade-server.exe", "lemond.exe"],
        title: "Lemonade",
        places: &[(Base::Local, r"lemonade_server\bin\LemonadeServer.exe"), (Base::Local, r"lemonade_server")],
        folder: None,
        ports: &[13305, 8000],
        page: "https://lemonade-server.ai",
    },
    Known {
        id: Id::Invokeai,
        name: "InvokeAI",
        exes: &["invoke community edition.exe", "invokeai-web.exe"],
        title: "Invoke Community Edition",
        places: &[],
        folder: Some((&["invokeai"], "")),
        ports: &[9090],
        page: "https://github.com/invoke-ai/launcher/releases",
    },
    Known {
        id: Id::Swarmui,
        name: "SwarmUI",
        exes: &["swarmui.exe"],
        title: "SwarmUI",
        places: &[],
        folder: Some((&["swarmui", "stableswarmui"], "")),
        ports: &[7801],
        page: "https://github.com/mcmonkeyprojects/SwarmUI",
    },
    Known {
        id: Id::Fooocus,
        name: "Fooocus",
        exes: &[],
        title: "Fooocus",
        places: &[],
        folder: Some((&["fooocus"], "")),
        ports: &[7865],
        page: "https://github.com/lllyasviel/Fooocus/releases",
    },
    Known {
        id: Id::Sdnext,
        name: "SD.Next",
        exes: &[],
        title: "SD.Next",
        places: &[],
        folder: Some((&["sdnext", "sd.next"], "")),
        ports: &[7860],
        page: "https://github.com/vladmandic/sdnext",
    },
    Known {
        id: Id::Stabilitymatrix,
        name: "Stability Matrix",
        exes: &["stabilitymatrix.exe"],
        title: "Stability Matrix",
        places: &[],
        folder: Some((&["stabilitymatrix"], "StabilityMatrix.exe")),
        ports: &[],
        page: "https://github.com/LykosAI/StabilityMatrix/releases",
    },
    Known {
        id: Id::Pinokio,
        name: "Pinokio",
        exes: &["pinokio.exe"],
        title: "Pinokio",
        places: &[(Base::Local, r"Programs\Pinokio\Pinokio.exe")],
        folder: None,
        ports: &[],
        page: "https://pinokio.co",
    },
    Known {
        id: Id::Sillytavern,
        name: "SillyTavern",
        exes: &[],
        title: "SillyTavern",
        places: &[],
        folder: Some((&["sillytavern"], "")),
        ports: &[8000],
        page: "https://github.com/SillyTavern/SillyTavern",
    },
    Known {
        id: Id::Msty,
        name: "Msty",
        exes: &["msty.exe", "mstystudio.exe", "msty studio.exe"],
        title: "Msty",
        places: &[],
        folder: None,
        ports: &[],
        page: "https://msty.ai",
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

impl Program {
    pub fn has(&self, port: u16) -> bool {
        self.ports.iter().any(|p| p.port == port)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Port {
    pub port: u16,
    pub open: bool,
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
    let fixed = storage::volumes().into_iter().filter(|v| v.kind == "fixed");
    for v in fixed {
        out.extend(["", "AI", "IA"].iter().map(|d| PathBuf::from(format!(r"{}\{d}", v.letter))));
    }
    out
}

/// Stability Matrix and Pinokio install the others, each one in its own folder inside theirs.
fn with_launchers(folders: Vec<PathBuf>) -> Vec<PathBuf> {
    let inside = [r"StabilityMatrix\Data\Packages", r"StabilityMatrix\Packages", r"pinokio\api"];
    let theirs: Vec<PathBuf> = folders.iter().flat_map(|f| inside.iter().map(|i| f.join(i))).collect();
    folders.into_iter().chain(theirs).collect()
}

fn entries(folders: Vec<PathBuf>) -> Vec<PathBuf> {
    let read = |d: PathBuf| std::fs::read_dir(d).ok().into_iter().flatten().flatten().map(|e| e.path());
    folders.into_iter().flat_map(read).collect()
}

/// Entries of the loose folders, read once for all the programs.
fn loose() -> Vec<PathBuf> {
    let mut all = with_launchers(loose_folders());
    all.extend(base(Base::Roaming).map(|r| r.join(r"StabilityMatrix\Packages")));
    entries(all)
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

fn owns_name(k: &Known, name: &str) -> bool {
    let n = name.to_lowercase();
    k.exes.iter().any(|e| if e.ends_with(".exe") { n == *e } else { n.starts_with(e) })
}

/// Python and "chat.exe" say nothing; the folder does.
fn generic(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with("python") || n == "chat.exe"
}

/// Where in the path the folder of the program is. The closest to the process has the largest number.
fn inside(k: &Known, path: &str) -> Option<usize> {
    let p = path.to_lowercase();
    match k.id {
        Id::Gpt4all => p.find("gpt4all"),
        _ => k.folder?.0.iter().filter_map(|s| p.rfind(&format!(r"\{s}"))).max(),
    }
}

/// The program that a process belongs to.
pub fn of_process(name: &str, path: &str) -> Option<&'static Known> {
    let by_folder = || KNOWN.iter().filter_map(|k| Some((inside(k, path)?, k))).max_by_key(|x| x.0).map(|x| x.1);
    KNOWN.iter().find(|k| owns_name(k, name)).or_else(|| generic(name).then(by_folder)?)
}

pub fn list(ctx: &Ctx) -> Vec<Program> {
    let table = installed();
    let loose = loose();
    let listening = ip::listeners();
    // The path is only read for the names that need it.
    let processes: Vec<(u32, String, Id)> = win::processes()
        .into_iter()
        .filter(|p| generic(&p.name) || KNOWN.iter().any(|k| owns_name(k, &p.name)))
        .filter_map(|p| {
            let path = win::process_path(p.pid).unwrap_or_default();
            let id = of_process(&p.name, &path)?.id;
            Some((p.pid, path, id))
        })
        .collect();
    let ours = runtime::builds(&ctx.paths);
    let of = |k: &Known| {
        let mine: Vec<&(u32, String, Id)> = processes.iter().filter(|p| p.2 == k.id).collect();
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
            .or_else(|| mine.iter().find(|p| !p.1.is_empty()).map(|p| PathBuf::from(&p.1)));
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

/// Looking for the programs reads many folders and the whole list of Windows. They don't come and go in seconds.
const RECENT: Duration = Duration::from_secs(20);
static LAST: Mutex<Option<(Instant, Vec<Program>)>> = Mutex::new(None);

/// The list of a moment ago, for the screens that ask again and again.
pub fn recent(ctx: &Ctx) -> Vec<Program> {
    let mut last = LAST.lock();
    if let Some((at, all)) = &*last {
        if at.elapsed() < RECENT {
            return all.clone();
        }
    }
    let all = list(ctx);
    *last = Some((Instant::now(), all.clone()));
    all
}

/// Forgets the list: something was just opened or installed.
pub fn changed() {
    LAST.lock().take();
}

/// Names of the programs that already run language models here, llama.cpp left out.
pub fn engines(all: &[Program]) -> Vec<&'static str> {
    all.iter().filter(|p| p.installed && p.id.answers() && p.id != Id::Llama).map(|p| p.name).collect()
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
        // The programs of the community, most of them a folder with its own Python.
        assert_eq!(of("python.exe", r"C:\AI\text-generation-webui\installer_files\env\python.exe"), Some(Id::Textgen));
        assert_eq!(of("python.exe", r"D:\Fooocus_win64_2-5-0\python_embeded\python.exe"), Some(Id::Fooocus));
        assert_eq!(of("python.exe", r"D:\SM\Data\Packages\SD.Next\venv\Scripts\python.exe"), Some(Id::Sdnext));
        assert_eq!(of("invokeai-web.exe", r"C:\Users\x\invokeai\.venv\Scripts\invokeai-web.exe"), Some(Id::Invokeai));
        assert_eq!(of("SwarmUI.exe", ""), Some(Id::Swarmui));
        assert_eq!(of("AnythingLLM.exe", ""), Some(Id::Anythingllm));
        assert_eq!(of("LemonadeServer.exe", ""), Some(Id::Lemonade));
        assert_eq!(of("StabilityMatrix.exe", ""), Some(Id::Stabilitymatrix));
        // The closest folder is the one that counts, and not the launcher around it.
        assert_eq!(
            of("python.exe", r"D:\StabilityMatrix\Data\Packages\ComfyUI\venv\Scripts\python.exe"),
            Some(Id::Comfyui)
        );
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
    fn finds_what_stability_matrix_and_pinokio_installed() {
        let dir = temp_dir("ai-programs-launchers");
        for d in [r"StabilityMatrix\Data\Packages\ComfyUI", r"pinokio\api\fooocus.git"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let all = entries(with_launchers(vec![dir.clone()]));
        assert_eq!(unpacked(known(Id::Comfyui), &all), Some(dir.join(r"StabilityMatrix\Data\Packages\ComfyUI")));
        assert_eq!(unpacked(known(Id::Fooocus), &all), Some(dir.join(r"pinokio\api\fooocus.git")));
    }

    #[test]
    fn programs_that_answer_by_themselves_make_llama_cpp_optional() {
        let here = |id: Id| Program {
            id,
            name: known(id).name,
            installed: true,
            running: false,
            version: None,
            path: None,
            ports: vec![],
            page: "",
        };
        assert_eq!(engines(&[here(Id::Ollama), here(Id::Comfyui), here(Id::Lmstudio)]), ["Ollama", "LM Studio"]);
        // Only a window for other programs, or pictures: they can't answer a question on their own.
        assert!(engines(&[here(Id::Comfyui), here(Id::Openwebui), here(Id::Sillytavern)]).is_empty());
        // llama.cpp itself doesn't make llama.cpp unnecessary, and neither does something that isn't installed.
        assert!(engines(&[here(Id::Llama), Program { installed: false, ..here(Id::Ollama) }]).is_empty());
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
