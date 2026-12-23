//! De onde vêm as entradas: chaves Run, pasta Inicializar, tarefas e aplicativos da Microsoft Store.

use crate::core::cmdline::{expand, program};
use crate::core::folders;
use crate::core::reg::{self, Hive, RegValue};
use crate::core::rollback::Change;
use crate::core::store;
use crate::core::sys::{shortcut, tasks};
use crate::core::win::{file_info, now_ms};
use std::path::{Path, PathBuf};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const APPS: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel";

/// Onde a entrada está registrada. Define como ligar e desligar.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Run {
        hive: Hive,
        wow: bool,
        name: String,
    },
    Folder {
        hive: Hive,
        file: String,
    },
    Task(String),
    /// Família do pacote e código da tarefa de inicialização.
    App {
        family: String,
        task: String,
    },
}

impl Place {
    pub fn id(&self) -> String {
        match self {
            Self::Run { hive, wow, name } => format!("run|{hive:?}|{wow}|{name}"),
            Self::Folder { hive, file } => format!("folder|{hive:?}|{file}"),
            Self::Task(p) => format!("task|{p}"),
            Self::App { family, task } => format!("app|{family}|{task}"),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Run { .. } => "run",
            Self::Folder { .. } => "folder",
            Self::Task(_) => "task",
            Self::App { .. } => "app",
        }
    }

    pub fn machine(&self) -> bool {
        matches!(self, Self::Run { hive: Hive::Hklm, .. } | Self::Folder { hive: Hive::Hklm, .. })
    }

    /// Tarefas criadas por instaladores costumam pertencer ao Administrador.
    pub fn needs_admin(&self) -> bool {
        self.machine() || matches!(self, Self::Task(_))
    }

    /// Valor do Registro que guarda ligado ou desligado.
    pub fn switch(&self) -> Option<(Hive, String, String)> {
        match self {
            Self::Run { hive, wow, name } => {
                Some((*hive, format!(r"{APPROVED}\{}", if *wow { "Run32" } else { "Run" }), name.clone()))
            }
            Self::Folder { hive, file } => Some((*hive, format!(r"{APPROVED}\StartupFolder"), file.clone())),
            Self::App { family, task } => {
                Some((Hive::Hkcu, format!(r"{APPS}\SystemAppData\{family}\{task}"), "State".into()))
            }
            Self::Task(_) => None,
        }
    }

    /// Alvo como aparece no histórico de alterações.
    pub fn target(&self) -> Option<String> {
        match (self, self.switch()) {
            (Self::Task(p), _) => Some(format!("Tarefa agendada {p}")),
            (_, Some((h, p, n))) => Some(format!(r"{}\{p}\{n}", if h == Hive::Hklm { "HKLM" } else { "HKCU" })),
            _ => None,
        }
    }

    /// Valor que liga ou desliga, no formato que o próprio Windows grava.
    pub fn value(&self, on: bool, now: Option<&RegValue>) -> RegValue {
        if matches!(self, Self::App { .. }) {
            // StartupTaskState: 1 = desativado pela pessoa, 2 = ativado.
            return RegValue::Dword(if on { 2 } else { 1 });
        }
        // O bit 0 marca "desativado"; os demais são do Windows e ficam como estão.
        let base = match now {
            Some(RegValue::Binary(b)) => b.first().copied().unwrap_or(2) & !1,
            _ => 2,
        };
        let mut b = vec![0u8; 12];
        b[0] = if on { base } else { base | 1 };
        if !on {
            // Data em que foi desativado, em FILETIME.
            b[4..].copy_from_slice(&((now_ms() + 11_644_473_600_000) * 10_000).to_le_bytes());
        }
        RegValue::Binary(b)
    }

    /// Estado antes de uma alteração já feita neste alvo.
    pub fn was_on(&self, old: &Change) -> Option<bool> {
        match (self, old) {
            (Self::App { .. }, Change::Registry { before, .. }) => before.as_ref()?.as_u32().map(app_on),
            (_, Change::Registry { before, .. }) => Some(approved(before.as_ref())),
            (_, Change::ScheduledTask { before, .. }) => Some(*before),
            _ => None,
        }
    }
}

/// Sem valor, a entrada está ligada. Com valor, vale o bit 0 do primeiro byte.
fn approved(v: Option<&RegValue>) -> bool {
    match v {
        Some(RegValue::Binary(b)) => b.first().is_none_or(|b| b & 1 == 0),
        _ => true,
    }
}

/// 2 = ativado, 4 = ativado por política.
fn app_on(state: u32) -> bool {
    matches!(state, 2 | 4)
}

pub struct Source {
    pub place: Place,
    pub name: String,
    pub publisher: Option<String>,
    pub command: String,
    pub path: Option<String>,
    pub missing: bool,
    pub enabled: bool,
}

pub fn all() -> Vec<Source> {
    let mut out = vec![];
    out.extend(run(Hive::Hkcu, RUN, false));
    out.extend(run(Hive::Hklm, RUN, false));
    out.extend(run(Hive::Hklm, RUN32, true));
    if let Some(d) = folders::roaming() {
        out.extend(folder(Hive::Hkcu, &d.join(r"Microsoft\Windows\Start Menu\Programs\Startup")));
    }
    if let Some(d) = folders::program_data() {
        out.extend(folder(Hive::Hklm, &d.join(r"Microsoft\Windows\Start Menu\Programs\Startup")));
    }
    out.extend(scheduled());
    out.extend(apps());
    out
}

fn on(place: &Place) -> bool {
    place.switch().is_none_or(|(h, p, n)| approved(reg::read(h, &p, &n).ok().flatten().as_ref()))
}

/// Nome e fabricante vêm do próprio programa; o nome da entrada é a reserva.
fn describe(place: Place, name: &str, command: String, exe: Option<PathBuf>, enabled: bool) -> Source {
    let path = exe.map(|p| p.to_string_lossy().into_owned());
    let info = path.as_deref().map(file_info).unwrap_or_default();
    // Estes só hospedam outro programa: a descrição deles não diz nada.
    let host = path.as_deref().is_some_and(is_host);
    let own = info.description.filter(|d| !host && d.len() > 2);
    Source {
        name: squirrel(&command).or(own).unwrap_or_else(|| name.to_string()),
        publisher: info.company.filter(|_| !host),
        // Um nome sem pasta é procurado pelo Windows no PATH; não dá para dizer que sumiu.
        missing: path.as_deref().is_some_and(|p| p.contains('\\') && !Path::new(p).exists()),
        place,
        command,
        path,
        enabled,
    }
}

/// Discord, Slack e outros iniciam por um "Update.exe" que recebe o nome do programa de verdade.
fn squirrel(command: &str) -> Option<String> {
    let (_, rest) = command.split_once("--processStart ")?;
    let rest = rest.trim_start();
    let exe = match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next()?,
        None => rest.split(' ').next()?,
    };
    let name = exe.rsplit('\\').next()?.trim_end_matches(".exe");
    (!name.is_empty()).then(|| name.to_string())
}

/// "NvProfileUpdaterOnLogon_{B2FE1952-...}" e "OneDrive Startup Task-S-1-5-21-..." perdem o código do final.
fn tidy(name: &str) -> &str {
    let end = [name.find('{'), name.find("S-1-5-")].into_iter().flatten().min().unwrap_or(name.len());
    let short = name[..end].trim_end_matches([' ', '-', '_']);
    if short.is_empty() {
        name
    } else {
        short
    }
}

fn is_host(path: &str) -> bool {
    let n = path.rsplit('\\').next().unwrap_or(path).to_lowercase();
    [
        "rundll32.exe",
        "cmd.exe",
        "powershell.exe",
        "pwsh.exe",
        "wscript.exe",
        "cscript.exe",
        "mshta.exe",
        "conhost.exe",
        "explorer.exe",
    ]
    .contains(&n.as_str())
}

fn run(hive: Hive, path: &str, wow: bool) -> Vec<Source> {
    reg::values(hive, path)
        .into_iter()
        .filter(|(n, _)| !n.is_empty())
        .filter_map(|(name, v)| {
            let command = expand(v.as_str()?).trim().to_string();
            if command.is_empty() {
                return None;
            }
            let place = Place::Run { hive, wow, name: name.clone() };
            let enabled = on(&place);
            Some(describe(place, &name, command.clone(), program(&command), enabled))
        })
        .collect()
}

fn folder(hive: Hive, dir: &Path) -> Vec<Source> {
    let files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && !p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("desktop.ini")))
        .collect();
    let is_link = |p: &Path| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
    let links = shortcut::resolve(files.iter().filter(|p| is_link(p)).cloned().collect());
    let mut links = links.into_iter();
    files
        .into_iter()
        .map(|f| {
            let file = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let stem = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let place = Place::Folder { hive, file };
            let enabled = on(&place);
            let link = if is_link(&f) { links.next().flatten() } else { None };
            let (command, exe) = match link {
                Some(l) => (format!("{} {}", l.target, l.args).trim().to_string(), Some(PathBuf::from(l.target))),
                None => (f.to_string_lossy().into_owned(), Some(f)),
            };
            // O nome do atalho é o que a pessoa vê no Menu Iniciar.
            Source { name: stem.clone(), ..describe(place, &stem, command, exe, enabled) }
        })
        .collect()
}

fn scheduled() -> Vec<Source> {
    tasks::list_user_tasks()
        .unwrap_or_default()
        .into_iter()
        .filter(|t| t.at_startup)
        .map(|t| {
            let command = expand(t.command.as_deref().unwrap_or_default());
            let s = describe(Place::Task(t.path), &t.name, command.clone(), program(&command), t.enabled);
            // O nome da tarefa separa as várias que apontam para o mesmo programa.
            Source {
                name: tidy(&t.name).to_string(),
                publisher: s.publisher.or(t.author.filter(|a| !a.starts_with('$'))),
                ..s
            }
        })
        .collect()
}

fn apps() -> Vec<Source> {
    let packages = reg::subkeys(Hive::Hkcu, &format!(r"{APPS}\Repository\Packages"));
    let mut out = vec![];
    for family in reg::subkeys(Hive::Hkcu, &format!(r"{APPS}\SystemAppData")) {
        let Some(full) = package(&packages, &family) else { continue };
        let key = format!(r"{APPS}\Repository\Packages\{full}");
        let text = |n: &str| reg::read_str(Hive::Hkcu, &key, n).and_then(|s| store::text(&full, &s));
        let root = reg::read_str(Hive::Hkcu, &key, "PackageRootFolder").map(PathBuf::from);
        for task in reg::subkeys(Hive::Hkcu, &format!(r"{APPS}\SystemAppData\{family}")) {
            let place = Place::App { family: family.clone(), task: task.clone() };
            let (h, p, n) = place.switch().unwrap();
            // Só as tarefas de inicialização têm `State`.
            let Some(state) = reg::read_u32(h, &p, &n) else { continue };
            // 0 é "nunca ligado pelo programa"; 3 e 4 são decididos pela empresa que administra o PC.
            if matches!(state, 3 | 4) {
                continue;
            }
            out.push(Source {
                name: root
                    .as_deref()
                    .and_then(|r| store::startup_name(&full, r, &task))
                    .or_else(|| text("DisplayName"))
                    .unwrap_or_else(|| store::from_identity(&family)),
                publisher: text("PublisherDisplayName"),
                command: "Aplicativo da Microsoft Store".into(),
                path: None,
                missing: false,
                enabled: app_on(state),
                place,
            });
        }
    }
    out
}

/// "Nome_hash" vira o pacote instalado "Nome_versão_arquitetura_recurso_hash".
fn package(installed: &[String], family: &str) -> Option<String> {
    let (name, id) = family.rsplit_once('_')?;
    let (start, end) = (format!("{name}_").to_lowercase(), format!("_{id}").to_lowercase());
    installed
        .iter()
        .filter(|p| {
            let p = p.to_lowercase();
            // Pacotes de idioma e de escala não são o aplicativo.
            p.starts_with(&start) && p.ends_with(&end) && !p.contains("_neutral_split.")
        })
        .max_by_key(|p| p.contains("_x64_"))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpreta_o_interruptor_do_windows() {
        let bin = |b: u8| Some(RegValue::Binary(vec![b, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        assert!(approved(None) && approved(bin(2).as_ref()) && approved(bin(6).as_ref()));
        assert!(!approved(bin(3).as_ref()) && !approved(bin(7).as_ref()));
        let p = Place::Run { hive: Hive::Hkcu, wow: false, name: "x".into() };
        let RegValue::Binary(off) = p.value(false, bin(6).as_ref()) else { panic!() };
        assert_eq!((off.len(), off[0]), (12, 7));
        assert!(off[4..].iter().any(|b| *b != 0));
        assert_eq!(p.value(true, bin(7).as_ref()), bin(6).unwrap());
        assert_eq!(p.value(true, None), bin(2).unwrap());
    }

    #[test]
    fn nomes_que_a_pessoa_reconhece() {
        let c = r#""C:\Users\a\AppData\Local\Discord\Update.exe" --processStart Discord.exe --process-start-args "--start-inactive""#;
        assert_eq!(squirrel(c).as_deref(), Some("Discord"));
        assert_eq!(
            squirrel(r#"C:\x\Update.exe --processStart "GitHub Desktop.exe""#).as_deref(),
            Some("GitHub Desktop")
        );
        assert_eq!(squirrel(r"C:\a.exe --minimized"), None);
        assert_eq!(tidy("NvProfileUpdaterOnLogon_{B2FE1952-0186-46C3-BAEC-A80AA35AC5B8}"), "NvProfileUpdaterOnLogon");
        assert_eq!(tidy("OneDrive Startup Task-S-1-5-21-1-2-3-1001"), "OneDrive Startup Task");
        assert_eq!((tidy("Steam"), tidy("{ABC}")), ("Steam", "{ABC}"));
    }

    #[test]
    fn aplicativos_da_loja() {
        let l = [
            "Microsoft.App_1.0_neutral_split.language-pt_8wekyb3d8bbwe".to_string(),
            "Microsoft.App_1.0_x64__8wekyb3d8bbwe".to_string(),
            "Microsoft.Application_1.0_x64__8wekyb3d8bbwe".to_string(),
        ];
        assert_eq!(package(&l, "Microsoft.App_8wekyb3d8bbwe").as_deref(), Some(l[1].as_str()));
        assert!(package(&l, "Outro_8wekyb3d8bbwe").is_none());
        let p = Place::App { family: "F_x".into(), task: "T".into() };
        assert_eq!(p.value(false, None), RegValue::Dword(1));
        assert!(app_on(2) && !app_on(1) && !app_on(0));
        assert!(!p.needs_admin() && Place::Task(r"\x".into()).needs_admin());
    }
}
