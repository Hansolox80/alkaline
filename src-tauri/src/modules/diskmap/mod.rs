//! Mapa de disco: varredura paralela de uma unidade ou pasta e os blocos de cada nível para o treemap.

use crate::core::scan::{self, Big, Dir, Progress, Tree};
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
/// Uma pasta com quase todo o conteúdo em uma única subpasta aparece junto com ela: "Users\\ana".
const CHAIN: f64 = 0.92;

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
    /// Só nos blocos grandes o bastante para mostrar mais um nível.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    inner: Vec<Inner>,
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

/// Subpastas diretas.
fn kids(t: &Tree, of: u32) -> impl Iterator<Item = (u32, &Dir)> {
    let d = &t.dirs[of as usize];
    (d.first..d.first + d.count).filter_map(|i| Some((i, t.dirs.get(i as usize)?)))
}

const BIN: &str = "$RECYCLE.BIN";

/// A Lixeira guarda tudo com nomes internos ("$RZ5B5T1"), que não dizem nada.
fn is_bin(t: &Tree, id: u32) -> bool {
    t.dirs[id as usize].name.eq_ignore_ascii_case(BIN)
}

/// Desce enquanto quase tudo estiver em uma única subpasta. Devolve a pasta final e o caminho até ela.
fn chain(t: &Tree, mut id: u32) -> (u32, String) {
    if is_bin(t, id) {
        return (id, "Lixeira".into());
    }
    let mut name = t.dirs[id as usize].name.to_string();
    let whole = t.dirs[id as usize].size as f64;
    while let Some((i, d)) = kids(t, id).max_by_key(|(_, d)| d.size).filter(|(_, d)| d.size as f64 >= whole * CHAIN) {
        name = format!(r"{name}\{}", d.name);
        id = i;
    }
    (id, name)
}

/// Os blocos dentro de um bloco. `total` é o tamanho da tela inteira, para só detalhar o que vai aparecer.
fn inside(t: &Tree, id: u32, size: u64, total: u64, depth: u8) -> Vec<Inner> {
    if is_bin(t, id) {
        return vec![];
    }
    let mut l: Vec<(u32, String, u64)> = kids(t, id)
        .filter(|(_, d)| d.size * 100 >= size && d.size * 1000 >= total)
        .map(|(i, d)| {
            let (end, name) = chain(t, i);
            (end, name, d.size)
        })
        .collect();
    l.sort_by_key(|b| std::cmp::Reverse(b.2));
    l.truncate(INNER);
    let left = size.saturating_sub(l.iter().map(|b| b.2).sum::<u64>());
    let mut out: Vec<Inner> = l
        .into_iter()
        .map(|(id, name, size)| {
            let inner = if depth > 0 && size * 25 >= total { inside(t, id, size, total, depth - 1) } else { vec![] };
            Inner { id: Some(id), name, size, inner }
        })
        .collect();
    if left > 0 && !out.is_empty() {
        let name = if t.dirs[id as usize].own * 2 > left { "Arquivos" } else { "Outros" };
        out.push(Inner { id: None, name: name.into(), size: left, inner: vec![] });
    }
    out
}

fn blocks(t: &Tree, id: u32) -> Vec<Block> {
    let me = &t.dirs[id as usize];
    let block = |id, kind, name, size, files| Block { id, kind, name, size, files, inner: vec![] };
    let mut l: Vec<Block> = kids(t, id)
        .filter(|(_, d)| d.size > 0)
        .map(|(i, d)| block(Some(i), "dir", d.name.to_string(), d.size, d.files as u64))
        .collect();
    let in_dirs: u64 = l.iter().map(|b| b.files).sum();
    l.sort_by_key(|b| std::cmp::Reverse(b.size));
    if l.len() > BLOCKS {
        let rest = l.split_off(BLOCKS);
        let (size, files) = rest.iter().fold((0, 0), |a, b| (a.0 + b.size, a.1 + b.files));
        l.push(block(None, "rest", format!("Outras {} pastas", rest.len()), size, files));
    }
    if me.own > 0 {
        l.push(block(None, "files", "Arquivos aqui".into(), me.own, (me.files as u64).saturating_sub(in_dirs)));
    }
    // Só vale detalhar por dentro os blocos que ocupam área visível.
    for b in l.iter_mut().filter(|b| b.size * 25 >= me.size) {
        let Some(i) = b.id else { continue };
        let (end, name) = chain(t, i);
        (b.id, b.name) = (Some(end), name);
        b.inner = inside(t, end, b.size, me.size, 1);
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
        // "jogos" só tem "a", que só tem "dados": os três viram um bloco.
        assert_eq!(v.blocks[0].name, r"jogos\a\dados");
        assert!(v.blocks[0].inner.is_empty());
        assert!(v.blocks.iter().any(|b| b.kind == "files"));
        assert!(v.blocks.iter().any(|b| b.kind == "rest" && b.name.starts_with("Outras")));
        let inner = look(&t, v.blocks[0].id.unwrap()).unwrap();
        assert!(inner.path.ends_with(r"\jogos\a\dados") && inner.crumbs.len() == 4);
        assert!(look(&t, 9999).is_err());
        let d = |name: &str, parent, size, first, count| Dir {
            name: name.into(),
            parent,
            size,
            own: 0,
            files: 1,
            first,
            count,
        };
        let t = Tree {
            root: r.clone(),
            dirs: vec![
                d("", 0, 100, 1, 2),
                d("a", 0, 60, 3, 2),
                d("b", 0, 40, 0, 0),
                d("c", 1, 35, 5, 2),
                d("e", 1, 25, 0, 0),
                d("f", 3, 20, 0, 0),
                d("g", 3, 15, 0, 0),
            ],
            big: vec![],
            denied: 0,
        };
        let b = &blocks(&t, 0)[0];
        // "a" tem duas pastas grandes; a maior delas mostra mais um nível.
        assert_eq!((b.name.as_str(), b.inner.len()), ("a", 2));
        assert_eq!(b.inner[0].inner.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["f", "g"]);
        std::fs::remove_dir_all(r).unwrap();
    }
}
