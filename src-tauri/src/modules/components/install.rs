//! The installation queue. One item at a time, each with its own result: what fails doesn't stop the others.
//!
//! What needs Administrator is downloaded first, so that Windows asks only once, early, and the big downloads go on by
//! themselves.

use super::catalog::{item, Id, Item, Package, Proof, Setup};
use super::detect::{Found, State};
use super::elevated::Report;
use super::version::newer;
use crate::core::runtime::{self, Backend};
use crate::core::unzip::Zip;
use crate::core::worker::Worker;
use crate::core::{download, fmt, signature, win, ApiError, Res};
use crate::i18n::{msg, Text};
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// No official file comes close to this one.
const MAX_BYTES: u64 = 1 << 30;
const MAX_LOG: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Queued,
    Downloading,
    Verifying,
    /// The Windows prompt is open.
    Approval,
    Installing,
    Done,
    Failed,
    Canceled,
}

impl Step {
    fn ended(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Canceled)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Task {
    pub id: Id,
    pub step: Step,
    /// Bytes of the current step.
    pub done: u64,
    pub total: Option<u64>,
    pub error: Option<Text>,
    /// Windows needs a restart to finish.
    pub restart: bool,
    /// What happened, step by step, for whoever needs to understand a failure.
    pub log: Vec<Text>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Job {
    pub tasks: Vec<Task>,
}

/// A build of the AI engine to install.
#[derive(Clone, Debug, PartialEq)]
pub struct Engine {
    pub tag: String,
    pub backend: Backend,
    /// Address where the packages are.
    pub from: String,
    pub packages: Vec<Package>,
}

/// One item of the queue.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    Setup(Id),
    /// A newer file than the one in the catalog, with its hash.
    Newer(Id, String, Package),
    Engine(Engine),
}

impl Order {
    pub fn id(&self) -> Id {
        match self {
            Self::Setup(id) | Self::Newer(id, ..) => *id,
            Self::Engine(_) => Id::Llama,
        }
    }

    fn needs_admin(&self) -> bool {
        setup(self.id()).is_some_and(|s| s.admin)
    }
}

pub type OnBytes<'a> = &'a mut dyn FnMut(u64, Option<u64>) -> bool;

/// How an installation ended.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outcome {
    /// Windows needs a restart to finish.
    pub restart: bool,
    /// Installed from the file that alkaline downloaded and checked, and not by the Windows package manager.
    pub ours: bool,
}

/// What touches the network and Windows. The tests use others.
pub trait Hands {
    fn elevated(&self) -> bool;
    fn download(&self, url: &str, to: &Path, on: OnBytes) -> Res<bool> {
        download::file(url, to, MAX_BYTES, on)
    }
    /// Checks a file and says what proved it.
    fn prove(&self, file: &Path, proof: Proof, on: OnBytes) -> Res<Text>;
    /// Can the Windows package manager take over?
    fn has_winget(&self) -> bool;
    /// Runs the installer in this process.
    fn install(&self, item: &Item, file: Option<&Path>, proof: Proof, say: &mut dyn FnMut(Text)) -> Res<Outcome>;
    /// Runs several with a single Windows prompt. `on` returns `false` to stop before the next one.
    fn install_as_admin(&self, folder: &Path, batch: &[(Id, Proof)], on: &mut dyn FnMut(Report) -> bool) -> Res<()>;
    /// What this PC has of it, read again.
    fn look(&self, id: Id) -> Found;
    /// Writes the receipt of what was just installed. `asset` is the hash of the file that did it.
    fn remember(&self, id: Id, asset: Option<&str>, restart: bool);
    /// Opens the engine once, only to know if it starts on this PC.
    fn starts(&self, dir: &Path) -> Res<()>;
}

fn setup(id: Id) -> Option<&'static Setup> {
    item(id).setup.as_ref()
}

struct Queue<'a> {
    h: &'a dyn Hands,
    w: &'a Worker<Job>,
    folder: PathBuf,
    /// Hash of the file of each item.
    hashes: Mutex<HashMap<Id, String>>,
}

pub fn start(orders: &[Order]) -> Job {
    let task = |o: &Order| Task {
        id: o.id(),
        step: Step::Queued,
        done: 0,
        total: None,
        error: None,
        restart: false,
        log: vec![],
    };
    Job { tasks: orders.iter().map(task).collect() }
}

/// Runs everything. The progress is in the worker; `ready` runs after each success.
pub fn run(h: &dyn Hands, w: &Worker<Job>, runtime: &Path, orders: Vec<Order>, ready: &dyn Fn(Id)) {
    let q = Queue { h, w, folder: runtime.join("downloads"), hashes: Mutex::default() };
    let (admin, others): (Vec<_>, Vec<_>) = orders.into_iter().partition(Order::needs_admin);
    let mut batch = vec![];
    for o in &admin {
        if w.cancelled() {
            break;
        }
        match q.fetch(o) {
            Ok(None) => break,
            Ok(Some((file, proof))) if h.elevated() => q.here(o.id(), file.as_deref(), proof, ready),
            Ok(Some((_, proof))) => {
                batch.push((o.id(), proof));
                q.task(o.id(), |t| t.step = Step::Queued);
            }
            Err(e) => q.end(o.id(), Err(e), ready),
        }
    }
    if !batch.is_empty() && !w.cancelled() {
        q.approve(&batch, ready);
    }
    for o in &others {
        if w.cancelled() {
            break;
        }
        let id = o.id();
        match o {
            Order::Engine(e) => match q.engine(e, runtime) {
                Ok(true) => q.end(id, Ok(Outcome { restart: false, ours: true }), ready),
                Ok(false) => break,
                Err(e) => q.end(id, Err(e), ready),
            },
            _ => match q.fetch(o) {
                Ok(None) => break,
                Ok(Some((file, proof))) => q.here(id, file.as_deref(), proof, ready),
                Err(e) => q.end(id, Err(e), ready),
            },
        }
    }
    w.update(|j| j.tasks.iter_mut().filter(|t| !t.step.ended()).for_each(|t| t.step = Step::Canceled));
    // Empty when nothing was left halfway.
    let _ = std::fs::remove_dir(&q.folder);
}

impl Queue<'_> {
    fn task(&self, id: Id, f: impl FnOnce(&mut Task)) {
        self.w.update(|j| j.tasks.iter_mut().find(|t| t.id == id).map(f));
    }

    fn say(&self, id: Id, text: Text) {
        self.task(id, |t| {
            if t.log.len() < MAX_LOG {
                t.log.push(text);
            }
        });
    }

    fn step(&self, id: Id, step: Step, total: Option<u64>) {
        self.task(id, |t| (t.step, t.done, t.total) = (step, 0, total));
    }

    /// Downloads and checks one file. `None` = canceled.
    fn get(&self, id: Id, url: &str, file: &Path, proof: Proof, bytes: Option<u64>) -> Res<Option<()>> {
        self.step(id, Step::Downloading, bytes);
        self.say(id, msg::comp_log_download(url));
        let more = |done, total: Option<u64>| {
            self.task(id, |t| {
                t.done = done;
                t.total = total.or(t.total);
            });
            !self.w.cancelled()
        };
        if !self.h.download(url, file, &mut { more })? {
            return Ok(None);
        }
        let size = std::fs::metadata(file).map_or(0, |m| m.len());
        self.say(id, msg::comp_log_arrived(fmt::size(size)));
        self.step(id, Step::Verifying, Some(size));
        match self.h.prove(file, proof, &mut { more }) {
            Ok(text) => {
                self.say(id, text);
                Ok(Some(()))
            }
            Err(_) if self.w.cancelled() => Ok(None),
            Err(e) => {
                let _ = std::fs::remove_file(file);
                Err(e)
            }
        }
    }

    /// The installer of an item, from the first address that gives the right file. Without a file, it's left to winget.
    /// `Ok(None)` = canceled.
    #[allow(clippy::type_complexity)]
    fn fetch(&self, o: &Order) -> Res<Option<(Option<PathBuf>, Proof)>> {
        let id = o.id();
        let s = setup(id).ok_or_else(|| ApiError::unsupported(msg::comp_not_here()))?;
        std::fs::create_dir_all(&self.folder)?;
        let file = self.folder.join(s.file);
        let new = match o {
            Order::Newer(_, url, p) => Some((url.as_str(), Proof::sha256(&p.sha256))),
            _ => None,
        };
        // An update that installs the version that is already here would end well and change nothing.
        let here = self.h.look(id).version;
        let useless = here.zip(item(id).tag).is_some_and(|(here, known)| !newer(known, &here));
        let others = s.sources.iter().filter(|x| !(useless && matches!(x.proof, Proof::Sha256(_))));
        let mut why = None;
        for (url, proof) in new.into_iter().chain(others.map(|x| (x.url, x.proof.clone()))) {
            match self.get(id, url, &file, proof.clone(), None) {
                Ok(Some(())) => {
                    let hash = std::fs::File::open(&file).ok().and_then(|f| signature::sha256(f, |_| true).ok()?);
                    self.hashes.lock().extend(hash.map(|h| (id, h)));
                    return Ok(Some((Some(file), proof)));
                }
                Ok(None) => return Ok(None),
                Err(e) => {
                    self.say(id, e.message.clone());
                    why = Some(e);
                }
            }
        }
        if s.winget.is_some() && self.h.has_winget() {
            return Ok(Some((None, s.sources[0].proof.clone())));
        }
        Err(why.unwrap_or_else(|| ApiError::unsupported(msg::comp_not_here())))
    }

    fn here(&self, id: Id, file: Option<&Path>, proof: Proof, ready: &dyn Fn(Id)) {
        self.step(id, Step::Installing, None);
        let r = self.h.install(item(id), file, proof, &mut |t| self.say(id, t));
        self.end(id, r, ready);
    }

    fn approve(&self, batch: &[(Id, Proof)], ready: &dyn Fn(Id)) {
        let ids = || batch.iter().map(|b| b.0);
        ids().for_each(|id| self.step(id, Step::Approval, None));
        let r = self.h.install_as_admin(&self.folder, batch, &mut |report| {
            match report {
                Report::Ready => ids().for_each(|id| self.step(id, Step::Queued, None)),
                Report::Start { id } => self.step(id, Step::Installing, None),
                Report::Say { id, text } => self.say(id, text),
                Report::End { id, restart, ours, error } => {
                    self.end(id, error.map_or(Ok(Outcome { restart, ours }), |e| Err(ApiError::new(e))), ready)
                }
            }
            !self.w.cancelled()
        });
        // The ones without an answer: refused, or the program that installs them was closed.
        let e = r.err().unwrap_or_else(|| ApiError::new(msg::comp_no_answer()));
        for id in ids() {
            let open = self.w.update(|j| j.tasks.iter().any(|t| t.id == id && !t.step.ended()));
            if open && !self.w.cancelled() {
                self.end(id, Err(e.clone()), ready);
            }
        }
    }

    /// An installer that ends well proves nothing: the PC is read again, and only what is really there counts as done.
    fn end(&self, id: Id, r: Res<Outcome>, ready: &dyn Fn(Id)) {
        let r = r.and_then(|o| {
            let hash = self.hashes.lock().get(&id).cloned().filter(|_| o.ours);
            self.h.remember(id, hash.as_deref(), o.restart);
            let found = self.h.look(id);
            match found.state {
                State::Missing | State::Blocked => Err(ApiError::new(msg::comp_not_found())),
                // The engine has several builds, and the one that was just installed may not be the best one.
                State::Outdated if id != Id::Llama => {
                    Err(ApiError::new(msg::comp_still_old(found.version.unwrap_or_default())))
                }
                _ => Ok(o.restart),
            }
        });
        if let (Ok(_), Some(s)) = (&r, setup(id)) {
            let _ = std::fs::remove_file(self.folder.join(s.file));
        }
        let ok = r.is_ok();
        self.task(id, |t| match r {
            Ok(restart) => (t.step, t.restart, t.error) = (Step::Done, restart, None),
            Err(e) => {
                if t.log.last() != Some(&e.message) {
                    t.log.push(e.message.clone());
                }
                (t.step, t.error) = (Step::Failed, Some(e.message));
            }
        });
        if ok {
            ready(id);
        }
    }

    /// Downloads the packages of the AI engine and extracts them to a folder of its own. `false` = canceled.
    fn engine(&self, e: &Engine, runtime: &Path) -> Res<bool> {
        const ID: Id = Id::Llama;
        let llama = runtime.join("llama");
        let name = serde_json::to_value(e.backend)?;
        let dest = llama.join(format!("{}-{}", e.tag, name.as_str().unwrap_or_default()));
        std::fs::create_dir_all(&self.folder)?;
        let files: Vec<PathBuf> = e.packages.iter().map(|p| self.folder.join(&p.file)).collect();
        for (p, file) in e.packages.iter().zip(&files) {
            let url = format!("{}/{}/{}", e.from, e.tag, p.file);
            // What a previous attempt left complete doesn't come again.
            let whole = file.metadata().is_ok_and(|m| m.len() == p.bytes);
            if whole && self.h.prove(file, Proof::sha256(&p.sha256), &mut |_, _| !self.w.cancelled()).is_ok() {
                continue;
            }
            if self.get(ID, &url, file, Proof::sha256(&p.sha256), Some(p.bytes))?.is_none() {
                return Ok(false);
            }
        }
        let mut zips = files.iter().map(|f| Zip::open(f)).collect::<Res<Vec<_>>>()?;
        let total: u64 = zips.iter().map(Zip::size).sum();
        if let Some(free) = win::free_space(runtime).filter(|f| *f < total + (200 << 20)) {
            return Err(ApiError::new(msg::download_no_space(fmt::size(total), fmt::size(free))));
        }
        self.step(ID, Step::Installing, Some(total));
        // Extracted beside it and renamed in the end: half a folder never looks like a whole one.
        let fresh = llama.join(format!(".new-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&fresh);
        let r = (|| {
            let mut before = 0;
            for z in &mut zips {
                let on = &mut |n| {
                    self.task(ID, |t| t.done = before + n);
                    !self.w.cancelled()
                };
                if !z.extract(&fresh, on)? {
                    return Ok(false);
                }
                before += z.size();
            }
            self.say(ID, msg::comp_log_unpacked(fmt::size(total)));
            if !fresh.join(runtime::SERVER).is_file() {
                return Err(ApiError::new(msg::unzip_damaged()));
            }
            self.h.starts(&fresh)?;
            self.hashes.lock().extend(e.packages.first().map(|p| (ID, p.sha256.clone())));
            runtime::sign(&fresh, &e.tag, e.backend, total)?;
            let _ = std::fs::remove_dir_all(&dest);
            crate::core::paths::insist(|| std::fs::rename(&fresh, &dest))?;
            Ok(true)
        })();
        drop(zips);
        let _ = std::fs::remove_dir_all(&fresh);
        if matches!(r, Ok(true)) {
            files.iter().for_each(|f| drop(std::fs::remove_file(f)));
            // An update takes the place of the older builds of the same type. One that is open waits for the next.
            let new = runtime::number(&e.tag).unwrap_or(0);
            let old = |b: &runtime::Build| b.backend == e.backend && b.number() < new && !runtime::in_use(b);
            for b in runtime::builds_in(&llama).into_iter().filter(old) {
                let _ = std::fs::remove_dir_all(b.dir);
            }
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;
    use crate::core::runtime::{sign, SERVER};
    use crate::core::unzip::pack;
    use std::collections::HashSet;

    /// Nothing here touches the network or Windows: it writes down what would happen.
    #[derive(Default)]
    struct Fake {
        elevated: bool,
        winget: bool,
        refuses: bool,
        no_net: Vec<&'static str>,
        bad_file: Vec<&'static str>,
        absent: Vec<Id>,
        /// Installed before the queue started, with this version, and nothing that runs changes it.
        stuck: Option<(Id, &'static str)>,
        zip: Vec<u8>,
        broken_engine: bool,
        did: Mutex<Vec<String>>,
        /// Item, hash of the file that installed it and whether a restart is pending.
        receipts: Mutex<Vec<(Id, Option<String>, bool)>>,
    }

    impl Fake {
        fn note(&self, s: impl Into<String>) {
            self.did.lock().push(s.into());
        }
    }

    impl Hands for Fake {
        fn elevated(&self) -> bool {
            self.elevated
        }
        fn download(&self, url: &str, to: &Path, on: OnBytes) -> Res<bool> {
            self.note(format!("get {}", url.rsplit('/').next().unwrap()));
            if self.no_net.iter().any(|n| url.contains(n)) {
                return Err(ApiError::new(msg::http_offline()));
            }
            std::fs::write(to, if self.zip.is_empty() { url.as_bytes() } else { &self.zip })?;
            Ok(on(5, Some(5)))
        }
        fn prove(&self, file: &Path, _: Proof, _: OnBytes) -> Res<Text> {
            let from = String::from_utf8_lossy(&std::fs::read(file)?).into_owned();
            if self.bad_file.iter().any(|b| from.contains(b)) {
                return Err(ApiError::new(msg::comp_wrong_file()));
            }
            Ok(Text::plain("proved"))
        }
        fn has_winget(&self) -> bool {
            self.winget
        }
        fn install(&self, i: &Item, file: Option<&Path>, _: Proof, _: &mut dyn FnMut(Text)) -> Res<Outcome> {
            self.note(format!("run {:?}{}", i.id, if file.is_some() { "" } else { " with winget" }));
            Ok(Outcome { restart: false, ours: file.is_some() })
        }
        fn install_as_admin(&self, _: &Path, batch: &[(Id, Proof)], on: &mut dyn FnMut(Report) -> bool) -> Res<()> {
            self.note(format!("prompt {:?}", batch.iter().map(|b| b.0).collect::<Vec<_>>()));
            if self.refuses {
                return Err(ApiError::new(msg::elevation_cancelled()));
            }
            on(Report::Ready);
            for (id, _) in batch {
                if !on(Report::Start { id: *id }) {
                    break;
                }
                on(Report::End { id: *id, restart: *id == Id::Vcredist, ours: true, error: None });
            }
            Ok(())
        }
        fn look(&self, id: Id) -> Found {
            let receipts = self.receipts.lock();
            match (self.stuck.filter(|s| s.0 == id), receipts.iter().find(|r| r.0 == id)) {
                (Some((_, version)), _) => Found::new(State::Outdated, Some(version.into())),
                (_, Some((.., true))) => Found::new(State::Restart, None),
                (_, Some(_)) if !self.absent.contains(&id) => Found::new(State::Installed, None),
                _ => Found::new(State::Missing, None),
            }
        }
        fn remember(&self, id: Id, asset: Option<&str>, restart: bool) {
            self.receipts.lock().push((id, asset.map(Into::into), restart));
        }
        fn starts(&self, _: &Path) -> Res<()> {
            if self.broken_engine {
                Err(ApiError::new(msg::comp_engine_broken()))
            } else {
                Ok(())
            }
        }
    }

    fn go(f: &Fake, tag: &str, orders: Vec<Order>) -> (Vec<(Id, Step)>, Job, PathBuf, HashSet<Id>) {
        let dir = temp_dir(&format!("components-{tag}"));
        let w = Worker::<Job>::default();
        w.update(|j| *j = start(&orders));
        let ready = Mutex::new(HashSet::new());
        run(f, &w, &dir, orders, &|id| {
            ready.lock().insert(id);
        });
        let job = w.get();
        (job.tasks.iter().map(|t| (t.id, t.step)).collect(), job, dir, ready.into_inner())
    }

    const ALL: [Id; 3] = [Id::Pawnio, Id::Vcredist, Id::Openrgb];

    #[test]
    fn windows_asks_only_once_for_everything() {
        let f = Fake::default();
        let orders = [Id::Webview2].into_iter().chain(ALL).map(Order::Setup).collect();
        let (steps, job, dir, ready) = go(&f, "once", orders);
        assert!(steps.iter().all(|s| s.1 == Step::Done), "{steps:?}");
        let did = f.did.into_inner();
        assert_eq!(did.iter().filter(|d| d.starts_with("prompt")).count(), 1);
        // The three are asked together, and only then comes what doesn't need the prompt.
        assert_eq!(did[3], "prompt [Pawnio, Vcredist, Openrgb]");
        assert_eq!(did[5], "run Webview2");
        assert_eq!(job.tasks.iter().filter(|t| t.restart).count(), 1);
        assert_eq!(ready.len(), 4);
        assert!(!dir.join("downloads").exists(), "the installers were left behind");
    }

    #[test]
    fn in_full_mode_nothing_is_asked() {
        let f = Fake { elevated: true, ..Default::default() };
        let (steps, ..) = go(&f, "full", ALL.map(Order::Setup).to_vec());
        assert!(steps.iter().all(|s| s.1 == Step::Done));
        assert!(f.did.into_inner().iter().all(|d| !d.starts_with("prompt")));
    }

    #[test]
    fn a_refusal_or_a_failure_does_not_stop_the_others() {
        let f = Fake { refuses: true, ..Default::default() };
        let orders = vec![Order::Setup(Id::Pawnio), Order::Setup(Id::Webview2)];
        let (steps, job, dir, _) = go(&f, "refused", orders);
        assert_eq!(steps, [(Id::Pawnio, Step::Failed), (Id::Webview2, Step::Done)]);
        assert_eq!(job.tasks[0].error, Some(msg::elevation_cancelled()));
        // The next attempt doesn't download again.
        assert!(dir.join(r"downloads").join("PawnIO_setup.exe").exists());

        let f = Fake { no_net: vec!["PawnIO", "aka.ms"], absent: vec![Id::Openrgb], ..Default::default() };
        let (steps, job, ..) = go(&f, "failures", ALL.map(Order::Setup).to_vec());
        assert!(steps.iter().all(|s| s.1 == Step::Failed), "{steps:?}");
        assert_eq!(job.tasks[0].error, Some(msg::http_offline()));
        assert_eq!(job.tasks[2].error, Some(msg::comp_not_found()));
    }

    #[test]
    fn the_wrong_file_is_deleted_and_the_next_source_is_tried() {
        let f = Fake { bad_file: vec!["latest/download"], ..Default::default() };
        let (steps, job, ..) = go(&f, "wrong", vec![Order::Setup(Id::Pawnio)]);
        assert_eq!(steps, [(Id::Pawnio, Step::Done)]);
        assert!(job.tasks[0].log.contains(&msg::comp_wrong_file()));

        let f = Fake { bad_file: vec!["PawnIO"], ..Default::default() };
        let (steps, _, dir, ready) = go(&f, "wrong-all", vec![Order::Setup(Id::Pawnio)]);
        assert_eq!(steps, [(Id::Pawnio, Step::Failed)]);
        assert!(ready.is_empty() && !dir.join("downloads").join("PawnIO_setup.exe").exists());
        assert!(f.did.into_inner().iter().all(|d| !d.starts_with("run") && !d.starts_with("prompt")));
    }

    #[test]
    fn winget_takes_over_when_the_download_fails() {
        let f = Fake { elevated: true, winget: true, no_net: vec!["http"], ..Default::default() };
        let (steps, ..) = go(&f, "winget", vec![Order::Setup(Id::Pawnio), Order::Setup(Id::Sensors)]);
        // .NET isn't there.
        assert_eq!(steps, [(Id::Pawnio, Step::Done), (Id::Sensors, Step::Failed)]);
        assert!(f.did.into_inner().contains(&"run Pawnio with winget".to_string()));
    }

    #[test]
    fn everything_installed_leaves_a_receipt() {
        let f = Fake { winget: true, no_net: vec!["aka.ms"], ..Default::default() };
        let orders = vec![Order::Setup(Id::Pawnio), Order::Setup(Id::Webview2)];
        go(&f, "receipts", orders);
        let of = |text: &str| signature::sha256(text.as_bytes(), |_| true).unwrap();
        let url = |id: Id| setup(id).unwrap().sources[0].url;
        // The hash is the one of the file that ran, whoever proved it.
        let expected = [(Id::Pawnio, of(url(Id::Pawnio)), false), (Id::Webview2, of(url(Id::Webview2)), false)];
        assert_eq!(*f.receipts.lock(), expected);

        // Nobody knows which file winget used, and a restart that is pending is written down.
        let f = Fake { elevated: true, winget: true, no_net: vec!["http"], ..Default::default() };
        go(&f, "receipts-winget", vec![Order::Setup(Id::Pawnio)]);
        assert_eq!(*f.receipts.lock(), [(Id::Pawnio, None, false)]);
        let f = Fake::default();
        let (steps, job, ..) = go(&f, "receipts-restart", vec![Order::Setup(Id::Vcredist)]);
        assert_eq!((steps[0].1, job.tasks[0].restart, f.receipts.lock()[0].2), (Step::Done, true, true));
    }

    #[test]
    fn an_update_that_changes_nothing_is_a_failure_and_not_a_success() {
        let f = Fake { stuck: Some((Id::Vcredist, "14.38")), ..Default::default() };
        let (steps, job, ..) = go(&f, "still-old", vec![Order::Setup(Id::Vcredist)]);
        assert_eq!(steps, [(Id::Vcredist, Step::Failed)]);
        assert_eq!(job.tasks[0].error, Some(msg::comp_still_old("14.38")));
    }

    #[test]
    fn a_failed_update_does_not_install_the_same_version_again() {
        let package = |file: &str| Package { file: file.into(), sha256: "f".repeat(64), bytes: 1 };
        let new = || vec![Order::Newer(Id::Openrgb, "https://x/release_1.2.msi".into(), package("o.msi"))];
        let f = Fake { stuck: Some((Id::Openrgb, "1.1.0")), no_net: vec!["release_1.2"], ..Default::default() };
        let (steps, job, ..) = go(&f, "same-again", new());
        assert_eq!(steps, [(Id::Openrgb, Step::Failed)]);
        assert_eq!(job.tasks[0].error, Some(msg::http_offline()));
        assert_eq!(f.did.into_inner(), ["get release_1.2.msi"]);
        // Without any version here, the one in the catalog is better than nothing.
        let f = Fake { no_net: vec!["release_1.2"], ..Default::default() };
        let (steps, ..) = go(&f, "older-first", new());
        assert_eq!(steps, [(Id::Openrgb, Step::Done)]);
    }

    #[test]
    fn canceling_leaves_the_rest_as_canceled() {
        struct Stops(Fake, &'static Worker<Job>);
        impl Hands for Stops {
            fn elevated(&self) -> bool {
                false
            }
            fn download(&self, url: &str, to: &Path, on: OnBytes) -> Res<bool> {
                if url.contains("aka.ms") {
                    self.1.stop();
                }
                self.0.download(url, to, on)
            }
            fn prove(&self, f: &Path, p: Proof, on: OnBytes) -> Res<Text> {
                self.0.prove(f, p, on)
            }
            fn has_winget(&self) -> bool {
                false
            }
            fn install(&self, _: &Item, _: Option<&Path>, _: Proof, _: &mut dyn FnMut(Text)) -> Res<Outcome> {
                unreachable!()
            }
            fn install_as_admin(&self, _: &Path, _: &[(Id, Proof)], _: &mut dyn FnMut(Report) -> bool) -> Res<()> {
                unreachable!("canceled before the prompt")
            }
            fn look(&self, id: Id) -> Found {
                self.0.look(id)
            }
            fn remember(&self, _: Id, _: Option<&str>, _: bool) {
                unreachable!("nothing was installed")
            }
            fn starts(&self, _: &Path) -> Res<()> {
                Ok(())
            }
        }
        static W: std::sync::LazyLock<Worker<Job>> = std::sync::LazyLock::new(Default::default);
        let orders = ALL.map(Order::Setup).to_vec();
        W.update(|j| *j = start(&orders));
        run(&Stops(Fake::default(), &W), &W, &temp_dir("components-cancel"), orders, &|_| {});
        assert!(W.get().tasks.iter().all(|t| t.step == Step::Canceled && t.error.is_none()));
    }

    fn engine(tag: &str) -> Engine {
        let p = |f: &str| Package { file: f.into(), sha256: "0".repeat(64), bytes: 1 };
        Engine { tag: tag.into(), backend: Backend::Cpu, from: "https://x".into(), packages: vec![p("a.zip")] }
    }

    #[test]
    fn the_engine_gets_a_folder_of_its_own() {
        let zip = pack(&[(SERVER, b"MZ"), ("ggml.dll", &[7; 5000])]);
        let f = Fake { zip: zip.clone(), ..Default::default() };
        let (steps, job, dir, _) = go(&f, "engine", vec![Order::Engine(engine("b7"))]);
        assert_eq!(steps, [(Id::Llama, Step::Done)], "{:?}", job.tasks[0]);
        let home = dir.join("llama").join("b7-cpu");
        assert_eq!(std::fs::read(home.join("ggml.dll")).unwrap(), [7; 5000]);
        let local = dir.parent().unwrap().into();
        let paths = crate::core::paths::Paths { local, ..crate::core::paths::Paths::at(dir.clone()) };
        assert_ne!(runtime::folder(&paths), dir);
        assert!(!dir.join("downloads").exists());
        assert_eq!(std::fs::read_dir(dir.join("llama")).unwrap().count(), 1);

        // It doesn't start: nothing is left, and the build that worked stays.
        let f = Fake { zip, broken_engine: true, ..Default::default() };
        let dir = temp_dir("components-engine-broken");
        let old = dir.join("llama").join("b6-cpu");
        std::fs::create_dir_all(&old).unwrap();
        sign(&old, "b6", Backend::Cpu, 1).unwrap();
        let w = Worker::<Job>::default();
        let orders = vec![Order::Engine(engine("b7"))];
        w.update(|j| *j = start(&orders));
        run(&f, &w, &dir, orders, &|_| {});
        assert_eq!(w.get().tasks[0].error, Some(msg::comp_engine_broken()));
        assert!(old.exists() && !dir.join("llama").join("b7-cpu").exists());
    }

    #[test]
    fn an_update_takes_the_place_of_the_old_build() {
        let dir = temp_dir("components-engine-update");
        let build = |tag: &str, backend, name: &str| {
            let home = dir.join("llama").join(name);
            std::fs::create_dir_all(&home).unwrap();
            std::fs::write(home.join(SERVER), b"MZ").unwrap();
            sign(&home, tag, backend, 1).unwrap();
            home
        };
        let (old, other) = (build("b6", Backend::Cpu, "b6-cpu"), build("b6", Backend::Vulkan, "b6-vulkan"));
        let newer = build("b8", Backend::Cpu, "b8-cpu");
        let f = Fake { zip: pack(&[(SERVER, b"MZ")]), ..Default::default() };
        let w = Worker::<Job>::default();
        let orders = vec![Order::Engine(engine("b7"))];
        w.update(|j| *j = start(&orders));
        run(&f, &w, &dir, orders, &|_| {});
        assert_eq!(w.get().tasks[0].error, None);
        assert!(dir.join("llama").join("b7-cpu").exists() && !old.exists());
        assert!(other.exists() && newer.exists(), "only the older ones of the same type leave");
    }
}
