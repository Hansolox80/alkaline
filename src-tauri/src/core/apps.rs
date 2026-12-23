//! Programas em segundo plano: listar, fechar com segurança e reabrir.

use super::sys::protected::is_protected;
use super::win::{file_info, kill_process, process_path, shell_open};
use super::{elevation, folders, procs, store, Res};
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Programa aberto que pode ser fechado sem afetar o Windows.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct App {
    /// Nome do executável.
    pub exe: String,
    pub title: String,
    pub path: String,
    pub memory: u64,
    pub processes: u32,
    /// Tem janela aberta agora.
    pub window: bool,
}

/// Processos da sessão atual, sem os do Windows, os protegidos e os próprios do alkaline.
fn mine() -> Vec<procs::Proc> {
    let l = procs::list(false);
    let me = std::process::id();
    let session = l.iter().find(|p| p.pid == me).map(|p| p.session);
    l.into_iter().filter(|p| Some(p.session) == session && p.pid != me && !is_protected(&p.name)).collect()
}

/// Nome para mostrar. A lista se atualiza a cada poucos segundos, e o nome de um arquivo não muda.
fn title(path: &str, exe: &str) -> String {
    static KNOWN: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    let mut g = KNOWN.lock();
    let known = g.get_or_insert_with(HashMap::new);
    if let Some(t) = known.get(path) {
        return t.clone();
    }
    let t = store::name_of(path).or_else(|| file_info(path).description);
    let t = t.unwrap_or_else(|| exe.trim_end_matches(".exe").to_string());
    known.insert(path.to_string(), t.clone());
    t
}

/// Peças do Windows instaladas fora da pasta dele e ferramentas de linha de comando.
fn is_system(path: &str) -> bool {
    let p = path.to_lowercase();
    // Sem o GameInput e o serviço do Xbox, jogos deixam de receber os comandos do controle.
    let parts = [
        r"\windows defender\",
        r"\windowsapps\microsoftwindows.",
        r"\usr\bin\",
        r"\gameinput\",
        r"\microsoft gameinput\",
        r"\xboxservice\",
    ];
    parts.iter().any(|x| p.contains(x))
}

pub fn running() -> Vec<App> {
    let windows = visible_windows();
    let mut by: HashMap<String, App> = HashMap::new();
    let win = folders::windows().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
    for p in mine() {
        let a = by.entry(p.name.to_lowercase()).or_insert_with(|| App {
            exe: p.name.clone(),
            title: String::new(),
            path: String::new(),
            memory: 0,
            processes: 0,
            window: false,
        });
        a.memory += p.memory;
        a.processes += 1;
        a.window |= windows.contains_key(&p.pid);
        if a.path.is_empty() {
            a.path = process_path(p.pid).unwrap_or_default();
        }
    }
    let mut out: Vec<App> = by
        .into_values()
        // Sem caminho não dá para reabrir; dentro da pasta do Windows é parte do sistema.
        .filter(|a| !a.path.is_empty() && !a.path.to_lowercase().starts_with(&win) && !is_system(&a.path))
        .map(|a| App { title: title(&a.path, &a.exe), ..a })
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.memory));
    out
}

/// Janelas visíveis com título, por processo.
fn visible_windows() -> HashMap<u32, Vec<isize>> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let out = &mut *(l.0 as *mut HashMap<u32, Vec<isize>>);
        if IsWindowVisible(h).as_bool() && GetWindowTextLengthW(h) > 0 {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            out.entry(pid).or_default().push(h.0 as isize);
        }
        true.into()
    }
    let mut out = HashMap::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Closed {
    /// Caminhos dos programas que fecharam, para reabrir depois.
    pub closed: Vec<String>,
    /// Programas que continuaram abertos, provavelmente com algo a salvar.
    pub kept: Vec<String>,
}

/// Pede para cada programa fechar. Quem mantém uma janela aberta depois do pedido pode ter algo não salvo e fica.
pub fn close(names: &[String]) -> Closed {
    let wanted: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    let targets: Vec<procs::Proc> = mine().into_iter().filter(|p| wanted.contains(&p.name.to_lowercase())).collect();
    if targets.is_empty() {
        return Closed::default();
    }
    let paths: HashMap<String, String> =
        targets.iter().filter_map(|p| Some((p.name.to_lowercase(), process_path(p.pid)?))).collect();
    let windows = visible_windows();
    let mut asked = false;
    for h in targets.iter().filter_map(|p| windows.get(&p.pid)).flatten() {
        asked = true;
        unsafe {
            let _ = PostMessageW(Some(HWND(*h as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    let alive = || -> Vec<procs::Proc> {
        let now = procs::list(false);
        targets.iter().filter(|t| now.iter().any(|p| p.pid == t.pid && p.created == t.created)).cloned().collect()
    };
    let t = Instant::now();
    while asked && t.elapsed() < Duration::from_secs(4) && !alive().is_empty() {
        std::thread::sleep(Duration::from_millis(200));
    }
    let left = alive();
    let windows = visible_windows();
    let holding: Vec<String> =
        left.iter().filter(|p| windows.contains_key(&p.pid)).map(|p| p.name.to_lowercase()).collect();
    for p in left.iter().filter(|p| !holding.contains(&p.name.to_lowercase())) {
        let _ = kill_process(p.pid);
    }
    let left: Vec<String> = alive().iter().map(|p| p.name.to_lowercase()).collect();
    let mut out = Closed::default();
    let mut seen = vec![];
    for p in &targets {
        let k = p.name.to_lowercase();
        if seen.contains(&k) {
            continue;
        }
        if left.contains(&k) {
            out.kept.push(p.name.clone());
        } else if let Some(path) = paths.get(&k) {
            out.closed.push(path.clone());
        }
        seen.push(k);
    }
    out
}

/// Reabre os que ainda não voltaram sozinhos. Devolve os que não abriram.
pub fn reopen(paths: &[String]) -> Vec<String> {
    let now: Vec<String> = procs::list(false).into_iter().map(|p| p.name.to_lowercase()).collect();
    let mut failed = vec![];
    for p in paths {
        let name = p.rsplit('\\').next().unwrap_or(p);
        if !now.contains(&name.to_lowercase()) && open_as_user(p).is_err() {
            failed.push(name.to_string());
        }
    }
    failed
}

/// Quando o alkaline roda como Admin, o Explorer abre o programa com os direitos comuns da pessoa.
fn open_as_user(path: &str) -> Res<()> {
    if elevation::is_elevated() {
        std::process::Command::new("explorer.exe").raw_arg(format!("\"{path}\"")).spawn()?;
        return Ok(());
    }
    shell_open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partes_do_windows_ficam_de_fora() {
        assert!(is_system(r"C:\ProgramData\Microsoft\Windows Defender\Platform\4.18\x.exe"));
        assert!(is_system(r"C:\Program Files\WindowsApps\MicrosoftWindows.Client.WebExperience_1_x64__c\Widgets.exe"));
        assert!(is_system(r"C:\Program Files\XboxService\x64\XboxService.exe"));
        assert!(!is_system(r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1_x64__z\Spotify.exe"));
        assert_eq!(title(r"C:\nao\existe.exe", "existe.exe"), "existe");
    }

    #[test]
    fn fecha_so_o_que_foi_pedido() {
        // `ping` com muitas tentativas serve de programa sem janela. Um da pessoa, já aberto, seria fechado junto.
        if procs::list(false).iter().any(|p| p.name.eq_ignore_ascii_case("ping.exe")) {
            return eprintln!("há um ping aberto neste PC: teste pulado");
        }
        let mut p = std::process::Command::new("ping.exe").args(["-n", "60", "127.0.0.1"]).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(close(&["nao-existe.exe".into()]), Closed::default());
        // Protegidos nunca entram na lista.
        assert_eq!(close(&["explorer.exe".into(), "services.exe".into()]), Closed::default());
        let c = close(&["PING.EXE".into()]);
        assert_eq!((c.closed.len(), c.kept.len()), (1, 0), "{c:?}");
        assert!(c.closed[0].to_lowercase().ends_with("ping.exe"));
        assert!(p.wait().is_ok());
    }
}
