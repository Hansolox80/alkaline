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
use crate::i18n::{msg, Arg, Text};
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
/// End of the name of a copy that isn't ready.
pub const MOVING: &str = ".moving";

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
        part: false,
        links: vec![],
        repo: None,
        official: None,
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
            let expected = item.official.clone();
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

/// All or nothing: a part that another program holds sends the others back.
fn rename_all(pairs: &[(PathBuf, PathBuf)]) -> Res<()> {
    for (i, (from, to)) in pairs.iter().enumerate() {
        if let Err(e) = std::fs::rename(from, to) {
            for (from, to) in &pairs[..i] {
                let _ = std::fs::rename(to, from);
            }
            return Err(e.into());
        }
    }
    Ok(())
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
        rename_all(pairs)?;
    } else {
        let mut pending = Pending(vec![]);
        let mut before = 0;
        for (from, to) in pairs {
            let mut temp = to.clone().into_os_string();
            temp.push(MOVING);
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
        let ready: Vec<_> = pending.0.iter().cloned().zip(pairs.iter().map(|p| p.1.clone())).collect();
        rename_all(&ready)?;
        pending.0.clear();
        for (from, _) in pairs {
            // The copy is good and in place. A program holding the original only leaves it there.
            std::fs::remove_file(from).map_err(|_| ApiError::new(msg::ai_move_left(from.display().to_string())))?;
        }
    }
    tidy(ctx, &item.path);
    let _ = settings::update(ctx, |s| {
        if !s.folders.iter().any(|f| folder.starts_with(f)) {
            s.folders.push(folder.clone());
        }
        if s.server.model.as_ref() == Some(&item.path) {
            s.server.model = Some(pairs[0].1.clone());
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

/// Removes the folders that became empty, up to two levels: "owner\repository" in LM Studio. The one that the person or a
/// program chose for the models stays.
fn tidy(ctx: &Ctx, gone: &Path) {
    let roots = models::roots(ctx);
    for d in gone.ancestors().skip(1).take(2) {
        // It only works for empty folders.
        if roots.iter().any(|r| r.starts_with(d)) || std::fs::remove_dir(d).is_err() {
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
    /// Names of Ollama that the person saw before agreeing. No other name is deleted.
    #[serde(default)]
    pub names: Vec<String>,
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
    /// Names that Ollama deleted. Their file stays while another name uses it.
    pub names: Vec<String>,
    pub bytes: u64,
    /// Larger than the Recycle Bin. They stay in place until the person chooses to delete them for good.
    pub too_big: Vec<PathBuf>,
    pub failed: Vec<Failure>,
}

enum End {
    Gone,
    TooBig,
}

pub fn delete(ctx: &Arc<Ctx>, a: Delete) -> Res<Deleted> {
    delete_with(ctx, a, ports::ollama)
}

fn delete_with(ctx: &Arc<Ctx>, a: Delete, ollama: impl Fn() -> Option<u16>) -> Res<Deleted> {
    let (mut out, mut batch) = (Deleted::default(), recycle::Batch::default());
    for path in a.paths {
        let (item, left) = (models::find(&path), models::leftover(&path));
        let mut files = item.iter().flat_map(|i| &i.files).chain(left.iter().flat_map(|l| &l.files));
        if files.any(|f| server::uses(f)) {
            out.failed.push(Failure { path, error: msg::ai_in_use() });
            continue;
        }
        let (files, links, bytes) = match (item, left) {
            (Some(i), _) if !i.tags.is_empty() => {
                if let Err(e) = ollama_remove(&i, &a.names, &ollama, &mut out) {
                    out.failed.push(Failure { path, error: e.message });
                }
                continue;
            }
            (Some(i), _) => (i.files, i.links, i.bytes),
            (_, Some(l)) => (l.files, vec![], l.bytes),
            _ => {
                out.failed.push(Failure { path, error: msg::ai_not_in_list() });
                continue;
            }
        };
        match remove(&files, (!a.forever).then_some(&mut batch)) {
            Ok(End::Gone) => {
                // The other names of the same content would keep the space taken.
                for l in links {
                    let _ = std::fs::remove_file(l);
                }
                tidy(ctx, &path);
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
    let gone = |p: &PathBuf| out.paths.contains(p);
    if settings::read(ctx).server.model.as_ref().is_some_and(gone) {
        let _ = settings::update(ctx, |s| (s.server.model, s.server.gpu_layers, s.server.cpu_moe) = (None, None, None));
    }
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

/// Several models of Ollama may use the same file, and only Ollama knows which files can go. So what is deleted are the
/// names that the person agreed to, by Ollama itself.
fn ollama_remove(i: &Item, agreed: &[String], ollama: &impl Fn() -> Option<u16>, out: &mut Deleted) -> Res<()> {
    if i.part {
        return Err(ApiError::invalid(msg::ai_ollama_part(Arg::names(&i.tags))));
    }
    let names: Vec<&String> = i.tags.iter().filter(|t| agreed.contains(t)).collect();
    if names.is_empty() {
        return Err(ApiError::invalid(msg::ai_not_in_list()));
    }
    let port = ollama().ok_or_else(|| ApiError::new(msg::ai_open_ollama()))?;
    let mut r = Ok(());
    for t in &names {
        let body = serde_json::json!({ "model": t }).to_string();
        let call =
            local::Call { method: "DELETE", ..local::Call::post(port, "/api/delete", &body, Duration::from_secs(60)) };
        r = call.send().and_then(|a| match a.status {
            200 | 404 => Ok(()),
            s => Err(ApiError::new(msg::local_refused(s))),
        });
        if r.is_err() {
            break;
        }
    }
    // What counts is what is on the drive: Ollama answers "not found" when it looks at another folder.
    let left = models::tags(&i.path);
    let kept = names.iter().find(|n| left.contains(n)).map(|n| n.to_string());
    out.names.extend(names.into_iter().filter(|n| !left.contains(n)).cloned());
    if left.is_empty() && !i.path.exists() {
        // Another program may have its own name for the same content.
        out.bytes += if i.links.iter().any(|l| l.exists()) { 0 } else { i.bytes };
        out.paths.push(i.path.clone());
    }
    models::renamed(&i.path);
    r?;
    kept.map_or(Ok(()), |n| Err(ApiError::new(msg::ai_ollama_kept(n))))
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
    fn a_damaged_file_is_never_its_own_reference() {
        let _one = ALONE.lock();
        let ctx = Ctx::new(Paths::at(temp_dir("ai-damaged-data")));
        let o = FakeOllama::new("ai-damaged", true);
        let (weights, w) = o.blob(&sample::small());
        o.name("llama:8b", &[("model", &w)]);
        let mut data = sample::small();
        *data.last_mut().unwrap() ^= 0xFF;
        std::fs::write(&weights, data).unwrap();
        found(&o.root, Source::Ollama);
        for round in 0..2 {
            start(&ctx, Start { action: Action::Check, path: weights.clone(), also: vec![], to: None }).unwrap();
            let c = wait().checked.remove(0);
            assert_eq!(c.expected.as_ref(), Some(&w), "round {round}");
            assert_ne!(c.sha256, w);
        }
    }

    #[test]
    fn a_move_that_fails_in_the_middle_gives_everything_back() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = temp_dir("ai-move-back");
        let pairs: Vec<_> =
            (1..=3).map(|n| (dir.join(format!("{n}.gguf")), dir.join(format!("moved-{n}.gguf")))).collect();
        for (from, _) in &pairs {
            std::fs::write(from, b"x").unwrap();
        }
        // Another program holds the last part.
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&pairs[2].0).unwrap();
        assert!(rename_all(&pairs).is_err());
        assert!(pairs.iter().all(|(from, to)| from.exists() && !to.exists()));
        drop(held);
        rename_all(&pairs).unwrap();
        assert!(pairs.iter().all(|(from, to)| !from.exists() && to.exists()));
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
        let chosen = settings::Options { model: Some(file.clone()), gpu_layers: Some(20), ..Default::default() };
        settings::update(&ctx, |s| s.server = chosen).unwrap();
        go(&item.path, &to).unwrap();
        let t = wait();
        assert_eq!((t.error.is_none(), t.to), (true, Some(to.join(r"Repo\model.gguf"))));
        // The model of the server goes along, with its layers.
        let now = settings::read(&ctx).server;
        assert_eq!((now.model, now.gpu_layers), (Some(to.join(r"Repo\model.gguf")), Some(20)));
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
        let chosen = |f: &Path| settings::Options { model: Some(f.into()), gpu_layers: Some(9), ..Default::default() };
        settings::update(&ctx, |s| s.server = chosen(&other)).unwrap();
        let d = delete(&ctx, Delete { paths: vec![cut.clone(), other.clone()], forever: true, names: vec![] }).unwrap();
        assert_eq!((d.paths, d.failed.len()), (vec![cut.clone()], 1));
        assert!(!cut.exists() && other.exists());
        assert!(models::leftover(&cut).is_none());
        assert_eq!(settings::read(&ctx).server, chosen(&other), "it's still there");
        // A model that left the drive is no longer the one of the server.
        let model = dir.join("x.gguf");
        std::fs::write(&model, sample::small()).unwrap();
        found(&dir, Source::Custom);
        settings::update(&ctx, |s| s.server = chosen(&model)).unwrap();
        delete(&ctx, Delete { paths: vec![model], forever: true, names: vec![] }).unwrap();
        let now = settings::read(&ctx).server;
        assert_eq!((now.model, now.gpu_layers), (None, None));
        // A leftover that the server has open, by "Another file".
        let kept = dir.join("y.gguf.part");
        std::fs::write(&kept, sample::small()).unwrap();
        found(&dir, Source::Custom);
        let _server = server::sample::alone();
        server::sample::has_open(&kept);
        let d = delete(&ctx, Delete { paths: vec![kept.clone()], forever: true, names: vec![] }).unwrap();
        assert_eq!((d.paths.len(), d.failed.len(), kept.exists()), (0, 1, true));
    }

    #[test]
    fn a_folder_that_the_person_chose_stays_even_empty() {
        let _one = ALONE.lock();
        let dir = temp_dir("ai-tidy");
        let ctx = Ctx::new(Paths::at(temp_dir("ai-tidy-data")));
        settings::update(&ctx, |s| s.folders = vec![dir.clone()]).unwrap();
        let files = [dir.join(r"someone\Tiny-GGUF\b.gguf"), dir.join("a.gguf")];
        for f in &files {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, sample::small()).unwrap();
        }
        found(&dir, Source::Custom);
        let d = delete(&ctx, Delete { paths: files.to_vec(), forever: true, names: vec![] }).unwrap();
        assert_eq!((d.paths.len(), d.failed.len()), (2, 0));
        assert!(dir.is_dir() && std::fs::read_dir(&dir).unwrap().next().is_none(), "only what was inside goes");
    }

    /// A folder of Ollama and a stand-in for its server, which deletes names and the files that nobody else uses.
    struct FakeOllama {
        root: PathBuf,
        port: u16,
        asked: Arc<Mutex<Vec<String>>>,
    }

    impl FakeOllama {
        fn blob(&self, data: &[u8]) -> (PathBuf, String) {
            let h = crate::core::signature::sha256(data, |_| true).unwrap().unwrap();
            let p = self.root.join("blobs").join(format!("sha256-{h}"));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, data).unwrap();
            (p, h)
        }

        /// `layers`: kind and hash of each file. `name`: "model:tag" of the public library.
        fn name(&self, name: &str, layers: &[(&str, &str)]) {
            let (model, tag) = name.split_once(':').unwrap();
            let layers: Vec<Value> = layers
                .iter()
                .map(|(kind, h)| {
                    serde_json::json!({
                        "mediaType": format!("application/vnd.ollama.image.{kind}"), "digest": format!("sha256:{h}"),
                    })
                })
                .collect();
            let p = self.root.join(r"manifests\registry.ollama.ai\library").join(model).join(tag);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, serde_json::json!({ "layers": layers }).to_string()).unwrap();
        }

        /// `works` = the server looks at this same folder.
        fn new(tag: &str, works: bool) -> Self {
            use std::net::TcpListener;
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            let (root, asked) = (temp_dir(tag), Arc::new(Mutex::new(vec![])));
            let (home, log) = (root.clone(), asked.clone());
            std::thread::spawn(move || {
                for s in l.incoming() {
                    let Ok(mut s) = s else { break };
                    let (mut buf, mut n) = ([0u8; 4096], 0);
                    let name = loop {
                        let Ok(got @ 1..) = s.read(&mut buf[n..]) else { break None };
                        n += got;
                        let text = String::from_utf8_lossy(&buf[..n]).into_owned();
                        let body = text.split_once("\r\n\r\n").map(|x| x.1.to_string()).unwrap_or_default();
                        if let Ok(v) = serde_json::from_str::<Value>(&body) {
                            break v["model"].as_str().map(str::to_string);
                        }
                    };
                    let Some(name) = name else { continue };
                    log.lock().push(name.clone());
                    let there = works && Self::forget(&home, &name);
                    let status = if there { "200 OK" } else { "404 Not Found" };
                    let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
            });
            Self { root, port, asked }
        }

        fn forget(root: &Path, name: &str) -> bool {
            let all = root.join(r"manifests\registry.ollama.ai\library");
            let there = std::fs::remove_file(all.join(name.replace(':', "\\"))).is_ok();
            let mut left = String::new();
            scan::walk(&all, 2, &mut |p, e| {
                if !e.dir {
                    left += &std::fs::read_to_string(p).unwrap();
                }
            });
            for f in std::fs::read_dir(root.join("blobs")).unwrap().flatten() {
                let hash = f.file_name().to_string_lossy().replace("sha256-", "");
                if !left.contains(&hash) {
                    std::fs::remove_file(f.path()).unwrap();
                }
            }
            there
        }

        fn delete(&self, path: &Path, names: &[&str]) -> Deleted {
            let ctx = Ctx::new(Paths::at(temp_dir("ai-ollama-delete-data")));
            let names = names.iter().map(|n| n.to_string()).collect();
            delete_with(&ctx, Delete { paths: vec![path.into()], forever: false, names }, || Some(self.port)).unwrap()
        }
    }

    #[test]
    fn ollama_deletes_only_the_names_that_the_person_saw() {
        let _one = ALONE.lock();
        let o = FakeOllama::new("ai-ollama-delete", true);
        let (weights, w) = o.blob(&sample::small());
        let (sight, s) = o.blob(&[7; 5000]);
        o.name("llama:8b", &[("model", &w), ("projector", &s)]);
        o.name("teacher:latest", &[("model", &w), ("projector", &s)]);
        o.name("writer:latest", &[("model", &w)]);
        found(&o.root, Source::Ollama);

        // The part that sees belongs to two models: deleting it would take both.
        let part = models::find(&sight).unwrap();
        assert!(part.part && part.tags.len() == 2, "{part:?}");
        let d = o.delete(&sight, &["llama:8b", "teacher:latest"]);
        assert!(d.names.is_empty() && d.failed.len() == 1 && o.asked.lock().is_empty(), "{d:?}");

        // Without a name nothing goes, and a name that the person didn't see stays.
        assert_eq!(o.delete(&weights, &[]).failed.len(), 1);
        assert!(o.asked.lock().is_empty());
        let d = o.delete(&weights, &["teacher:latest", "somebody:else"]);
        assert_eq!((d.names, d.paths.len(), d.bytes), (vec!["teacher:latest".to_string()], 0, 0));
        assert_eq!(*o.asked.lock(), ["teacher:latest"]);
        let left = models::find(&weights).unwrap();
        assert_eq!((left.tags, weights.exists()), (vec!["llama:8b".to_string(), "writer:latest".into()], true));
        assert_eq!(models::find(&sight).unwrap().tags, ["llama:8b"]);

        // The last names take the file, and the part that sees goes with its model.
        let d = o.delete(&weights, &["llama:8b", "writer:latest"]);
        assert_eq!((d.names.len(), d.paths, d.bytes > 0), (2, vec![weights.clone()], true));
        assert!(!weights.exists() && models::find(&weights).is_none() && models::find(&sight).is_none());
    }

    #[test]
    fn a_name_that_ollama_kept_is_not_called_deleted() {
        let _one = ALONE.lock();
        // Its folder was changed and it wasn't restarted: it doesn't know this name.
        let o = FakeOllama::new("ai-ollama-other", false);
        let (weights, w) = o.blob(&sample::small());
        o.name("llama:8b", &[("model", &w)]);
        found(&o.root, Source::Ollama);
        let d = o.delete(&weights, &["llama:8b"]);
        assert_eq!((d.names.len(), d.paths.len(), d.failed.len()), (0, 0, 1), "{d:?}");
        assert!(models::find(&weights).is_some());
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
