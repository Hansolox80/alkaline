//! Models on this PC, wherever each program keeps them: what they are, how much space they take, which ones are repeated
//! and what was left of interrupted downloads. Here everything is only read; `files` moves and deletes.

use super::gguf::{self, Role};
use super::programs::{self, Id};
use super::{env, files, settings};
use crate::core::scan::{self, Entry};
use crate::core::signature::Sha256;
use crate::core::sys::storage;
use crate::core::worker::{Status, Worker};
use crate::core::{folders, win, Ctx, Res};
use crate::i18n::Text;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

/// Folders below each place. Hugging Face uses the most: repository, snapshots, revision and the folders of the files.
const DEPTH: usize = 8;
/// A loose piece newer than this may belong to a download that is still going on. Ollama waits the same time (1 hour).
const RECENT: u64 = 3_600_000;
const MB: u64 = 1 << 20;

static JOB: LazyLock<Worker<Scan>> = LazyLock::new(Default::default);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Ollama,
    Lmstudio,
    Huggingface,
    Jan,
    Gpt4all,
    Llama,
    Comfyui,
    Webui,
    Textgen,
    Invokeai,
    Swarmui,
    Fooocus,
    Sdnext,
    Stabilitymatrix,
    Downloads,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Gguf,
    Safetensors,
    Onnx,
}

impl Format {
    fn of(name: &str) -> Option<Self> {
        let n = name.to_lowercase();
        Some(match n.rsplit_once('.')?.1 {
            "gguf" => Self::Gguf,
            "safetensors" => Self::Safetensors,
            "onnx" => Self::Onnx,
            _ => return None,
        })
    }
}

/// What the header of a GGUF file says.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Head {
    pub arch: String,
    pub quant: Option<String>,
    pub params: f64,
    pub layers: u32,
    pub context: u32,
    pub experts: u32,
    pub role: Role,
    /// It brings the rules of the conversation.
    pub template: bool,
}

impl From<&gguf::Info> for Head {
    fn from(i: &gguf::Info) -> Self {
        Self {
            arch: i.arch.clone(),
            quant: i.quant.clone(),
            params: i.model.params,
            layers: i.model.layers,
            context: i.model.context,
            experts: i.model.experts,
            role: i.role,
            template: i.chat_template.is_some(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// The first file. It identifies the model in the other commands.
    pub path: PathBuf,
    /// All the files, when the model was divided.
    pub files: Vec<PathBuf>,
    pub name: String,
    pub source: Source,
    pub format: Format,
    pub bytes: u64,
    /// Space that it takes on the drive: less if Windows compresses it, and nothing if it's only in the cloud.
    pub disk: u64,
    pub cloud: bool,
    pub modified: u64,
    pub head: Option<Head>,
    /// Why the header couldn't be read.
    pub problem: Option<Text>,
    /// Parts that aren't there.
    pub missing: u32,
    /// Names in Ollama.
    pub tags: Vec<String>,
    /// A piece of models of Ollama: the part that sees, an adapter or a draft. It goes away with them.
    pub part: bool,
    /// Other names of the same content on the drive, which take no space.
    pub links: Vec<PathBuf>,
    /// Repository on Hugging Face, by the folder.
    pub repo: Option<String>,
    /// The hash that the file should have: Ollama and Hugging Face write it in the name.
    pub official: Option<String>,
    /// The hash that it has, once the whole content was read. Of a model in parts, the one of each part, joined by "+".
    pub sha256: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// A download that stopped in the middle.
    Partial,
    /// No model uses it anymore.
    Orphan,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Leftover {
    pub path: PathBuf,
    pub files: Vec<PathBuf>,
    pub source: Source,
    pub why: Why,
    pub bytes: u64,
    pub modified: u64,
    /// It may still be in use by a download.
    pub recent: bool,
}

/// The same model more than once.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Group {
    pub paths: Vec<PathBuf>,
    /// Size of each copy.
    pub bytes: u64,
    /// Confirmed by the whole content (SHA-256), and not only by samples.
    pub sure: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OfSource {
    pub source: Source,
    pub bytes: u64,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OfDrive {
    pub letter: String,
    pub models: u64,
    pub used: u64,
    pub total: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Scan {
    /// When it ended, in ms since 1970. 0 = never.
    pub at: u64,
    /// Folder being read.
    pub folder: String,
    pub items: Vec<Item>,
    pub leftovers: Vec<Leftover>,
    pub groups: Vec<Group>,
    pub sources: Vec<OfSource>,
    pub drives: Vec<OfDrive>,
}

impl Scan {
    /// Sums and repeated copies, from the lists.
    fn close(&mut self) {
        let mut sources: BTreeMap<Source, (u64, u32)> = BTreeMap::new();
        let mut drives: BTreeMap<String, u64> = BTreeMap::new();
        for (source, path, bytes) in self
            .items
            .iter()
            .map(|i| (i.source, &i.path, i.disk))
            .chain(self.leftovers.iter().map(|l| (l.source, &l.path, l.bytes)))
        {
            let s = sources.entry(source).or_default();
            (s.0, s.1) = (s.0 + bytes, s.1 + 1);
            *drives.entry(letter(path)).or_default() += bytes;
        }
        self.sources = sources.into_iter().map(|(source, (bytes, count))| OfSource { source, bytes, count }).collect();
        self.sources.sort_by_key(|s| std::cmp::Reverse(s.bytes));
        self.drives = storage::volumes()
            .into_iter()
            .filter_map(|v| {
                let models = *drives.get(&v.letter)?;
                Some(OfDrive { letter: v.letter, models, used: v.total.saturating_sub(v.free), total: v.total })
            })
            .collect();
        self.groups = groups(&self.items);
    }
}

fn letter(p: &Path) -> String {
    let s = p.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    s.get(..2).filter(|l| l.ends_with(':')).unwrap_or_default().to_uppercase()
}

/// A folder where a program keeps models.
#[derive(Clone, Debug)]
pub struct Place {
    pub source: Source,
    pub root: PathBuf,
    pub depth: usize,
}

/// A file found, before being understood.
struct Raw {
    path: PathBuf,
    source: Source,
    bytes: u64,
    disk: u64,
    modified: u64,
    tags: Vec<String>,
    part: bool,
    repo: Option<String>,
    sha: Option<String>,
}

#[derive(Default)]
struct Found {
    raw: Vec<Raw>,
    left: Vec<Leftover>,
}

fn hub() -> Option<PathBuf> {
    let var =
        |n: &str| env::value(n).or_else(|| std::env::var(n).ok()).filter(|v| !v.trim().is_empty()).map(PathBuf::from);
    var("HF_HUB_CACHE")
        .or_else(|| var("HUGGINGFACE_HUB_CACHE"))
        .or_else(|| Some(var("HF_HOME")?.join("hub")))
        .or_else(|| Some(home()?.join(r".cache\huggingface\hub")))
}

fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}

/// Where Ollama keeps its files.
pub fn ollama_folder() -> Option<PathBuf> {
    env::value("OLLAMA_MODELS").map(PathBuf::from).or_else(|| Some(home()?.join(r".ollama\models")))
}

/// LM Studio lets the person choose the folder, and writes the choice in its settings.
fn studio_folders(home: &Path) -> Vec<PathBuf> {
    let settings = std::fs::read(home.join(r".lmstudio\settings.json")).unwrap_or_default();
    let v: Value = serde_json::from_slice(&settings).unwrap_or_default();
    let chosen = v["downloadsFolder"].as_str().map(PathBuf::from).filter(|p| p.is_absolute());
    let usual = [r".lmstudio\models", r".cache\lm-studio\models"].map(|p| home.join(p));
    chosen.into_iter().chain(usual).collect()
}

fn places(ctx: &Ctx) -> Vec<Place> {
    let mut all: Vec<(Source, PathBuf, usize)> = vec![];
    let mut add = |source: Source, root: Option<PathBuf>, depth: usize| all.extend(root.map(|r| (source, r, depth)));
    let home = home();
    let under = |base: Option<PathBuf>, sub: &str| base.map(|b| b.join(sub));
    add(Source::Ollama, ollama_folder(), 0);
    for f in home.as_deref().map(studio_folders).unwrap_or_default() {
        add(Source::Lmstudio, Some(f), DEPTH);
    }
    add(Source::Huggingface, hub(), DEPTH);
    add(Source::Jan, under(folders::roaming(), r"Jan\data\llamacpp\models"), DEPTH);
    add(Source::Jan, under(home.clone(), r"jan\models"), DEPTH);
    add(Source::Gpt4all, under(folders::local(), r"nomic.ai\GPT4All"), 2);
    add(Source::Llama, under(folders::local(), "llama.cpp"), 3);
    add(Source::Comfyui, under(folders::documents(), r"ComfyUI\models"), DEPTH);
    add(Source::Comfyui, under(folders::local(), r"Comfy-Desktop\ComfyUI-Shared\models"), DEPTH);
    add(Source::Comfyui, under(home, r"ComfyUI-Shared\models"), DEPTH);
    add(Source::Stabilitymatrix, under(folders::roaming(), r"StabilityMatrix\Models"), DEPTH);
    for p in programs::list(ctx) {
        let source = match p.id {
            Id::Comfyui => Source::Comfyui,
            Id::Webui => Source::Webui,
            Id::Textgen => Source::Textgen,
            Id::Invokeai => Source::Invokeai,
            Id::Swarmui => Source::Swarmui,
            Id::Fooocus => Source::Fooocus,
            Id::Sdnext => Source::Sdnext,
            Id::Stabilitymatrix => Source::Stabilitymatrix,
            _ => continue,
        };
        // The path may be the one of the program, inside the folder.
        let folder =
            p.path.map(PathBuf::from).and_then(|p| if p.is_file() { Some(p.parent()?.into()) } else { Some(p) });
        let subs =
            ["models", r"ComfyUI\models", r"webui\models", r"user_data\models", r"Fooocus\models", r"Data\Models"];
        for sub in subs {
            add(source, folder.as_ref().map(|p: &PathBuf| p.join(sub)), DEPTH);
        }
    }
    add(Source::Downloads, folders::downloads(), 3);
    for f in settings::read(ctx).folders {
        add(Source::Custom, Some(f), 12);
    }
    let mut seen = HashSet::new();
    all.into_iter()
        // A folder may be a shortcut to another drive (junction). What counts is where it leads.
        .filter_map(|(source, root, depth)| Some(Place { source, root: real(&root)?, depth }))
        .filter(|p| seen.insert(p.root.clone()))
        .collect()
}

/// The folders where the models are looked for.
pub fn roots(ctx: &Ctx) -> Vec<PathBuf> {
    places(ctx).into_iter().map(|p| p.root).collect()
}

fn real(root: &Path) -> Option<PathBuf> {
    let p = std::fs::canonicalize(root).ok().filter(|p| p.is_dir())?;
    let s = p.to_string_lossy();
    // `\\?\C:\x` is the same as `C:\x`, but unpleasant to read and to paste.
    Some(match s.strip_prefix(r"\\?\") {
        Some(short) if !short.starts_with("UNC") => PathBuf::from(short),
        _ => p.clone(),
    })
}

// ---------------------------------------------------------------- Ollama

/// Every digest written in a manifest, at any level.
fn digests(v: &Value, out: &mut HashSet<String>) {
    match v {
        Value::Object(m) => {
            for (k, v) in m {
                match v.as_str().filter(|_| k == "digest") {
                    Some(d) => out.extend(hex(d)),
                    None => digests(v, out),
                }
            }
        }
        Value::Array(l) => l.iter().for_each(|v| digests(v, out)),
        _ => {}
    }
}

/// "sha256:abc…" or "sha256-abc…" to "abc…", if it's a real one.
fn hex(d: &str) -> Option<String> {
    let h = d.strip_prefix("sha256").and_then(|r| r.strip_prefix([':', '-']))?.to_lowercase();
    (h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())).then_some(h)
}

fn small_json(path: &Path) -> Option<(Vec<u8>, Value)> {
    let data = (std::fs::metadata(path).ok()?.len() < 4 * MB).then(|| std::fs::read(path).ok()).flatten()?;
    let v = serde_json::from_slice(&data).ok()?;
    Some((data, v))
}

/// The name that `ollama run` accepts, from the folders of the manifest: host, owner, model and tag.
fn tag(parts: &[String]) -> Option<String> {
    let [host, owner, model, tag] = parts else { return None };
    let host = host.replace("%3A", ":");
    let public = ["registry.ollama.ai", "ollama.com"].contains(&host.to_lowercase().as_str());
    Some(match (public, owner.as_str()) {
        (true, "library") => format!("{model}:{tag}"),
        (true, _) => format!("{owner}/{model}:{tag}"),
        _ => format!("{host}/{owner}/{model}:{tag}"),
    })
}

/// What one name of Ollama points to, as hashes.
struct Manifest {
    tag: String,
    /// Everything that the name needs, the manifest itself included.
    used: HashSet<String>,
    /// The files of the model, and which ones are its weights: the others see, adapt or draft.
    files: Vec<(String, bool)>,
}

impl Manifest {
    fn has(&self, hash: &str) -> bool {
        self.files.iter().any(|f| f.0 == hash)
    }
}

/// Every name that Ollama knows, and whether all of them could be read.
fn manifests(root: &Path) -> (Vec<Manifest>, bool) {
    let blobs = root.join("blobs");
    let (mut all, mut good) = (Vec::<Manifest>::new(), true);
    // Since the end of 2026 there are two trees, and most names are in both. The lists of the new one point to manifests
    // among the files themselves.
    for tree in ["manifests-v2", "manifests"] {
        let base = root.join(tree);
        let mut found = vec![];
        scan::walk(&base, 3, &mut |p, e| {
            if !e.dir {
                found.push(p.to_path_buf());
            }
        });
        for p in found {
            let Ok(rel) = p.strip_prefix(&base) else { continue };
            let parts: Vec<String> = rel.iter().map(|c| c.to_string_lossy().into_owned()).collect();
            let (Some(tag), Some((data, m))) = (tag(&parts), small_json(&p)) else {
                good &= parts.len() != 4;
                continue;
            };
            let mut used: HashSet<String> =
                crate::core::signature::sha256(&data[..], |_| true).ok().flatten().into_iter().collect();
            digests(&m, &mut used);
            // A list has one manifest for each kind of PC, kept among the files.
            let children: Vec<Value> = match m["manifests"].as_array() {
                Some(l) => l
                    .iter()
                    .map(|c| {
                        let kept = c["digest"].as_str().and_then(hex);
                        kept.and_then(|h| small_json(&blobs.join(format!("sha256-{h}")))).map_or(c.clone(), |x| x.1)
                    })
                    .collect(),
                None => vec![m],
            };
            children.iter().for_each(|c| digests(c, &mut used));
            let files = children.iter().filter_map(|c| c["layers"].as_array()).flatten().filter_map(|layer| {
                let kind = layer["mediaType"].as_str()?.strip_prefix("application/vnd.ollama.image.")?;
                let wanted = ["model", "projector", "adapter", "draft"].contains(&kind);
                Some((hex(layer["digest"].as_str().filter(|_| wanted)?)?, kind == "model"))
            });
            let files: Vec<_> = files.collect();
            match all.iter_mut().find(|m| m.tag == tag) {
                Some(m) => {
                    m.used.extend(used);
                    let new: Vec<_> = files.into_iter().filter(|f| !m.has(&f.0)).collect();
                    m.files.extend(new);
                }
                None => all.push(Manifest { tag, files, used }),
            }
        }
    }
    (all, good)
}

/// The folder and the hash of a file of Ollama, which only has its hash as a name.
fn stored(path: &Path) -> Option<(&Path, String)> {
    let hash = path.file_name().and_then(|n| hex(&n.to_string_lossy()))?;
    Some((path.parent().filter(|p| p.ends_with("blobs"))?.parent()?, hash))
}

/// The names that Ollama gives to one of its files.
pub fn tags(path: &Path) -> Vec<String> {
    let Some((root, hash)) = stored(path) else { return vec![] };
    manifests(root).0.into_iter().filter(|m| m.has(&hash)).map(|m| m.tag).collect()
}

/// The file with the weights of a model of Ollama.
pub fn weights_of(name: &str) -> Option<PathBuf> {
    weights_in(&ollama_folder()?, name)
}

fn weights_in(root: &Path, name: &str) -> Option<PathBuf> {
    let m = manifests(root).0.into_iter().find(|m| m.tag == name)?;
    let (hash, _) = m.files.iter().find(|f| f.1)?;
    Some(root.join("blobs").join(format!("sha256-{hash}")))
}

/// After Ollama deletes a name: the files that it shared with others lose the name, and its own leave the list.
pub fn renamed(path: &Path) {
    let Some((root, _)) = stored(path) else { return };
    let all = manifests(root).0;
    JOB.update(|s| {
        s.items.retain_mut(|i| {
            let Some((_, hash)) = stored(&i.path).filter(|(r, _)| *r == root) else { return true };
            i.tags = all.iter().filter(|m| m.has(&hash)).map(|m| m.tag.clone()).collect();
            i.name = title(&i.path, &i.tags);
            !i.tags.is_empty()
        });
        s.close();
    });
}

/// The name that the screens show for a file, also before the first search.
pub fn name_of(path: &Path) -> String {
    find(path).map_or_else(|| title(path, &tags(path)), |i| i.name)
}

fn ollama(root: &Path, out: &mut Found) {
    let blobs = root.join("blobs");
    let blob = |h: &str| blobs.join(format!("sha256-{h}"));
    let mut used: HashSet<String> = HashSet::new();
    let mut models: HashMap<String, Raw> = HashMap::new();
    let (all, good) = manifests(root);
    // Without a manifest that can be read, it isn't known what is in use, and nothing is called a leftover.
    let sure = good && !all.is_empty();
    let mut stored: BTreeMap<String, Entry> = BTreeMap::new();
    scan::walk(&blobs, 0, &mut |_, e| {
        if !e.dir {
            stored.insert(e.name.clone(), e.clone());
        }
    });
    for m in all {
        used.extend(m.used);
        for (h, weights) in m.files {
            let Ok(meta) = std::fs::metadata(blob(&h)) else { continue };
            let raw = models.entry(h.clone()).or_insert_with(|| Raw {
                path: blob(&h),
                source: Source::Ollama,
                bytes: meta.len(),
                disk: stored.get(&format!("sha256-{h}")).map_or(meta.len(), |e| e.disk),
                modified: ms(&meta),
                tags: vec![],
                part: true,
                repo: None,
                sha: Some(h),
            });
            raw.part &= !weights;
            if !raw.tags.contains(&m.tag) {
                raw.tags.push(m.tag.clone());
            }
        }
    }
    let mut models: Vec<Raw> = models.into_values().collect();
    models.sort_by(|a, b| a.path.cmp(&b.path));
    out.raw.extend(models);

    let mut partial: BTreeMap<String, Vec<(PathBuf, Entry)>> = BTreeMap::new();
    let mut orphans = vec![];
    for e in stored.into_values() {
        let p = blobs.join(&e.name);
        match (e.name.split_once("-partial"), hex(&e.name)) {
            (Some((base, _)), _) => partial.entry(base.into()).or_default().push((p, e)),
            (None, Some(h)) if e.disk >= MB && !used.contains(&h) => orphans.push((p, e)),
            _ => {}
        }
    }
    let left = |why: Why, all: Vec<(PathBuf, Entry)>| {
        let modified = all.iter().map(|x| x.1.modified).max()?;
        // The pieces get their full size right away. What counts is the space that they take.
        let bytes = all.iter().map(|x| x.1.disk).sum();
        let files: Vec<PathBuf> = all.into_iter().map(|x| x.0).collect();
        let recent = win::now_ms().saturating_sub(modified) < RECENT;
        Some(Leftover { path: files.first()?.clone(), files, source: Source::Ollama, why, bytes, modified, recent })
    };
    out.left.extend(partial.into_values().filter_map(|all| left(Why::Partial, all)));
    if sure {
        out.left.extend(orphans.into_iter().filter_map(|o| left(Why::Orphan, vec![o])));
    }
}

fn ms(m: &std::fs::Metadata) -> u64 {
    let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    t.map_or(0, |t| t.as_millis() as u64)
}

// ---------------------------------------------------------------- folders

/// Is it a model that is still arriving, or that never arrived?
fn unfinished(name: &str) -> bool {
    let n = name.to_lowercase();
    // The last one is of alkaline, when the PC turns off in the middle of a move.
    let cut = [".part", ".partial", ".crdownload", ".incomplete", ".download", ".opdownload", files::MOVING];
    let Some(start) = cut.iter().find_map(|c| n.strip_suffix(c)) else { return false };
    [".gguf", ".safetensors", ".onnx"].iter().any(|f| start.contains(f)) || n.starts_with("downloading_")
}

/// Repository on Hugging Face, by the folders where the programs put the file.
fn repo(source: Source, root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let mut parts = rel.iter().map(|c| c.to_string_lossy());
    match source {
        Source::Huggingface => {
            let name = parts.next()?;
            let (owner, name) = name.strip_prefix("models--")?.split_once("--")?;
            Some(format!("{owner}/{name}"))
        }
        // owner\repository\file
        Source::Lmstudio | Source::Jan => {
            let (owner, name, _) = (parts.next()?, parts.next()?, parts.next()?);
            Some(format!("{owner}/{name}"))
        }
        _ => None,
    }
}

fn tree(place: &Place, cancel: &AtomicBool, out: &mut Found) {
    fn go(dir: &Path, depth: usize, buf: &mut Vec<u64>, cancel: &AtomicBool, each: &mut dyn FnMut(PathBuf, Entry)) {
        let mut subs = vec![];
        let _ = scan::read_dir(&format!("{}\\", scan::long(dir).trim_end_matches('\\')), buf, |e| {
            let p = dir.join(&e.name);
            if !e.dir {
                each(p, e);
            } else if !e.name.starts_with('$') && e.name != "node_modules" && e.name != "Windows" {
                subs.push(p);
            }
        });
        for s in subs.into_iter().filter(|_| depth > 0) {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            go(&s, depth - 1, buf, cancel, each);
        }
    }
    let hub = place.source == Source::Huggingface;
    let mut stored: Vec<(PathBuf, Entry)> = vec![];
    let mut pointed: HashSet<PathBuf> = HashSet::new();
    go(&place.root, place.depth, &mut vec![], cancel, &mut |p, e| {
        // Hugging Face keeps the content in `blobs`, and `snapshots` has the names.
        let in_blobs = hub && p.parent().is_some_and(|d| d.ends_with("blobs"));
        if in_blobs || unfinished(&e.name) {
            stored.push((p, e));
            return;
        }
        if hub {
            pointed.extend(std::fs::canonicalize(&p).ok().and_then(|p| p.file_name().map(PathBuf::from)));
        }
        if Format::of(&e.name).is_none() {
            return;
        }
        // Follows the shortcut, if the file is one.
        let Ok(meta) = std::fs::metadata(&p) else { return };
        let link = e.size != meta.len();
        let real = if hub || link { std::fs::canonicalize(&p).ok() } else { None };
        let disk = if link { real.as_deref().and_then(scan::file).map_or(meta.len(), |e| e.disk) } else { e.disk };
        let name = real.filter(|_| hub).and_then(|b| Some(b.file_name()?.to_string_lossy().into_owned()));
        let sha = name.filter(|n| n.len() == 64 && n.bytes().all(|b| b.is_ascii_hexdigit()));
        out.raw.push(Raw {
            source: place.source,
            bytes: meta.len(),
            disk,
            modified: ms(&meta),
            tags: vec![],
            part: false,
            repo: repo(place.source, &place.root, &p),
            sha,
            path: p,
        });
    });
    for (path, e) in stored {
        let why = if e.name.to_lowercase().ends_with(".incomplete") || unfinished(&e.name) {
            Why::Partial
        } else if e.disk >= MB && !pointed.contains(Path::new(&e.name)) {
            Why::Orphan
        } else {
            continue;
        };
        out.left.push(Leftover {
            files: vec![path.clone()],
            path,
            source: place.source,
            why,
            bytes: e.disk,
            modified: e.modified,
            recent: win::now_ms().saturating_sub(e.modified) < RECENT,
        });
    }
}

// ---------------------------------------------------------------- models

/// "x-00001-of-00003.gguf" to the start of the name, the number and how many there are.
fn shard(name: &str) -> Option<(&str, u32, u32)> {
    let stem = name.rsplit_once('.')?.0;
    let digits = |s: &str| (s.len() == 5).then(|| s.parse::<u32>().ok()).flatten();
    let (rest, count) = stem.rsplit_once("-of-")?;
    let (base, n) = rest.rsplit_once('-')?;
    Some((base, digits(n)?, digits(count)?)).filter(|(_, n, count)| (1..=*count).contains(n) && *count > 1)
}

/// A name that says something: Jan calls every file "model.gguf".
fn title(path: &Path, tags: &[String]) -> String {
    if let Some(t) = tags.first() {
        return t.clone();
    }
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let stem = shard(&file).map(|s| s.0).or(file.rsplit_once('.').map(|s| s.0)).unwrap_or(&file).to_string();
    let vague = ["model", "ggml-model", "pytorch_model", "diffusion_pytorch_model", "mmproj", "adapter_model"];
    let folder = path.parent().and_then(|p| p.file_name()).map(|f| f.to_string_lossy().into_owned());
    match folder {
        Some(f) if vague.contains(&stem.to_lowercase().as_str()) => format!("{f} ({stem})"),
        _ => stem,
    }
}

fn understand(found: Vec<Raw>, cancel: &AtomicBool) -> Vec<Item> {
    // The same content seen through two names or two places counts once.
    let mut by_id: HashMap<(u32, u64), usize> = HashMap::new();
    let mut unique: Vec<(Raw, Vec<PathBuf>)> = vec![];
    for r in found {
        let id = scan::identity(&r.path);
        match id.and_then(|i| by_id.get(&i)) {
            Some(&at) => {
                let (first, links): &mut (Raw, Vec<PathBuf>) = &mut unique[at];
                if first.path != r.path {
                    links.push(r.path);
                }
            }
            None => {
                by_id.extend(id.map(|i| (i, unique.len())));
                unique.push((r, vec![]));
            }
        }
    }
    // The parts of a divided model become one.
    let mut order: Vec<String> = vec![];
    let mut whole: HashMap<String, Vec<(Raw, Vec<PathBuf>)>> = HashMap::new();
    for (r, links) in unique {
        let name = r.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let key = match shard(&name) {
            Some((base, _, count)) => r.path.with_file_name(format!("{base}/{count}")),
            None => r.path.clone(),
        };
        let key = key.to_string_lossy().into_owned();
        if !whole.contains_key(&key) {
            order.push(key.clone());
        }
        whole.entry(key).or_default().push((r, links));
    }
    let mut out = vec![];
    for key in order {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let mut parts = whole.remove(&key).unwrap_or_default();
        parts.sort_by(|a, b| a.0.path.cmp(&b.0.path));
        let files: Vec<PathBuf> = parts.iter().map(|p| p.0.path.clone()).collect();
        let (bytes, modified) = (parts.iter().map(|p| p.0.bytes).sum(), parts.iter().map(|p| p.0.modified).max());
        let disk = parts.iter().map(|p| p.0.disk).sum();
        let cloud = files.iter().any(|f| win::only_in_cloud(f));
        let links = parts.iter_mut().flat_map(|p| std::mem::take(&mut p.1)).collect();
        let single = parts.len() == 1;
        let (first, _) = parts.swap_remove(0);
        let name = first.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let missing = shard(&name).map_or(0, |s| s.2.saturating_sub(files.len() as u32));
        // The files of Ollama have no extension. They are almost always GGUF.
        let format = Format::of(&name).unwrap_or(Format::Gguf);
        let (mut head, mut problem) = (None, None);
        if format == Format::Gguf && !cloud {
            let read =
                if missing == 0 { gguf::open_all(&first.path) } else { gguf::Gguf::open(&first.path).map(|g| vec![g]) };
            match read {
                Ok(all) => head = gguf::info(&all).map(|i| Head::from(&i)),
                Err(e) => problem = Some(crate::core::ApiError::from(e).message),
            }
        }
        let known = files.iter().map(|f| files::known_sha(f)).collect::<Option<Vec<_>>>().map(|v| v.join("+"));
        out.push(Item {
            name: title(&first.path, &first.tags),
            source: first.source,
            format,
            bytes,
            disk,
            cloud,
            modified: modified.unwrap_or(0),
            head,
            problem,
            missing,
            links,
            repo: first.repo,
            official: first.sha.filter(|_| single),
            sha256: known,
            tags: first.tags,
            part: first.part,
            files,
            path: first.path,
        });
    }
    out.sort_by_key(|i| std::cmp::Reverse(i.bytes));
    out
}

/// A few pieces spread over the file. Different models with the same size differ in them; the whole content is compared
/// only when the person wants to delete a copy.
fn sample(files: &[PathBuf]) -> Option<String> {
    const PIECES: u64 = 16;
    let mut hash = Sha256::new().ok()?;
    let mut buf = vec![0u8; 64 * 1024];
    for f in files {
        let mut f = File::open(f).ok()?;
        let size = f.metadata().ok()?.len();
        for i in 0..PIECES {
            f.seek(SeekFrom::Start(size.saturating_sub(buf.len() as u64) * i / (PIECES - 1))).ok()?;
            let n = f.read(&mut buf).ok()?;
            hash.add(&buf[..n]).ok()?;
        }
    }
    hash.finish().ok()
}

/// The hash in the name of a file is what it should be, and not what it is: only a full reading makes a copy sure.
fn groups(items: &[Item]) -> Vec<Group> {
    let mut sizes: BTreeMap<(Format, u64, usize), Vec<&Item>> = BTreeMap::new();
    for i in items.iter().filter(|i| i.bytes >= MB && i.missing == 0 && !i.cloud) {
        sizes.entry((i.format, i.bytes, i.files.len())).or_default().push(i);
    }
    fn alike(all: Vec<&Item>, key: impl Fn(&Item) -> Option<String>) -> Vec<Vec<&Item>> {
        let mut equal: BTreeMap<String, Vec<&Item>> = BTreeMap::new();
        for i in all {
            if let Some(k) = key(i) {
                equal.entry(k).or_default().push(i);
            }
        }
        equal.into_values().filter(|l| l.len() > 1).collect()
    }
    let mut out = vec![];
    for ((_, bytes, _), same) in sizes.into_iter().filter(|(_, l)| l.len() > 1) {
        for near in alike(same, |i| sample(&i.files)) {
            let sure = near.iter().all(|i| i.sha256.is_some());
            let equal = if sure { alike(near, |i| i.sha256.clone()) } else { vec![near] };
            let paths = equal.into_iter().map(|l| l.into_iter().map(|i| i.path.clone()).collect());
            out.extend(paths.map(|paths| Group { paths, bytes, sure }));
        }
    }
    out.sort_by_key(|g| std::cmp::Reverse(g.bytes * (g.paths.len() as u64 - 1)));
    out
}

fn collect(places: &[Place], cancel: &AtomicBool, mut on: impl FnMut(&Path)) -> Scan {
    let mut found = Found::default();
    for p in places {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        on(&p.root);
        match p.source {
            Source::Ollama => ollama(&p.root, &mut found),
            _ => tree(p, cancel, &mut found),
        }
    }
    let mut seen = HashSet::new();
    found.left.retain(|l| seen.insert(l.path.clone()));
    found.left.sort_by_key(|l| std::cmp::Reverse(l.bytes));
    let mut s = Scan { items: understand(found.raw, cancel), leftovers: found.left, ..Default::default() };
    s.close();
    s
}

// ---------------------------------------------------------------- commands

pub fn start(ctx: &Arc<Ctx>, _: ()) -> Res<Status<Scan>> {
    let ctx = ctx.clone();
    // The previous list stays on the screen until the new one is ready.
    JOB.start("ai-models", JOB.get(), move |w| {
        let places = places(&ctx);
        let mut s = collect(&places, w.cancel_flag(), |f| w.update(|s| s.folder = f.to_string_lossy().into_owned()));
        if w.cancelled() {
            return w.update(|s| s.folder.clear());
        }
        s.at = win::now_ms();
        // The folder that matters for the time to load a model.
        let of = |p: &Place| -> u64 { s.items.iter().filter(|i| i.path.starts_with(&p.root)).map(|i| i.bytes).sum() };
        let main = places.iter().map(|p| (of(p), &p.root)).filter(|(b, _)| *b > 0).max_by_key(|(b, _)| *b);
        let main = main.map(|(_, r)| r.clone());
        if settings::read(&ctx).main != main {
            let _ = settings::update(&ctx, |s| s.main = main);
            super::hardware::forget();
        }
        w.update(|state| *state = s);
    })?;
    Ok(JOB.status())
}

pub fn status(_: &Arc<Ctx>, _: ()) -> Res<Status<Scan>> {
    Ok(JOB.status())
}

pub fn stop(_: &Arc<Ctx>, _: ()) -> Res<Status<Scan>> {
    JOB.stop();
    Ok(JOB.status())
}

pub fn shutdown() {
    JOB.stop_and_wait(Duration::from_secs(5));
}

/// A model of the last scan. Only these can be moved or deleted.
pub fn find(path: &Path) -> Option<Item> {
    JOB.update(|s| s.items.iter().find(|i| i.path == path).cloned())
}

/// The largest file of the last scan, for the test of the drive.
pub fn largest() -> Option<PathBuf> {
    let here = |s: &mut Scan| s.items.iter().filter(|i| !i.cloud).max_by_key(|i| i.bytes).map(|i| i.path.clone());
    JOB.update(here).filter(|p| p.is_file())
}

pub fn leftover(path: &Path) -> Option<Leftover> {
    JOB.update(|s| s.leftovers.iter().find(|l| l.path == path).cloned())
}

/// Takes what no longer exists out of the list.
pub fn forget(paths: &[PathBuf]) {
    JOB.update(|s| {
        s.items.retain(|i| !paths.contains(&i.path));
        s.leftovers.retain(|l| !paths.contains(&l.path));
        s.close();
    });
}

/// Puts a hash just calculated in the list, where it may confirm a repeated copy. A model in parts has theirs in a row.
pub fn learned(path: &Path, sha: &str) {
    JOB.update(|s| {
        if let Some(i) = s.items.iter_mut().find(|i| i.path == path) {
            i.sha256 = Some(sha.into());
            s.groups = groups(&s.items);
        }
    });
}

#[cfg(test)]
pub(super) mod sample_store {
    use super::*;

    /// Puts a list in place, as if a scan had just ended.
    pub fn set(items: Vec<Item>, leftovers: Vec<Leftover>) {
        JOB.update(|s| {
            *s = Scan { at: 1, items, leftovers, ..Default::default() };
            s.close();
        });
    }

    pub fn scan(places: &[Place]) -> Scan {
        collect(places, &AtomicBool::new(false), |_| {})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;
    use crate::modules::ai::gguf::sample as made;

    fn write(p: &Path, data: &[u8]) -> PathBuf {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
        p.to_path_buf()
    }

    fn sha(data: &[u8]) -> String {
        crate::core::signature::sha256(data, |_| true).unwrap().unwrap()
    }

    /// A model above 1 MB, so that it counts for the repeated ones.
    fn model(seed: u8) -> Vec<u8> {
        let values = [
            ("general.architecture", made::V::S("llama")),
            ("general.file_type", made::V::U(7)),
            ("llama.block_count", made::V::U(2)),
            ("llama.context_length", made::V::U(4096)),
            ("llama.embedding_length", made::V::U(64)),
            ("tokenizer.chat_template", made::V::S("{{ messages }}")),
        ];
        let mut f = made::file(3, &values, &[("blk.0.attn_q.weight", &[1024, 1200], 8)]);
        let last = f.len() - 1;
        f[last] = seed;
        f
    }

    fn old(p: &Path) {
        let f = File::options().write(true).open(p).unwrap();
        f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 3600)).unwrap();
    }

    fn at(source: Source, root: &Path) -> Place {
        Place { source, root: root.into(), depth: DEPTH }
    }

    #[test]
    fn reads_both_trees_of_ollama_and_what_was_left_behind() {
        let root = temp_dir("ai-ollama");
        let blob = |data: &[u8]| {
            let h = sha(data);
            (write(&root.join("blobs").join(format!("sha256-{h}")), data), h)
        };
        let layer = |kind: &str, h: &str| {
            format!(r#"{{"mediaType":"application/vnd.ollama.image.{kind}","digest":"sha256:{h}","size":1}}"#)
        };
        let (_, a) = blob(&model(1));
        let (_, b) = blob(&model(2));
        let (_, config) = blob(b"{\"config\":1}");
        let manifest = |h: &str| {
            format!(r#"{{"schemaVersion":2,"config":{{"digest":"sha256:{config}"}},"layers":[{}]}}"#, layer("model", h))
        };
        write(&root.join(r"manifests\registry.ollama.ai\library\tiny\1b"), manifest(&a).as_bytes());
        write(&root.join(r"manifests\hf.co\someone\Tiny-GGUF\Q8_0"), manifest(&a).as_bytes());
        // The new tree: the list points to a manifest that lives among the files.
        let (_, child) = blob(manifest(&b).as_bytes());
        let list = format!(
            r#"{{"mediaType":"application/vnd.ollama.manifest.list.v2+json","manifests":[{{"digest":"sha256:{child}","runner":"ggml"}}]}}"#
        );
        blob(list.as_bytes());
        write(&root.join(r"manifests-v2\ollama.com\library\newer\latest"), list.as_bytes());
        // Nobody points to these.
        let (orphan, _) = blob(&model(3));
        let cut = write(&root.join("blobs").join(format!("sha256-{}-partial", "0".repeat(64))), &[1; 5000]);
        write(&root.join("blobs").join(format!("sha256-{}-partial-0", "0".repeat(64))), b"{}");
        old(&orphan);

        let s = sample_store::scan(&[at(Source::Ollama, &root)]);
        assert_eq!(s.items.len(), 2, "{:?}", s.items);
        let of = |h: &str| s.items.iter().find(|i| i.official.as_deref() == Some(h)).unwrap();
        assert_eq!(of(&b).name, "newer:latest");
        assert_eq!(of(&b).sha256, None, "nobody read the whole file yet");
        let mut tags = of(&a).tags.clone();
        tags.sort();
        assert_eq!(tags, ["hf.co/someone/Tiny-GGUF:Q8_0", "tiny:1b"]);
        let weights =
            |name: &str| weights_in(&root, name).map(|p| p.file_name().unwrap().to_string_lossy().into_owned());
        assert_eq!(
            (weights("tiny:1b"), weights("newer:latest")),
            (Some(format!("sha256-{a}")), Some(format!("sha256-{b}")))
        );
        assert_eq!(weights("gone:1b"), None);
        let head = of(&a).head.as_ref().unwrap();
        assert_eq!((head.arch.as_str(), head.role, head.template), ("llama", Role::Text, true));
        assert_eq!(s.leftovers.len(), 2, "{:?}", s.leftovers);
        let o = s.leftovers.iter().find(|l| l.why == Why::Orphan).unwrap();
        assert_eq!((&o.path, o.recent), (&orphan, false));
        let p = s.leftovers.iter().find(|l| l.why == Why::Partial).unwrap();
        assert!(p.files.contains(&cut) && p.files.len() == 2 && p.recent);

        // The names are known without any search, because the files only have their hash.
        let file = |h: &str| root.join("blobs").join(format!("sha256-{h}"));
        assert_eq!(name_of(&file(&b)), "newer:latest");
        assert!(tags.contains(&name_of(&file(&a))));
        assert_eq!(name_of(&orphan), orphan.file_name().unwrap().to_string_lossy());
        assert_eq!(name_of(&root.join(r"Tiny-GGUF\model.gguf")), "Tiny-GGUF (model)");
    }

    /// The Ollama of the end of 2026 writes each name in the two trees.
    #[test]
    fn a_name_in_both_trees_is_one_name() {
        let root = temp_dir("ai-ollama-twice");
        let data = model(1);
        let h = sha(&data);
        let file = write(&root.join("blobs").join(format!("sha256-{h}")), &data);
        let layer = format!(r#"{{"mediaType":"application/vnd.ollama.image.model","digest":"sha256:{h}"}}"#);
        let manifest = format!(r#"{{"layers":[{layer}]}}"#);
        write(&root.join(r"manifests\registry.ollama.ai\library\tiny\1b"), manifest.as_bytes());
        write(&root.join(r"manifests-v2\ollama.com\library\tiny\1b"), manifest.as_bytes());
        assert_eq!(tags(&file), ["tiny:1b"]);
    }

    #[test]
    fn a_model_that_is_only_in_the_cloud_isnt_downloaded_by_the_search() {
        use windows::core::HSTRING;
        use windows::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_OFFLINE};
        let root = temp_dir("ai-cloud");
        let one = write(&root.join("one.gguf"), &model(1));
        let far = write(&root.join("far.gguf"), &model(1));
        unsafe { SetFileAttributesW(&HSTRING::from(far.as_path()), FILE_ATTRIBUTE_OFFLINE) }.unwrap();
        assert!(!win::only_in_cloud(&one));
        if !win::only_in_cloud(&far) {
            return; // Wine doesn't keep this attribute.
        }
        let s = sample_store::scan(&[at(Source::Comfyui, &root)]);
        let of = |p: &Path| s.items.iter().find(|i| i.path == p).unwrap();
        assert!(of(&far).cloud && of(&far).head.is_none() && of(&far).problem.is_none(), "{:?}", of(&far));
        assert!(!of(&one).cloud && of(&one).head.is_some() && s.groups.is_empty(), "{:?}", s.groups);
        assert_eq!(gguf::Gguf::open(&far).err(), Some(gguf::Bad::Cloud));
    }

    #[test]
    fn the_space_of_a_model_is_what_it_takes_on_the_drive() {
        let root = temp_dir("ai-space");
        write(&root.join("one.gguf"), &model(1));
        let mut s = sample_store::scan(&[at(Source::Jan, &root)]);
        assert!(s.items[0].disk >= s.items[0].bytes, "{:?}", s.items[0]);
        // Compressed by Windows, or only a shortcut to the cloud.
        s.items[0].disk = 4096;
        s.close();
        assert_eq!((s.sources[0].bytes, s.drives.iter().map(|d| d.models).sum::<u64>()), (4096, 4096));
    }

    #[test]
    fn a_damaged_manifest_of_ollama_blames_no_file() {
        let root = temp_dir("ai-ollama-bad");
        let data = model(4);
        write(&root.join("blobs").join(format!("sha256-{}", sha(&data))), &data);
        write(&root.join(r"manifests\registry.ollama.ai\library\good\1b"), br#"{"layers":[]}"#);
        write(&root.join(r"manifests\registry.ollama.ai\library\bad\1b"), b"{oops");
        assert!(sample_store::scan(&[at(Source::Ollama, &root)]).leftovers.is_empty());
    }

    #[test]
    fn finds_copies_links_and_parts_in_the_other_programs() {
        let root = temp_dir("ai-places");
        let (studio, hub, jan) = (root.join("lm"), root.join("hub"), root.join("jan"));
        let one = write(&studio.join(r"someone\Tiny-GGUF\Tiny-Q8_0.gguf"), &model(1));
        let copy = write(&hub.join(r"models--someone--Tiny-GGUF\snapshots\abc\Tiny-Q8_0.gguf"), &model(1));
        // The same size with other content isn't a copy.
        write(&jan.join(r"someone\Other\model.gguf"), &model(9));
        let link = studio.join(r"someone\Tiny-GGUF\linked.gguf");
        std::fs::hard_link(&one, &link).unwrap();
        for n in [1, 3] {
            write(&studio.join(format!(r"someone\Big\Big-{n:05}-of-00003.safetensors")), &[n; 100]);
        }
        let cut = write(&studio.join(r"someone\Tiny-GGUF\downloading_Next.gguf.part"), &[0; 9000]);
        let blob = write(&hub.join(r"models--someone--Tiny-GGUF\blobs\abc123.incomplete"), &[0; 9000]);
        write(&studio.join("notes.txt"), b"x");
        let places = [at(Source::Lmstudio, &studio), at(Source::Huggingface, &hub), at(Source::Jan, &jan)];
        let s = sample_store::scan(&places);
        assert_eq!(s.items.len(), 4, "{:?}", s.items);
        let of = |n: &str| s.items.iter().find(|i| i.name.starts_with(n)).unwrap();
        let first = s.items.iter().find(|i| i.path == one || i.path == link).unwrap();
        assert_eq!((first.links.len(), first.repo.as_deref()), (1, Some("someone/Tiny-GGUF")));
        assert_eq!(of("Other (model)").source, Source::Jan);
        let big = of("Big");
        assert_eq!((big.files.len(), big.missing, big.bytes, big.format), (2, 1, 200, Format::Safetensors));
        assert_eq!(s.groups.len(), 1);
        assert!(!s.groups[0].sure && s.groups[0].paths.len() == 2 && s.groups[0].paths.contains(&copy));
        let mut left: Vec<&PathBuf> = s.leftovers.iter().map(|l| &l.path).collect();
        left.sort();
        let mut wanted = vec![&cut, &blob];
        wanted.sort();
        assert_eq!(left, wanted);
        assert_eq!(s.sources.iter().map(|s| s.count).sum::<u32>(), 6);
    }

    #[test]
    fn a_name_is_no_proof_of_a_copy() {
        // The folder of Ollama was changed, and the old one stayed there.
        let root = temp_dir("ai-names");
        let (old, new) = (root.join("old"), root.join("new"));
        let data = model(1);
        let h = sha(&data);
        let layer = format!(r#"{{"mediaType":"application/vnd.ollama.image.model","digest":"sha256:{h}"}}"#);
        for folder in [&old, &new] {
            write(&folder.join("blobs").join(format!("sha256-{h}")), &data);
            let name = folder.join(r"manifests\registry.ollama.ai\library\tiny\1b");
            write(&name, format!(r#"{{"layers":[{layer}]}}"#).as_bytes());
        }
        let s = sample_store::scan(&[at(Source::Ollama, &old), at(Source::Ollama, &new)]);
        assert_eq!((s.items.len(), s.groups.len()), (2, 1), "{:?}", s.items);
        assert!(s.items.iter().all(|i| i.official.as_ref() == Some(&h)));
        assert!(!s.groups[0].sure, "nobody read them");
        // Each content read to the end counts, and only what is equal stays together.
        let read = |a: &str, b: &str| {
            let mut items = s.items.clone();
            (items[0].sha256, items[1].sha256) = (Some(a.into()), Some(b.into()));
            groups(&items).iter().map(|g| g.sure).collect::<Vec<_>>()
        };
        assert_eq!((read("a", "a"), read("a", "b")), (vec![true], vec![]));
    }

    #[test]
    fn recognizes_names() {
        assert_eq!(shard("a-b-00002-of-00010.gguf"), Some(("a-b", 2, 10)));
        assert_eq!((shard("a-00003-of-00002.gguf"), shard("a-1-of-2.gguf"), shard("a.gguf")), (None, None, None));
        assert!(
            unfinished("x.gguf.part") && unfinished("downloading_x.part") && unfinished("Y.SAFETENSORS.crdownload")
        );
        // What a power cut leaves in the middle of a move of alkaline.
        assert!(unfinished("x.gguf.moving") && !unfinished("photo.jpg.moving"));
        assert!(!unfinished("photo.jpg.part") && !unfinished("x.gguf"));
        let parts = |s: &str| s.split('/').map(str::to_string).collect::<Vec<_>>();
        assert_eq!(tag(&parts("localhost%3A5000/me/x/1b")).as_deref(), Some("localhost:5000/me/x:1b"));
        assert_eq!(tag(&parts("ollama.com/me/x/1b")).as_deref(), Some("me/x:1b"));
        assert_eq!(tag(&parts("a/b")), None);
    }

    #[test]
    fn the_folder_of_lm_studio_can_be_another() {
        let home = temp_dir("ai-studio");
        let other = temp_dir("ai-studio-other");
        write(
            &home.join(r".lmstudio\settings.json"),
            serde_json::json!({ "downloadsFolder": other }).to_string().as_bytes(),
        );
        assert_eq!(studio_folders(&home)[0], other);
        std::fs::write(home.join(r".lmstudio\settings.json"), b"{oops").unwrap();
        assert_eq!(studio_folders(&home).len(), 2);
    }
}
