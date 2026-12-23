//! Exclusão de arquivos descartáveis (logs, caches, temporários), com a conta exata do que foi liberado.

use super::scan;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Freed {
    pub bytes: u64,
    pub files: u64,
    /// Arquivos em uso ou protegidos, mantidos no lugar.
    pub kept: u64,
    pub kept_bytes: u64,
}

impl Freed {
    pub fn add(&mut self, o: Freed) {
        self.bytes += o.bytes;
        self.files += o.files;
        self.kept += o.kept;
        self.kept_bytes += o.kept_bytes;
    }
}

/// Apaga o conteúdo de uma pasta e mantém a pasta. `keep` recebe cada item e pode preservá-lo; de uma pasta
/// preservada, sai só o conteúdo. Um instalador aberto pode ter acabado de criá-la.
///
/// Junções e links nunca são seguidos: nada fora de `dir` é tocado.
pub fn empty_dir(dir: &Path, keep: &dyn Fn(&scan::Entry) -> bool) -> Freed {
    fn go(dir: &Path, buf: &mut Vec<u64>, keep: &dyn Fn(&scan::Entry) -> bool, out: &mut Freed) -> bool {
        let mut items: Vec<scan::Entry> = vec![];
        let ok =
            scan::read_dir(&format!("{}\\", scan::long(dir).trim_end_matches('\\')), buf, |e| items.push(e)).is_ok();
        let mut empty = ok;
        for e in items {
            let p = dir.join(&e.name);
            if e.dir {
                let clear = go(&p, buf, keep, out);
                if clear && !keep(&e) {
                    empty &= std::fs::remove_dir(scan::long(&p)).is_ok();
                } else {
                    empty = false;
                }
            } else if keep(&e) {
                empty = false;
            } else {
                empty &= remove(&p, e.disk, out);
            }
        }
        empty
    }
    let mut out = Freed::default();
    if dir.parent().is_some() {
        go(dir, &mut vec![], keep, &mut out);
    }
    out
}

pub fn remove_files(files: &[PathBuf]) -> Freed {
    let mut out = Freed::default();
    for f in files {
        // Só arquivos comuns: um link simbólico apagaria a referência, não o espaço contado.
        if let Ok(m) = std::fs::symlink_metadata(f) {
            if m.is_file() {
                remove(f, m.len(), &mut out);
            }
        }
    }
    out
}

fn remove(p: &Path, bytes: u64, out: &mut Freed) -> bool {
    let long = scan::long(p);
    let mut ok = std::fs::remove_file(&long).is_ok();
    if !ok {
        // Somente leitura impede apagar, mas não quer dizer que o arquivo está em uso.
        if let Ok(m) = std::fs::metadata(&long) {
            let mut a = m.permissions();
            if a.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                a.set_readonly(false);
                ok = std::fs::set_permissions(&long, a).is_ok() && std::fs::remove_file(&long).is_ok();
            }
        }
    }
    if ok {
        out.bytes += bytes;
        out.files += 1;
    } else {
        out.kept += 1;
        out.kept_bytes += bytes;
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    #[test]
    fn esvazia_e_mantem_o_que_esta_em_uso() {
        let r = temp_dir("wipe");
        let d = r.join("cache");
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::write(d.join("a/b/x.bin"), vec![0u8; 9000]).unwrap();
        std::fs::write(d.join("novo.log"), b"1").unwrap();
        std::fs::write(d.join("em-uso.bin"), vec![0u8; 5000]).unwrap();
        std::fs::write(r.join("fora.txt"), b"fica").unwrap();
        // Sem compartilhamento de exclusão, como faz um programa que está usando o arquivo.
        use std::os::windows::fs::OpenOptionsExt;
        let lock = std::fs::OpenOptions::new().read(true).share_mode(1).open(d.join("em-uso.bin")).unwrap();
        let f = empty_dir(&d, &|e| e.name == "novo.log");
        assert_eq!((f.files, f.kept), (1, 1), "{f:?}");
        assert!(f.bytes >= 9000 && f.kept_bytes >= 5000);
        assert!(d.exists() && !d.join("a").exists() && d.join("novo.log").exists() && r.join("fora.txt").exists());
        drop(lock);
        let f = remove_files(&[d.join("em-uso.bin"), d.join("nada"), r.clone()]);
        assert_eq!((f.files, f.bytes, f.kept), (1, 5000, 0));
        std::fs::remove_dir_all(r).unwrap();
    }

    #[test]
    fn recusa_a_raiz_de_uma_unidade() {
        assert_eq!(empty_dir(Path::new(r"Q:\"), &|_| false), Freed::default());
    }
}
