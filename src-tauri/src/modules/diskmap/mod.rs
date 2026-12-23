//! Disk map: parallel scan of a drive or folder and the blocks of each level for the treemap.

use crate::core::scan::{self, Big, Dir, Progress, Tree};
use crate::core::sys::storage::{self, Volume};
use crate::core::worker::{Status, Worker};
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Key, Text};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// The result takes tens of MB: it leaves memory after this long without use.
const KEEP: Duration = Duration::from_secs(600);
/// Blocks per level. The rest becomes an "Other" block.
const BLOCKS: usize = 60;
const INNER: usize = 14;
/// A folder with almost all of its content in a single subfolder shows up together with it: "Users\\ana".
const CHAIN: f64 = 0.92;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    root: String,
    files: u64,
    bytes: u64,
    /// Used space of the drive, for the progress. `None` when measuring a folder.
    used: Option<u64>,
    seconds: f64,
    done: bool,
    denied: u32,
    error: Option<Text>,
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
    /// "C:\" or a folder.
    root: String,
}

pub fn start(_: &Arc<Ctx>, a: StartArgs) -> Res<Status<Job>> {
    let root = PathBuf::from(a.root.trim().replace('/', r"\"));
    if !root.is_absolute() || !root.is_dir() {
        return Err(ApiError::invalid(msg::diskmap_no_folder()));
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
        // Half of the cores: the bottleneck is the disk, and the PC stays usable.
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

/// Drops the result when nobody has asked for it for a while.
fn expire() {
    static WATCH: Mutex<bool> = Mutex::new(false);
    let mut on = WATCH.lock();
    if *on {
        return;
    }
    *on = true;
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(30));
        // The same lock order as in `expire`, so that the two never wait for each other.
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
    // Once dropped, the map has to be made again.
    s.data.done &= TREE.lock().is_some();
    Ok(s)
}

pub fn stop(_: &Arc<Ctx>, _: ()) -> Res<()> {
    JOB.stop();
    Ok(())
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Block {
    /// Folder that can be opened. `None` in "Files here" and "Other".
    id: Option<u32>,
    /// `dir`, `files` (loose files in this folder) or `rest` (small folders added up)
    kind: &'static str,
    name: Text,
    size: u64,
    files: u64,
    /// A second level, with just name and size.
    inner: Vec<Inner>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Inner {
    id: Option<u32>,
    name: Text,
    size: u64,
    /// Only in blocks large enough to show one more level.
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
    /// Largest files inside this folder, at any level.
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
    let l = g.as_mut().ok_or_else(|| ApiError::invalid(msg::diskmap_expired()))?;
    l.used = Instant::now();
    look(&l.tree, a.unwrap_or_default().dir)
}

fn look(t: &Tree, id: u32) -> Res<View> {
    let d = t.dirs.get(id as usize).ok_or_else(|| ApiError::invalid(msg::diskmap_unknown()))?;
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
        // "C:" alone would be the current folder of the drive.
        path: if path.ends_with(':') { format!("{path}\\") } else { path },
        id,
        crumbs,
    })
}

/// Direct subfolders.
fn kids(t: &Tree, of: u32) -> impl Iterator<Item = (u32, &Dir)> {
    let d = &t.dirs[of as usize];
    (d.first..d.first + d.count).filter_map(|i| Some((i, t.dirs.get(i as usize)?)))
}

const BIN: &str = "$RECYCLE.BIN";

/// The Recycle Bin keeps everything under internal names ("$RZ5B5T1"), which say nothing.
fn is_bin(t: &Tree, id: u32) -> bool {
    t.dirs[id as usize].name.eq_ignore_ascii_case(BIN)
}

/// Goes down while almost everything is in a single subfolder. Returns the final folder and the path to it.
fn chain(t: &Tree, mut id: u32) -> (u32, Text) {
    if is_bin(t, id) {
        return (id, msg::diskmap_bin());
    }
    let mut name = t.dirs[id as usize].name.to_string();
    let whole = t.dirs[id as usize].size as f64;
    while let Some((i, d)) = kids(t, id).max_by_key(|(_, d)| d.size).filter(|(_, d)| d.size as f64 >= whole * CHAIN) {
        name = format!(r"{name}\{}", d.name);
        id = i;
    }
    (id, name.into())
}

/// The blocks inside a block. `total` is the size of the whole screen, to detail only what will show up.
fn inside(t: &Tree, id: u32, size: u64, total: u64, depth: u8) -> Vec<Inner> {
    if is_bin(t, id) {
        return vec![];
    }
    let mut l: Vec<(u32, Text, u64)> = kids(t, id)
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
        let name = if t.dirs[id as usize].own * 2 > left { Key::diskmap_files } else { Key::diskmap_other };
        out.push(Inner { id: None, name: name.into(), size: left, inner: vec![] });
    }
    out
}

fn blocks(t: &Tree, id: u32) -> Vec<Block> {
    let me = &t.dirs[id as usize];
    let block = |id, kind, name, size, files| Block { id, kind, name, size, files, inner: vec![] };
    let mut l: Vec<Block> = kids(t, id)
        .filter(|(_, d)| d.size > 0)
        .map(|(i, d)| block(Some(i), "dir", Text::plain(&*d.name), d.size, d.files as u64))
        .collect();
    let in_dirs: u64 = l.iter().map(|b| b.files).sum();
    l.sort_by_key(|b| std::cmp::Reverse(b.size));
    if l.len() > BLOCKS {
        let rest = l.split_off(BLOCKS);
        let (size, files) = rest.iter().fold((0, 0), |a, b| (a.0 + b.size, a.1 + b.files));
        l.push(block(None, "rest", msg::diskmap_rest(rest.len()), size, files));
    }
    if me.own > 0 {
        l.push(block(None, "files", msg::diskmap_here(), me.own, (me.files as u64).saturating_sub(in_dirs)));
    }
    // Only the blocks that take up visible area are worth detailing inside.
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
    fn blocks_add_up_to_the_size_of_the_folder() {
        let r = temp_dir("diskmap");
        std::fs::create_dir_all(r.join(r"games\a\data")).unwrap();
        std::fs::create_dir_all(r.join("docs")).unwrap();
        std::fs::write(r.join(r"games\a\data\x.pak"), vec![1u8; 200_000]).unwrap();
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
        // "games" only has "a", which only has "data": the three become one block.
        assert_eq!(v.blocks[0].name, r"games\a\data");
        assert!(v.blocks[0].inner.is_empty());
        assert!(v.blocks.iter().any(|b| b.kind == "files"));
        assert!(v.blocks.iter().any(|b| b.kind == "rest" && b.name.starts_with("other folders")));
        let inner = look(&t, v.blocks[0].id.unwrap()).unwrap();
        assert!(inner.path.ends_with(r"\games\a\data") && inner.crumbs.len() == 4);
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
        // "a" has two large folders; the largest one shows one more level.
        assert_eq!((b.name.as_str(), b.inner.len()), ("a", 2));
        assert_eq!(b.inner[0].inner.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["f", "g"]);
        std::fs::remove_dir_all(r).unwrap();
    }
}
