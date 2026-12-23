//! Mapa de disco: varredura paralela de uma unidade ou pasta e os blocos de cada nível para o treemap.

use crate::core::scan::{self, Big, Progress, Tree};
use crate::core::sys::storage::{self, Volume};
use crate::core::worker::{Status, Worker};
use crate::core::{ApiError, Ctx, Res};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// O resultado ocupa dezenas de MB: sai da memória depois deste tempo sem uso.
const KEEP: Duration = Duration::from_secs(600);
/// Blocos por nível. O resto vira um bloco "Outros".
const BLOCKS: usize = 60;
const INNER: usize = 14;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    root: String,
    files: u64,
    bytes: u64,
    /// Espaço usado da unidade, para o progresso. `None` ao medir uma pasta.
    used: Option<u64>,
    seconds: f64,
    done: bool,
    denied: u32,
    error: Option<String>,
}

struct Loaded {
    tree: Tree,
    used: Instant,
}

static JOB: LazyLock<Worker<Job>> = LazyLock::new(Worker::default);
static TREE: Mutex<Option<Loaded>> = Mutex::new(None);

pub fn volumes(_: &Arc<Ctx>, _: ()) -> Res<Vec<Volume>> {
    Ok(storage::volumes().into_iter().filter(|v| v.total > 0 && v.kind != "cdrom").collect())
}

#[derive(Deserialize)]
pub struct StartArgs {
    /// "C:\" ou uma pasta.
    root: String,
}

pub fn start(_: &Arc<Ctx>, a: StartArgs) -> Res<Status<Job>> {
    let root = PathBuf::from(a.root.trim().replace('/', r"\"));
    if !root.is_absolute() || !root.is_dir() {
        return Err(ApiError::invalid("Esta pasta não existe ou não está acessível."));
    }
    let drive = root.parent().is_none();
    let used = storage::volumes()
        .into_iter()
        .find(|v| drive && root.to_string_lossy().starts_with(v.letter.as_str()))
        .map(|v| v.total - v.free);
    let first = Job { root: root.to_string_lossy().into_owned(), used, ..Job::default() };
    JOB.start("mapa-de-disco", first, move |w| {
        *TREE.lock() = None;
        let began = Instant::now();
        let progress = Progress::default();
        // Metade dos núcleos: o gargalo é o disco, e o PC continua utilizável.
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(2, 8);
        let over = std::sync::atomic::AtomicBool::new(false);
        let r = std::thread::scope(|s| {
            s.spawn(|| {
                while !over.load(Ordering::Relaxed) {
                    w.update(|j| {
                        j.files = progress.files.load(Ordering::Relaxed);
                        j.bytes = progress.bytes.load(Ordering::Relaxed);
                        j.seconds = began.elapsed().as_secs_f64();
                    });
                    std::thread::sleep(Duration::from_millis(200));
                }
            });
            let r = scan::scan(&root, threads, &progress, w.cancel_flag());
            over.store(true, Ordering::Relaxed);
            r
        });
        match r {
            Ok(Some(tree)) => {
                w.update(|j| {
                    (j.files, j.bytes) = (tree.dirs[0].files as u64, tree.dirs[0].size);
                    (j.denied, j.done) = (tree.denied, true);
                    j.seconds = began.elapsed().as_secs_f64();
                });
                *TREE.lock() = Some(Loaded { tree, used: Instant::now() });
                expire();
            }
            Ok(None) => {}
            Err(e) => w.update(|j| j.error = Some(e.message)),
        }
    })?;
    Ok(JOB.status())
}

/// Solta o resultado quando ninguém o consulta há algum tempo.
fn expire() {
    static WATCH: Mutex<bool> = Mutex::new(false);
    let mut on = WATCH.lock();
    if *on {
        return;
    }
    *on = true;
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(30));
        // A mesma ordem de travas de `expire`, para as duas nunca se esperarem.
        let mut on = WATCH.lock();
        let mut t = TREE.lock();
        if t.as_ref().is_none_or(|l| l.used.elapsed() > KEEP) {
            *t = None;
            *on = false;
            return;
        }
    });
}

pub fn status(_: &Arc<Ctx>, _: ()) -> Res<Status<Job>> {
    let mut s = JOB.status();
    // Depois de solto, o mapa precisa ser refeito.
    s.data.done &= TREE.lock().is_some();
    Ok(s)
}

pub fn stop(_: &Arc<Ctx>, _: ()) -> Res<()> {
    JOB.stop();
    Ok(())
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Block {
    /// Pasta que pode ser aberta. `None` em "Arquivos aqui" e "Outros".
    id: Option<u32>,
    /// `dir`, `files` (arquivos soltos nesta pasta) ou `rest` (pastas pequenas somadas)
    kind: &'static str,
    name: String,
    size: u64,
    files: u64,
    /// Um segundo nível, só com nome e tamanho.
    inner: Vec<Inner>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Inner {
    id: Option<u32>,
    name: String,
    size: u64,
}

#[derive(Serialize)]
pub struct Crumb {
    id: u32,
    name: String,
}

#[derive(Serialize)]
pub struct View {
    id: u32,
    path: String,
    size: u64,
    files: u64,
    crumbs: Vec<Crumb>,
    blocks: Vec<Block>,
    /// Maiores arquivos dentro desta pasta, em qualquer nível.
    big: Vec<BigFile>,
}

#[derive(Serialize)]
pub struct BigFile {
    path: String,
    size: u64,
    modified: u64,
}

#[derive(Deserialize, Default)]
pub struct ViewArgs {
    #[serde(default)]
    dir: u32,
}

pub fn view(_: &Arc<Ctx>, a: Option<ViewArgs>) -> Res<View> {
    let mut g = TREE.lock();
    let l = g.as_mut().ok_or_else(|| ApiError::invalid("O mapa não está mais na memória. Analise de novo."))?;
    l.used = Instant::now();
    look(&l.tree, a.unwrap_or_default().dir)
}

fn look(t: &Tree, id: u32) -> Res<View> {
    let d = t.dirs.get(id as usize).ok_or_else(|| ApiError::invalid("Pasta desconhecida"))?;
    let mut up = vec![id];
    while *up.last().unwrap() != 0 {
        up.push(t.dirs[*up.last().unwrap() as usize].parent);
    }
    up.reverse();
    let root = t.root.to_string_lossy().trim_end_matches('\\').to_string();
    let mut path = root.clone();
    let mut crumbs = vec![Crumb { id: 0, name: root }];
    for i in up.into_iter().skip(1) {
        let name = t.dirs[i as usize].name.to_string();
        path = format!(r"{path}\{name}");
        crumbs.push(Crumb { id: i, name });
    }
    let prefix = format!("{path}\\").to_lowercase();
    let big = t.big.iter().filter(|b| b.path.to_lowercase().starts_with(&prefix)).take(20);
    Ok(View {
        blocks: blocks(t, id),
        size: d.size,
        files: d.files as u64,
        big: big
            .map(|Big { path, size, modified }| BigFile { path: path.clone(), size: *size, modified: *modified })
            .collect(),
        // "C:" sozinho seria a pasta atual da unidade.
        path: if path.ends_with(':') { format!("{path}\\") } else { path },
        id,
        crumbs,
    })
}

fn blocks(t: &Tree, id: u32) -> Vec<Block> {
    let me = &t.dirs[id as usize];
    // As pastas de um mesmo pai ficam lado a lado na lista.
    let kids = |of: u32| {
        let after = t.dirs.iter().enumerate().skip(of as usize + 1);
        after.skip_while(move |(_, d)| d.parent != of).take_while(move |(_, d)| d.parent == of)
    };
    let mut l: Vec<Block> = kids(id)
        .filter(|(_, d)| d.size > 0)
        .map(|(i, d)| Block {
            id: Some(i as u32),
            kind: "dir",
            name: d.name.to_string(),
            size: d.size,
            files: d.files as u64,
            inner: vec![],
        })
        .collect();
    let in_dirs: u64 = l.iter().map(|b| b.files).sum();
    l.sort_by_key(|b| std::cmp::Reverse(b.size));
    if l.len() > BLOCKS {
        let rest = l.split_off(BLOCKS);
        l.push(Block {
            id: None,
            kind: "rest",
            name: format!("Outras {} pastas", rest.len()),
            size: rest.iter().map(|b| b.size).sum(),
            files: rest.iter().map(|b| b.files).sum(),
            inner: vec![],
        });
    }
    if me.own > 0 {
        let files = (me.files as u64).saturating_sub(in_dirs);
        l.push(Block { id: None, kind: "files", name: "Arquivos aqui".into(), size: me.own, files, inner: vec![] });
    }
    // Só vale detalhar por dentro os blocos que ocupam área visível.
    for b in l.iter_mut().filter(|b| b.size * 25 >= me.size) {
        let Some(i) = b.id else { continue };
        let mut inner: Vec<Inner> = kids(i)
            .filter(|(_, d)| d.size * 100 >= b.size)
            .map(|(i, d)| Inner { id: Some(i as u32), name: d.name.to_string(), size: d.size })
            .collect();
        inner.sort_by_key(|b| std::cmp::Reverse(b.size));
        inner.truncate(INNER);
        let left = b.size - inner.iter().map(|i| i.size).sum::<u64>();
        if left > 0 && !inner.is_empty() {
            inner.push(Inner { id: None, name: String::new(), size: left });
        }
        b.inner = inner;
    }
    l.sort_by_key(|b| std::cmp::Reverse(b.size));
    l
}

pub fn shutdown() {
    JOB.stop_and_wait(Duration::from_secs(5));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn blocos_somam_o_tamanho_da_pasta() {
        let r = temp_dir("diskmap");
        std::fs::create_dir_all(r.join(r"jogos\a\dados")).unwrap();
        std::fs::create_dir_all(r.join("docs")).unwrap();
        std::fs::write(r.join(r"jogos\a\dados\x.pak"), vec![1u8; 200_000]).unwrap();
        std::fs::write(r.join(r"docs\y.txt"), vec![1u8; 9_000]).unwrap();
        std::fs::write(r.join("solto.bin"), vec![1u8; 30_000]).unwrap();
        for i in 0..BLOCKS + 5 {
            std::fs::create_dir_all(r.join(format!("p{i}"))).unwrap();
            std::fs::write(r.join(format!(r"p{i}\f")), b"1").unwrap();
        }
        let t = scan::scan(&r, 2, &Progress::default(), &AtomicBool::new(false)).unwrap().unwrap();
        let v = look(&t, 0).unwrap();
        assert_eq!(v.blocks.iter().map(|b| b.size).sum::<u64>(), v.size);
        assert_eq!(v.blocks.iter().map(|b| b.files).sum::<u64>(), v.files);
        assert_eq!((v.blocks[0].name.as_str(), v.blocks[0].inner[0].name.as_str()), ("jogos", "a"));
        assert!(v.blocks.iter().any(|b| b.kind == "files"));
        assert!(v.blocks.iter().any(|b| b.kind == "rest" && b.name.starts_with("Outras")));
        let inner = look(&t, v.blocks[0].id.unwrap()).unwrap();
        assert!(inner.path.ends_with(r"\jogos") && inner.crumbs.len() == 2);
        assert!(look(&t, 9999).is_err());
        std::fs::remove_dir_all(r).unwrap();
    }
}
