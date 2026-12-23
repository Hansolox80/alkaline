//! Limpador: mede caches de shaders, temporários e downloads antigos do Windows Update e apaga só após confirmação.

mod places;

use crate::core::sys::storage;
use crate::core::wipe::{self, Freed};
use crate::core::worker::{Status, Worker};
use crate::core::{scan, ApiError, Ctx, Res};
use places::{Place, Rule};
use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    id: &'static str,
    /// `shaders`, `temp` ou `update`
    group: &'static str,
    title: &'static str,
    detail: &'static str,
    paths: Vec<String>,
    bytes: u64,
    files: u64,
    /// Recentes demais para apagar com segurança; ficam no lugar.
    recent: u64,
    needs_admin: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    /// `scan` ou `clean`
    phase: &'static str,
    current: Option<&'static str>,
    /// Categorias encontradas neste PC, da maior para a menor.
    items: Vec<Item>,
    scanned: bool,
    /// Resultado da última limpeza.
    result: Option<Report>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    freed: Freed,
    items: Vec<Line>,
    /// Espaço livre na unidade do Windows, antes e depois.
    free_before: u64,
    free_after: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Line {
    title: &'static str,
    #[serde(flatten)]
    freed: Freed,
}

static JOB: LazyLock<Worker<Job>> = LazyLock::new(Worker::default);

pub fn status(_: &Arc<Ctx>, _: ()) -> Res<Status<Job>> {
    Ok(JOB.status())
}

/// Calcula o que dá para recuperar, sem apagar nada.
pub fn start(ctx: &Arc<Ctx>, _: ()) -> Res<Status<Job>> {
    let result = JOB.get().result;
    let elevated = ctx.elevated;
    JOB.start("limpador", Job { phase: "scan", result, ..Job::default() }, move |w| {
        measure(elevated, w);
    })?;
    Ok(JOB.status())
}

pub fn stop(_: &Arc<Ctx>, _: ()) -> Res<()> {
    JOB.stop();
    Ok(())
}

fn measure(elevated: bool, w: &Worker<Job>) {
    let mut items = vec![];
    for p in places::all() {
        if w.cancelled() {
            return;
        }
        w.update(|s| s.current = Some(p.title));
        let (mut bytes, mut files, mut recent) = (0, 0, 0);
        for f in &p.found {
            scan::walk(f, 32, &mut |_, e| {
                if e.dir {
                } else if p.rule.keeps(e) {
                    recent += 1;
                } else {
                    bytes += e.disk;
                    files += 1;
                }
            });
        }
        items.push(Item {
            id: p.id,
            group: p.group,
            title: p.title,
            detail: p.detail,
            paths: p.found.iter().map(|f| f.to_string_lossy().into_owned()).collect(),
            bytes,
            files,
            recent,
            needs_admin: p.admin && !elevated,
        });
    }
    items.sort_by_key(|i| std::cmp::Reverse(i.bytes));
    w.update(|s| {
        s.items = items;
        s.scanned = true;
        s.current = None;
    });
}

#[derive(Deserialize)]
pub struct CleanArgs {
    ids: Vec<String>,
}

/// Apaga o conteúdo das categorias escolhidas. Arquivos em uso ou recentes ficam.
pub fn clean(ctx: &Arc<Ctx>, a: CleanArgs) -> Res<Status<Job>> {
    let list: Vec<Place> = places::all().into_iter().filter(|p| a.ids.iter().any(|i| i == p.id)).collect();
    if list.is_empty() {
        return Err(ApiError::invalid("Escolha ao menos um item para limpar."));
    }
    if list.iter().any(|p| p.admin) {
        ctx.require_admin("Limpar os arquivos do Windows")?;
    }
    let elevated = ctx.elevated;
    let old = JOB.get();
    JOB.start("limpador", Job { phase: "clean", result: None, ..old }, move |w| {
        let mut r = Report { free_before: free(), ..Report::default() };
        for p in &list {
            if w.cancelled() {
                break;
            }
            w.update(|s| s.current = Some(p.title));
            let freed = empty(p, w.cancel_flag());
            r.freed.add(freed);
            r.items.push(Line { title: p.title, freed });
        }
        r.free_after = free();
        w.update(|s| s.result = Some(r));
        measure(elevated, w);
    })?;
    Ok(JOB.status())
}

fn empty(p: &Place, cancel: &AtomicBool) -> Freed {
    use std::sync::atomic::Ordering;
    let mut out = Freed::default();
    for f in &p.found {
        // Depois de cancelar, o resto conta como mantido pela regra e nada mais é apagado.
        out.add(wipe::empty_dir(f, &|e| cancel.load(Ordering::Relaxed) || p.rule.keeps(e)));
    }
    out
}

fn free() -> u64 {
    let win = crate::core::folders::windows();
    let letter = win.as_ref().and_then(|w| w.to_string_lossy().chars().next());
    storage::volumes().into_iter().find(|v| v.letter.chars().next() == letter).map_or(0, |v| v.free)
}

pub fn shutdown() {
    JOB.stop_and_wait(Duration::from_secs(5));
}

impl Rule {
    fn keeps(self, e: &scan::Entry) -> bool {
        match self {
            Rule::All => false,
            Rule::OlderThan(h) => e.modified.saturating_add(h * 3_600_000) > crate::core::win::now_ms(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    #[test]
    fn respeita_a_idade_minima() {
        use std::os::windows::fs::OpenOptionsExt;
        let r = temp_dir("cleaner");
        let d = r.join("Temp");
        let age = |p: &str| {
            // Pastas só abrem com FILE_FLAG_BACKUP_SEMANTICS.
            let f = std::fs::File::options().write(true).custom_flags(0x0200_0000).open(d.join(p)).unwrap();
            f.set_modified(std::time::SystemTime::now() - Duration::from_secs(48 * 3600)).unwrap();
        };
        std::fs::create_dir_all(d.join("instalador")).unwrap();
        std::fs::create_dir_all(d.join("recem-criada")).unwrap();
        std::fs::write(d.join(r"instalador\velho.tmp"), vec![1u8; 8192]).unwrap();
        std::fs::write(d.join("novo.tmp"), vec![1u8; 8192]).unwrap();
        age(r"instalador\velho.tmp");
        age("instalador");
        let p = Place {
            id: "t",
            group: "temp",
            title: "",
            detail: "",
            admin: false,
            rule: Rule::OlderThan(24),
            found: vec![d.clone()],
        };
        let f = empty(&p, &AtomicBool::new(true));
        assert_eq!(f.files, 0);
        let f = empty(&p, &AtomicBool::new(false));
        assert_eq!((f.files, f.kept), (1, 0), "{f:?}");
        assert!(d.join("novo.tmp").exists() && !d.join("instalador").exists());
        assert!(d.join("recem-criada").exists(), "um programa aberto pode estar prestes a usá-la");
        std::fs::remove_dir_all(r).unwrap();
    }
}
