//! Registro local de falhas internas. O executável não tem console: sem este arquivo, uma falha em segundo plano
//! passaria despercebida. Fica só neste PC.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const FILE: &str = "erros.log";
const MAX: u64 = 256 << 10;

pub fn install(root: &Path) {
    static ONCE: OnceLock<()> = OnceLock::new();
    let file = root.join(FILE);
    ONCE.get_or_init(|| {
        let default = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            default(info);
            let thread = std::thread::current();
            let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
            add(&file, &format!("[{}] {at}: {}", thread.name().unwrap_or("?"), text(info.payload())));
        }));
    });
}

fn text(p: &(dyn std::any::Any + Send)) -> &str {
    p.downcast_ref::<&str>().copied().or_else(|| p.downcast_ref::<String>().map(String::as_str)).unwrap_or("?")
}

fn add(file: &Path, line: &str) {
    let big = std::fs::metadata(file).is_ok_and(|m| m.len() > MAX);
    let mut o = std::fs::OpenOptions::new();
    if big {
        o.write(true).truncate(true);
    } else {
        o.create(true).append(true);
    }
    if let Ok(mut f) = o.open(file) {
        let _ = writeln!(f, "{} alkaline {} {line}", now(), env!("CARGO_PKG_VERSION"));
    }
}

/// Hora local, no formato em que a pessoa a reconhece.
fn now() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// O arquivo, se alguma falha já foi registrada.
pub fn existing(root: &Path) -> Option<PathBuf> {
    Some(root.join(FILE)).filter(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    #[test]
    fn registra_e_recomeca_quando_cresce_demais() {
        let d = temp_dir("erros");
        assert!(existing(&d).is_none());
        let f = d.join(FILE);
        add(&f, "[a] x.rs:1: primeira");
        add(&f, "[b] y.rs:2: segunda");
        let t = std::fs::read_to_string(&f).unwrap();
        assert_eq!(t.lines().count(), 2);
        assert!(t.starts_with("20") && t.contains("[a] x.rs:1: primeira"), "{t}");
        std::fs::write(&f, vec![b'x'; MAX as usize + 1]).unwrap();
        add(&f, "[c] z.rs:3: recomeço");
        assert_eq!(std::fs::read_to_string(existing(&d).unwrap()).unwrap().lines().count(), 1);
    }

    #[test]
    fn falha_em_outra_thread_vai_para_o_arquivo() {
        let d = temp_dir("erros-gancho");
        install(&d);
        let t = std::thread::Builder::new().name("exemplo".into()).spawn(|| panic!("de propósito")).unwrap();
        assert!(t.join().is_err());
        let t = std::fs::read_to_string(existing(&d).unwrap()).unwrap();
        let l = t.lines().find(|l| l.contains("[exemplo]")).unwrap_or_else(|| panic!("{t}"));
        assert!(l.contains("errlog.rs:") && l.ends_with(": de propósito"), "{l}");
    }

    #[test]
    fn mensagem_de_qualquer_tipo() {
        assert_eq!(text(&"fixa"), "fixa");
        assert_eq!(text(&"montada".to_string()), "montada");
        assert_eq!(text(&7), "?");
    }
}
