//! What can be done with a model file: look inside, check that it's whole, move it to another drive and delete it.
//!
//! Only the files of the last scan can be moved or deleted. A move only removes the original after reading the copy back
//! from the drive, and a deletion goes to the Recycle Bin unless the person chooses otherwise.

use super::gguf::{self, Integrity};
use super::models::{self, Format, Item, Source};
use super::{ports, server, settings};
use crate::core::direct::{open_raw, read_at, Buf, PAGE};
use crate::core::signature::Sha256;
use crate::core::worker::{Status, Worker};
use crate::core::{dialogs, fmt, http, local, recycle, scan, win, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant, SystemTime};

const BLOCK: usize = 4 << 20;
/// Space left on the destination after a move.
const SPARE: u64 = 1 << 30;

static JOB: LazyLock<Worker<Task>> = LazyLock::new(Default::default);
/// Size, date and SHA-256 of each file.
type Hashes = HashMap<PathBuf, (u64, SystemTime, String)>;
/// Hashes already calculated, while the file stays the same.
static KNOWN: LazyLock<Mutex<Hashes>> = LazyLock::new(Default::default);

fn stamp(path: &Path) -> Option<(u64, SystemTime)> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()?))
}

pub fn known_sha(path: &Path) -> Option<String> {
    let (size, time) = stamp(path)?;
    let all = KNOWN.lock();
    all.get(path).filter(|k| (k.0, k.1) == (size, time)).map(|k| k.2.clone())
}

fn remember(path: &Path, sha: &str) {
    if let Some((size, time)) = stamp(path) {
        KNOWN.lock().insert(path.into(), (size, time, sha.into()));
    }
}

// ---------------------------------------------------------------- inspector

#[derive(Debug, Deserialize)]
pub struct OnePath {
    pub path: PathBuf,
}

#[derive(Clone, Debug, Serialize)]
pub struct Part {
    pub path: PathBuf,
    pub bytes: u64,
    pub integrity: Integrity,
}

#[derive(Clone, Debug, Serialize)]
pub struct Inspection {
    pub info: gguf::Info,
    pub parts: Vec<Part>,
}

/// Reads only the header, so it answers right away even for a 40 GB model.
pub fn inspect(_: &Arc<Ctx>, a: OnePath) -> Res<Inspection> {
    let all = gguf::open_all(&a.path)?;
    let info = gguf::info(&all).ok_or_else(|| ApiError::invalid(msg::gguf_not()))?;
    let files = gguf::parts(&a.path);
    let parts = files.into_iter().zip(&all).map(|(path, g)| Part { path, bytes: g.size, integrity: gguf::check(g) });
    Ok(Inspection { info, parts: parts.collect() })
}

/// Asks for a GGUF file from anywhere. `null` = the person gave up.
pub fn choose(_: &Arc<Ctx>, _: ()) -> Res<Option<PathBuf>> {
    dialogs::pick(dialogs::Pick::Open { label: Text::plain("GGUF"), pattern: "*.gguf".into() })
}

// ---------------------------------------------------------------- check and move

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Check,
    Move,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    #[default]
    Read,
    Copy,
    /// Reading the copy back from the drive.
    Verify,
}

#[derive(Clone, Debug, Serialize)]
pub struct Checked {
    pub path: PathBuf,
    pub bytes: u64,
    pub sha256: String,
    /// `null` when the format doesn't allow a check of the structure.
    pub integrity: Option<Integrity>,
    /// The hash in the name that Ollama or Hugging Face gave to the file.
    pub expected: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Task {
    pub action: Option<Action>,
    pub path: PathBuf,
    pub name: String,
    pub phase: Phase,
    pub done: u64,
    pub total: u64,
    pub seconds: f64,
    /// Results of a check, one for each part.
    pub checked: Vec<Checked>,
    /// Where the model went.
    pub to: Option<PathBuf>,
    pub error: Option<Text>,
    pub over: bool,
}

#[derive(Debug, Deserialize)]
pub struct Start {
    pub action: Action,
    pub path: PathBuf,
    /// Other models for the same check, such as the copies of this one.
    #[serde(default)]
    pub also: Vec<PathBuf>,
    pub to: Option<PathBuf>,
}

/// A model that isn't in the list was opened by hand: it can be checked, but not moved or deleted.
fn loose(path: &Path) -> Res<Item> {
    let files = gguf::parts(path);
    let bytes = files.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
    if bytes == 0 {
        return Err(ApiError::new(msg::win_file_gone()));
    }
    Ok(Item {
        name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        path: path.into(),
        files,
        source: Source::Custom,
        format: Format::Gguf,
        bytes,
        disk: bytes,
        cloud: win::only_in_cloud(path),
        modified: 0,
        head: None,
        problem: None,
        missing: 0,
        tags: vec![],
        links: vec![],
        repo: None,
        sha256: None,
    })
}

pub fn start(ctx: &Arc<Ctx>, a: Start) -> Res<Status<Task>> {
    let item = match (models::find(&a.path), a.action) {
        (Some(i), _) => i,
        (None, Action::Check) => loose(&a.path)?,
        (None, Action::Move) => return Err(ApiError::invalid(msg::ai_not_in_list())),
    };
    if item.cloud {
        return Err(ApiError::invalid(msg::gguf_in_cloud()));
    }
    let (target, also) = match a.action {
        Action::Check => (None, a.also.iter().map(|p| models::find(p).map_or_else(|| loose(p), Ok)).collect()),
        Action::Move => (Some(plan(&item, a.to.as_deref())?), Ok(vec![])),
    };
    let also: Vec<Item> = also?;
    let total = match target {
        // Every byte is read once for the copy and once more for the comparison.
        Some(_) => item.bytes * 2,
        None => item.bytes + also.iter().map(|i| i.bytes).sum::<u64>(),
    };
    let first = Task { action: Some(a.action), path: a.path, name: item.name.clone(), total, ..Default::default() };
    let ctx = ctx.clone();
    JOB.start("ai-files", first, move |w| {
        let began = Instant::now();
        let r = match target {
            None => check(std::iter::once(&item).chain(&also), w, began),
            Some(to) => relocate(&ctx, &item, &to, w, began),
        };
        w.update(|t| {
            t.seconds = began.elapsed().as_secs_f64();
            t.error = r.err().map(|e| e.message);
            t.over = !w.cancelled() || t.error.is_some();
        });
    })?;
    Ok(JOB.status())
}

pub fn status(_: &Arc<Ctx>, _: ()) -> Res<Status<Task>> {
    Ok(JOB.status())
}

pub fn stop(_: &Arc<Ctx>, _: ()) -> Res<Status<Task>> {
    JOB.stop();
    Ok(JOB.status())
}

pub fn shutdown() {
    JOB.stop_and_wait(Duration::from_secs(10));
}

fn tick(w: &Worker<Task>, began: Instant, phase: Phase, done: u64) {
    w.update(|t| (t.phase, t.done, t.seconds) = (phase, done, began.elapsed().as_secs_f64()));
}

fn check<'a>(items: impl Iterator<Item = &'a Item>, w: &'static Worker<Task>, began: Instant) -> Res<()> {
    let mut before = 0;
    for item in items {
        // The name that Ollama and Hugging Face give to a file is its hash. It says nothing about a model in parts.
        let named = item.files.len() == 1 && matches!(item.source, Source::Ollama | Source::Huggingface);
        let mut parts = vec![];
        for f in &item.files {
            // Straight from the drive: the copy in the RAM wouldn't tell if the file there is good.
            let Some(sha256) = hash_direct(f, |n| {
                tick(w, began, Phase::Read, before + n);
                !w.cancelled()
            })?
            else {
                return Ok(());
            };
            let bytes = std::fs::metadata(f)?.len();
            before += bytes;
            let integrity = match gguf::Gguf::open(f) {
                Ok(g) => Some(gguf::check(&g)),
                Err(gguf::Bad::NotGguf) if item.format != Format::Gguf => None,
                Err(e) => return Err(e.into()),
            };
            remember(f, &sha256);
            parts.push(sha256.clone());
            let expected = item.sha256.clone().filter(|_| named);
            w.update(|t| t.checked.push(Checked { path: f.clone(), bytes, sha256, integrity, expected }));
        }
        models::learned(&item.path, &parts.join("+"));
    }
    Ok(())
}

/// SHA-256 of what is really on the drive, in the order of the file. `None` = canceled.
fn hash_direct(path: &Path, mut on: impl FnMut(u64) -> bool) -> Res<Option<String>> {
    let size = std::fs::metadata(path)?.len();
    let h = open_raw(path, false, false)?;
    let mut hash = Sha256::new()?;
    let mut buf = Buf::new(BLOCK);
    let mut at = 0;
    while at < size {
        // The last read may ask for more than there is, but never for a broken piece of the drive.
        let want = ((size - at) as usize).min(BLOCK).next_multiple_of(PAGE);
        let n = read_at(&h, at, &mut buf.bytes_mut()[..want])?;
        if n == 0 {
            return Err(ApiError::new(msg::disk_not_read()));
        }
        hash.add(&buf.bytes()[..n])?;
        at += n as u64;
        if !on(at) {
            return Ok(None);
        }
    }
    hash.finish().map(Some)
}

/// Where each file goes, after making sure that the move can be done.
fn plan(item: &Item, to: Option<&Path>) -> Res<Vec<(PathBuf, PathBuf)>> {
    let to = to.filter(|t| t.is_absolute() && t.is_dir()).ok_or_else(|| ApiError::invalid(msg::ai_move_folder()))?;
    match item.source {
        Source::Ollama => return Err(ApiError::invalid(msg::ai_move_managed("Ollama", "OLLAMA_MODELS"))),
        Source::Huggingface => return Err(ApiError::invalid(msg::ai_move_managed("Hugging Face", "HF_HOME"))),
        _ => {}
    }
    if item.files.iter().any(|f| server::uses(f)) {
        return Err(ApiError::invalid(msg::ai_in_use()));
    }
    if !item.links.is_empty() {
        return Err(ApiError::invalid(msg::ai_move_linked()));
    }
    let name = |p: &Path| p.file_name().unwrap_or_default().to_os_string();
    // "model.gguf" needs its folder to be recognized later.
    let stem = item.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let folder = item.path.parent().map(name).filter(|_| item.name.ends_with(&format!("({stem})")));
    let to = folder.map_or_else(|| to.to_path_buf(), |f| to.join(f));
    let pairs: Vec<_> = item.files.iter().map(|f| (f.clone(), to.join(name(f)))).collect();
    if let Some((_, there)) = pairs.iter().find(|(_, t)| t.exists()) {
        return Err(ApiError::invalid(msg::ai_move_exists(name(there).to_string_lossy().into_owned())));
    }
    if !same_drive(&item.path, &to) {
        let free = win::free_space(&to).unwrap_or(0);
        if free < item.bytes + SPARE {
            let gb = |b: u64| fmt::num(b as f64 / (1u64 << 30) as f64, 1);
            return Err(ApiError::invalid(msg::ai_move_space(gb(item.bytes + SPARE), gb(free))));
        }
    }
    Ok(pairs)
}

fn same_drive(a: &Path, b: &Path) -> bool {
    let drive = |p: &Path| p.ancestors().find(|p| p.exists()).and_then(scan::identity).map(|i| i.0);
    drive(a).is_some() && drive(a) == drive(b)
}

/// Deletes the unfinished copies, whatever happens.
struct Pending(Vec<PathBuf>);

impl Drop for Pending {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn relocate(
    ctx: &Arc<Ctx>,
    item: &Item,
    pairs: &[(PathBuf, PathBuf)],
    w: &'static Worker<Task>,
    began: Instant,
) -> Res<()> {
    let folder = pairs[0].1.parent().map(Path::to_path_buf).unwrap_or_default();
    std::fs::create_dir_all(&folder)?;
    if same_drive(&item.path, &folder) {
        for (from, to) in pairs {
            std::fs::rename(from, to)?;
        }
    } else {
        let mut pending = Pending(vec![]);
        let mut before = 0;
        for (from, to) in pairs {
            let mut temp = to.clone().into_os_string();
            temp.push(".moving");
            let temp = PathBuf::from(temp);
            pending.0.push(temp.clone());
            let Some(hash) = copy(from, &temp, |n| {
                tick(w, began, Phase::Copy, before + n);
                !w.cancelled()
            })?
            else {
                return Ok(());
            };
            let size = std::fs::metadata(from)?.len();
            before += size;
            let back = hash_direct(&temp, |n| {
                tick(w, began, Phase::Verify, before + n);
                !w.cancelled()
            })?;
            before += size;
            match back {
                None => return Ok(()),
                Some(b) if b != hash => return Err(ApiError::new(msg::ai_move_differs())),
                Some(_) => {}
            }
        }
        for ((_, to), temp) in pairs.iter().zip(&pending.0) {
            std::fs::rename(temp, to)?;
        }
        pending.0.clear();
        for (from, _) in pairs {
            // The copy is good and in place. A program holding the original only leaves it there.
            std::fs::remove_file(from).map_err(|_| ApiError::new(msg::ai_move_left(from.display().to_string())))?;
        }
    }
    tidy(&item.path);
    let _ = settings::update(ctx, |s| {
        if !s.folders.iter().any(|f| folder.starts_with(f)) {
            s.folders.push(folder.clone());
        }
    });
    w.update(|t| (t.done, t.to) = (t.total, Some(pairs[0].1.clone())));
    models::forget(std::slice::from_ref(&item.path));
    let _ = models::start(ctx, ());
    Ok(())
}

/// Copies and returns the SHA-256 of what was read. `None` = canceled.
fn copy(from: &Path, to: &Path, mut on: impl FnMut(u64) -> bool) -> Res<Option<String>> {
    let mut input = File::open(from)?;
    let meta = input.metadata()?;
    let mut out = File::create(to)?;
    // Reserves the space first, in one piece when possible.
    out.set_len(meta.len())?;
    let (mut hash, mut buf, mut done) = (Sha256::new()?, vec![0u8; BLOCK], 0);
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.add(&buf[..n])?;
        out.write_all(&buf[..n])?;
        done += n as u64;
        if !on(done) {
            return Ok(None);
        }
    }
    if let Ok(t) = meta.modified() {
        let _ = out.set_modified(t);
    }
    out.sync_all()?;
    hash.finish().map(Some)
}

/// Removes the folders that became empty, up to two levels: "owner\repository" in LM Studio.
fn tidy(gone: &Path) {
    for d in gone.ancestors().skip(1).take(2) {
        // It only works for empty folders.
        if std::fs::remove_dir(d).is_err() {
            break;
        }
    }
}

// ---------------------------------------------------------------- delete

#[derive(Debug, Deserialize)]
pub struct Delete {
    pub paths: Vec<PathBuf>,
    /// Without going through the Recycle Bin.
    pub forever: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Failure {
    pub path: PathBuf,
    pub error: Text,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Deleted {
    pub paths: Vec<PathBuf>,
    pub bytes: u64,
    /// Larger than the Recycle Bin. They stay in place until the person chooses to delete them for good.
    pub too_big: Vec<PathBuf>,
    pub failed: Vec<Failure>,
}

enum End {
    Gone,
    TooBig,
}

pub fn delete(_: &Arc<Ctx>, a: Delete) -> Res<Deleted> {
    let (mut out, mut batch) = (Deleted::default(), recycle::Batch::default());
    for path in a.paths {
        let (files, links, bytes, tags) = match (models::find(&path), models::leftover(&path)) {
            (Some(i), _) => (i.files, i.links, i.bytes, i.tags),
            (_, Some(l)) => (l.files, vec![], l.bytes, vec![]),
            _ => {
                out.failed.push(Failure { path, error: msg::ai_not_in_list() });
                continue;
            }
        };
        if files.iter().any(|f| server::uses(f)) {
            out.failed.push(Failure { path, error: msg::ai_in_use() });
            continue;
        }
        let bin = (!a.forever).then_some(&mut batch);
        let r = if tags.is_empty() { remove(&files, bin) } else { ollama_remove(&tags) };
        match r {
            Ok(End::Gone) => {
                // The other names of the same content would keep the space taken.
                for l in links {
                    let _ = std::fs::remove_file(l);
                }
                tidy(&path);
                out.bytes += bytes;
                out.paths.push(path);
            }
            Ok(End::TooBig) => out.too_big.push(path),
            Err(e) => {
                if !path.exists() {
                    models::forget(std::slice::from_ref(&path));
                }
                out.failed.push(Failure { path, error: e.message });
            }
        }
    }
    models::forget(&out.paths);
    Ok(out)
}

/// `bin`: what this batch already sent to the Recycle Bin. `None` = delete for good.
fn remove(files: &[PathBuf], mut bin: Option<&mut recycle::Batch>) -> Res<End> {
    let forever = bin.is_none();
    // All or nothing: a model with only some of its parts is of no use.
    if bin.as_mut().is_some_and(|b| !b.add(files)) {
        return Ok(End::TooBig);
    }
    for f in files {
        // In the cache of Hugging Face, the name may be a shortcut to the content.
        let content = std::fs::canonicalize(f)?;
        let link = std::fs::symlink_metadata(f)?.file_type().is_symlink();
        if forever {
            std::fs::remove_file(&content)?;
        } else if !recycle::send(Path::new(content.to_string_lossy().trim_start_matches(r"\\?\")))? {
            return Ok(End::TooBig);
        }
        if link {
            let _ = std::fs::remove_file(f);
        }
    }
    Ok(End::Gone)
}

/// The files of Ollama are shared between models. Only Ollama knows which ones can go, so it does the work.
fn ollama_remove(tags: &[String]) -> Res<End> {
    let port = ports::ollama().ok_or_else(|| ApiError::new(msg::ai_open_ollama()))?;
    for t in tags {
        let body = serde_json::json!({ "model": t }).to_string();
        let call =
            local::Call { method: "DELETE", ..local::Call::post(port, "/api/delete", &body, Duration::from_secs(60)) };
        let answer = call.send()?;
        if answer.status != 200 && answer.status != 404 {
            return Err(ApiError::new(msg::local_refused(answer.status)));
        }
    }
    Ok(End::Gone)
}

// ---------------------------------------------------------------- official hash

#[derive(Debug, Deserialize)]
pub struct Official {
    pub path: PathBuf,
    /// "owner/name" on Hugging Face.
    pub repo: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Published {
    pub file: String,
    pub sha256: String,
    pub bytes: u64,
}

/// Asks Hugging Face for the hashes of a repository, only when the person clicks. Nothing about the local file is sent.
pub fn official(_: &Arc<Ctx>, a: Official) -> Res<Vec<Published>> {
    let repo = a.repo.trim().trim_matches('/');
    let repo = repo.strip_prefix("https://huggingface.co/").unwrap_or(repo);
    let ok = |p: &str| {
        !p.is_empty() && !p.starts_with('.') && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    if repo.split('/').count() != 2 || !repo.split('/').all(ok) {
        return Err(ApiError::invalid(msg::ai_bad_repo(repo)));
    }
    let url = format!("https://huggingface.co/api/models/{repo}/tree/main?recursive=true");
    let list: Value = serde_json::from_str(&http::fetch("GET", &url, "", b"")?)?;
    let name = a.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let size = std::fs::metadata(&a.path).map(|m| m.len()).unwrap_or(0);
    Ok(matching(&list, &name, size))
}

/// The file with the same name or, when it was renamed, the ones with the same size.
fn matching(list: &Value, name: &str, size: u64) -> Vec<Published> {
    let all: Vec<Published> = list
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|f| {
            Some(Published {
                file: f["path"].as_str()?.to_string(),
                sha256: f["lfs"]["oid"].as_str()?.to_lowercase(),
                bytes: f["size"].as_u64()?,
            })
        })
        .collect();
    let same = |p: &&Published| p.file.rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case(name));
    let by_name: Vec<Published> = all.iter().filter(same).cloned().collect();
    if by_name.is_empty() {
        all.into_iter().filter(|p| p.bytes == size).collect()
    } else {
        by_name
    }
}

#[cfg(test)]
mod tests {
    use super::super::models::{sample_store, Place, Why};
    use super::*;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::until;
    use crate::modules::ai::gguf::sample;

    /// The list of models belongs to the whole process.
    static ALONE: Mutex<()> = Mutex::new(());

    fn wait() -> Task {
        assert!(until(60, || !JOB.is_running()));
        JOB.get()
    }

    fn found(root: &Path, source: Source) -> Vec<Item> {
        let s = sample_store::scan(&[Place { source, root: root.into(), depth: 5 }]);
        sample_store::set(s.items.clone(), s.leftovers);
        s.items
    }

    #[test]
    fn checks_the_whole_content_and_remembers_the_hash() {
        let _one = ALONE.lock();
        let dir = temp_dir("ai-check");
        let ctx = Ctx::new(Paths::at(temp_dir("ai-check-data")));
        let (good, cut) = (dir.join("good.gguf"), dir.join("cut.gguf"));
        std::fs::write(&good, sample::small()).unwrap();
        let data = sample::small();
        std::fs::write(&cut, &data[..data.len() - 100]).unwrap();
        start(&ctx, Start { action: Action::Check, path: good.clone(), also: vec![], to: None }).unwrap();
        let t = wait();
        assert!(t.over && t.error.is_none(), "{t:?}");
        let sha = crate::core::signature::sha256(&sample::small()[..], |_| true).unwrap();
        assert_eq!((Some(t.checked[0].sha256.clone()), t.checked[0].integrity), (sha.clone(), Some(Integrity::Ok)));
        assert_eq!(known_sha(&good), sha);
        std::fs::write(&good, b"GGUF other").unwrap();
        assert_eq!(known_sha(&good), None);
        start(&ctx, Start { action: Action::Check, path: cut.clone(), also: vec![], to: None }).unwrap();
        assert!(matches!(wait().checked[0].integrity, Some(Integrity::Truncated { missing: 1.. })));
        let i = inspect(&ctx, OnePath { path: cut }).unwrap();
        assert!(matches!(i.parts[0].integrity, Integrity::Truncated { .. }) && i.info.arch == "llama");
        assert!(start(&ctx, Start { action: Action::Check, path: dir.join("missing.gguf"), also: vec![], to: None })
            .is_err());
    }

    #[test]
    fn reads_every_copy_before_calling_them_equal() {
        let _one = ALONE.lock();
        let dir = temp_dir("ai-compare");
        let ctx = Ctx::new(Paths::at(temp_dir("ai-compare-data")));
        // Two models of two parts each, with the same content.
        for folder in ["one", "two"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
            for part in 1..=2u8 {
                let name = format!("Big-{part:05}-of-00002.safetensors");
                std::fs::write(dir.join(folder).join(name), vec![part; 700_000]).unwrap();
            }
        }
        found(&dir, Source::Custom);
        let group = models::status(&ctx, ()).unwrap().data.groups.remove(0);
        assert!(!group.sure && group.paths.len() == 2, "{group:?}");
        let [first, second] = [group.paths[0].clone(), group.paths[1].clone()];
        start(&ctx, Start { action: Action::Check, path: first, also: vec![second], to: None }).unwrap();
        let t = wait();
        assert!(t.over && t.error.is_none() && t.done == t.total, "{t:?}");
        assert_eq!(t.checked.len(), 4);
        assert!(models::status(&ctx, ()).unwrap().data.groups[0].sure);
        // A new search still knows it, while the files are the same.
        found(&dir, Source::Custom);
        assert!(models::status(&ctx, ()).unwrap().data.groups[0].sure);
        // The hash of the parts together isn't the official hash of any of them.
        assert!(t.checked.iter().all(|c| c.expected.is_none()));
    }

    #[test]
    fn moves_only_what_was_found_and_leaves_nothing_behind() {
        let _one = ALONE.lock();
        let (from, to) = (temp_dir("ai-move"), temp_dir("ai-move-to"));
        let ctx = Ctx::new(Paths::at(temp_dir("ai-move-data")));
        let file = from.join(r"owner\Repo\model.gguf");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, sample::small()).unwrap();
        let go = |path: &Path, to: &Path| {
            start(&ctx, Start { action: Action::Move, path: path.into(), also: vec![], to: Some(to.into()) })
        };
        sample_store::set(vec![], vec![]);
        assert!(go(&file, &to).is_err(), "not in the list");
        let item = found(&from, Source::Lmstudio).remove(0);
        assert!(go(&item.path, Path::new("models")).is_err());
        go(&item.path, &to).unwrap();
        let t = wait();
        assert_eq!((t.error.is_none(), t.to), (true, Some(to.join(r"Repo\model.gguf"))));
        assert!(!file.exists() && !from.join("owner").exists());
        assert!(settings::read(&ctx).folders.contains(&to.join("Repo")));
        // These two manage their own files.
        let of = |source: Source| Item { source, ..item.clone() };
        assert!(plan(&of(Source::Ollama), Some(&to)).is_err() && plan(&of(Source::Huggingface), Some(&to)).is_err());
        models::stop(&ctx, ()).unwrap();
    }

    #[test]
    fn a_copy_between_drives_is_read_back() {
        let dir = temp_dir("ai-copy");
        let (a, b) = (dir.join("a.bin"), dir.join("b.bin"));
        let data: Vec<u8> = (0..3_000_001u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&a, &data).unwrap();
        let sha = copy(&a, &b, |_| true).unwrap();
        assert_eq!(sha, hash_direct(&b, |_| true).unwrap());
        assert_eq!(std::fs::read(&b).unwrap(), data);
        assert_eq!(copy(&a, &b, |_| false).unwrap(), None);
        let p = Pending(vec![b.clone()]);
        drop(p);
        assert!(!b.exists());
    }

    #[test]
    fn deletes_leftovers_and_nothing_else() {
        let _one = ALONE.lock();
        let dir = temp_dir("ai-delete");
        let ctx = Ctx::new(Paths::at(temp_dir("ai-delete-data")));
        let (cut, other) = (dir.join("x.gguf.part"), dir.join("photo.jpg"));
        std::fs::write(&cut, vec![1u8; 9000]).unwrap();
        std::fs::write(&other, b"x").unwrap();
        found(&dir, Source::Custom);
        assert_eq!(models::leftover(&cut).map(|l| l.why), Some(Why::Partial));
        let d = delete(&ctx, Delete { paths: vec![cut.clone(), other.clone()], forever: true }).unwrap();
        assert_eq!((d.paths, d.failed.len()), (vec![cut.clone()], 1));
        assert!(!cut.exists() && other.exists());
        assert!(models::leftover(&cut).is_none());
    }

    #[test]
    fn finds_the_official_hash() {
        let list = serde_json::json!([
            { "type": "file", "path": "README.md", "size": 10 },
            { "type": "file", "path": "Q4/x-Q4_K_M.gguf", "size": 100, "lfs": { "oid": "AB", "size": 100 } },
            { "type": "file", "path": "x-Q8_0.gguf", "size": 200, "lfs": { "oid": "cd", "size": 200 } }
        ]);
        let of = |name: &str, size: u64| matching(&list, name, size).into_iter().map(|p| p.sha256).collect::<Vec<_>>();
        assert_eq!(of("x-q4_k_m.gguf", 5), ["ab"]);
        assert_eq!(of("renamed.gguf", 200), ["cd"]);
        assert!(of("other.gguf", 5).is_empty());
        let ctx = Ctx::new(Paths::at(temp_dir("ai-official")));
        for bad in ["", "only-one", "a/b/c", "../x", "a/b?c", "http://x/y"] {
            assert!(official(&ctx, Official { path: "x".into(), repo: bad.into() }).is_err(), "{bad}");
        }
    }
}
