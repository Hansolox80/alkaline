//! Optional components and drivers: what each one unlocks, whether it's here, and a one-click install.
//!
//! Nothing is downloaded without a click, everything comes from the official page of whoever makes it, and no file runs
//! without a proof of origin. The installers register their own uninstallers in Windows, and there is no previous value to
//! give back: that's why they don't go through `core::rollback`.

mod catalog;
mod detect;
mod elevated;
mod install;
mod online;
mod receipt;
mod version;

pub use elevated::{main as elevated_main, FLAG as ELEVATED};

use crate::core::child::Child;
use crate::core::runtime::{self, Backend, Build};
use crate::core::win::now_ms;
use crate::core::worker::{self, Worker};
use crate::core::{ai_programs, signature, win, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use catalog::{Id, Item, Proof, ITEMS};
use detect::{Found, State};
use elevated::Report;
use install::{Engine, Hands, Job, OnBytes, Order, Outcome};
use online::Online;
use parking_lot::Mutex;
use receipt::Receipt;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

const RELEASES: &str = "https://github.com/Hansolox80/alkaline/releases";
/// The screen asks several times a second during an installation.
const FRESH: Duration = Duration::from_secs(5);

static JOB: LazyLock<Worker<Job>> = LazyLock::new(Default::default);
static ONLINE: LazyLock<Mutex<Online>> = LazyLock::new(Default::default);
static ROWS: Mutex<Option<(Instant, Vec<Row>)>> = Mutex::new(None);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    id: Id,
    name: &'static str,
    state: State,
    version: Option<String>,
    /// Newest version known, only when it's worth showing.
    latest: Option<String>,
    pending: bool,
    /// Size of the download.
    bytes: u64,
    admin: bool,
    note: Option<Text>,
    page: &'static str,
    /// What the button installs, for the AI engine.
    #[serde(skip_serializing_if = "Option::is_none")]
    backend: Option<Backend>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    builds: Vec<Build>,
}

#[derive(Serialize)]
pub struct Status {
    #[serde(flatten)]
    job: worker::Status<Job>,
    items: Vec<Row>,
    online: Online,
}

/// The build of the AI engine that fits this PC.
fn best() -> Backend {
    runtime::best(&runtime::cards(), runtime::vulkan_loader().is_some())
}

fn row(ctx: &Ctx, item: &Item, online: &Online) -> Row {
    let found = detect::look(ctx, item.id, online);
    let engine = (item.id == Id::Llama).then(|| engine(best(), online));
    let bytes = match &engine {
        Some(e) => e.packages.iter().map(|p| p.bytes).sum(),
        None => item.setup.as_ref().map_or(0, |s| s.bytes),
    };
    Row {
        id: item.id,
        name: item.name,
        latest: match &engine {
            _ if found.state != State::Outdated => None,
            Some(e) => Some(e.tag.clone()),
            None => detect::newest(item.id, online, Backend::Cpu).map(|n| version::plain(&n.tag)),
        },
        state: found.state,
        version: found.version,
        pending: found.pending,
        bytes,
        admin: item.setup.as_ref().is_some_and(|s| s.admin),
        note: found.note,
        page: if found.state == State::Blocked { RELEASES } else { item.page },
        builds: if engine.is_some() { runtime::builds(&ctx.paths) } else { vec![] },
        backend: engine.map(|e| e.backend),
    }
}

fn rows(ctx: &Ctx) -> Vec<Row> {
    let mut saved = ROWS.lock();
    if let Some((at, rows)) = &*saved {
        if at.elapsed() < FRESH {
            return rows.clone();
        }
    }
    let online = ONLINE.lock().clone();
    let rows: Vec<Row> = ITEMS.iter().map(|i| row(ctx, i, &online)).collect();
    *saved = Some((Instant::now(), rows.clone()));
    rows
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let job = JOB.status();
    Ok(Status { job, items: rows(ctx), online: ONLINE.lock().clone() })
}

/// Looks at this PC again and asks the official pages for newer versions. Without internet, the first part still counts.
pub fn check(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let mut seen = online::ask(now_ms());
    {
        let mut last = ONLINE.lock();
        // What was already known doesn't go away because the connection failed.
        seen.llama = seen.llama.or(last.llama.take());
        seen.openrgb = seen.openrgb.or(last.openrgb.take());
        seen.pawnio = seen.pawnio.or(last.pawnio.take());
        *last = seen;
    }
    ROWS.lock().take();
    status(ctx, ())
}

#[derive(Deserialize)]
pub struct InstallArgs {
    ids: Vec<Id>,
    /// Another build of the AI engine, instead of the one that fits this PC.
    backend: Option<Backend>,
}

/// The newest build known that can be checked: the one the pages told about or the one in the catalog.
fn engine(backend: Backend, online: &Online) -> Engine {
    let newer = online.llama.as_ref().and_then(|r| Some((r.tag.clone(), r.of(backend)?)));
    let (tag, packages) = newer.unwrap_or_else(|| (catalog::LLAMA.into(), catalog::llama_packages(backend)));
    Engine { tag, backend, from: catalog::LLAMA_FILES.into(), packages }
}

fn orders(a: &InstallArgs, online: &Online) -> Vec<Order> {
    let mut out: Vec<Order> = vec![];
    for id in &a.ids {
        if out.iter().any(|o| o.id() == *id) {
            continue;
        }
        out.push(match (id, &online.openrgb) {
            (Id::Llama, _) => Order::Engine(engine(a.backend.unwrap_or_else(best), online)),
            (Id::Openrgb, Some(n)) => Order::Newer(*id, n.url.clone(), n.package.clone()),
            _ => Order::Setup(*id),
        });
    }
    out
}

pub fn install(ctx: &Arc<Ctx>, a: InstallArgs) -> Res<()> {
    if JOB.is_running() {
        return Err(ApiError::new(msg::comp_running()));
    }
    let blocked = |id: &Id| rows(ctx).iter().any(|r| r.id == *id && r.state == State::Blocked);
    if a.ids.is_empty() || a.ids.iter().any(blocked) {
        return Err(ApiError::invalid(msg::comp_not_here()));
    }
    let orders = orders(&a, &ONLINE.lock());
    let ctx = ctx.clone();
    JOB.start("components", install::start(&orders), move |w| {
        let folder = runtime::folder(&ctx.paths);
        let hands = Windows { ctx: &ctx };
        install::run(&hands, w, &folder, orders, &|id| reload(&ctx, id));
        ROWS.lock().take();
    })
}

pub fn stop(_: &Arc<Ctx>, _: ()) -> Res<()> {
    JOB.stop();
    Ok(())
}

#[derive(Deserialize)]
pub struct RemoveArgs {
    tag: String,
    backend: Backend,
}

/// Deletes a build of the AI engine that alkaline downloaded.
pub fn remove(ctx: &Arc<Ctx>, a: RemoveArgs) -> Res<Status> {
    if JOB.is_running() {
        return Err(ApiError::new(msg::comp_running()));
    }
    let build = runtime::builds(&ctx.paths).into_iter().find(|b| b.tag == a.tag && b.backend == a.backend);
    let Some(build) = build else { return Err(ApiError::invalid(msg::comp_not_here())) };
    if runtime::in_use(&build) {
        return Err(ApiError::new(msg::comp_engine_in_use()));
    }
    std::fs::remove_dir_all(&build.dir)?;
    ROWS.lock().take();
    ai_programs::changed();
    status(ctx, ())
}

/// What was just installed starts to count right away, without opening the app again.
fn reload(ctx: &Ctx, id: Id) {
    ROWS.lock().take();
    ai_programs::changed();
    if matches!(id, Id::Pawnio | Id::Sensors) && ctx.elevated {
        ctx.hub.reload_sidecar();
    }
}

pub fn shutdown() {
    JOB.stop_and_wait(Duration::from_secs(3));
}

/// Checks a file against its proof and says which one it passed.
fn prove(file: &Path, proof: Proof, on: OnBytes) -> Res<Text> {
    let signed = |name: &str| {
        let ok = signature::signer(file).is_some_and(|s| s == name);
        ok.then(|| msg::comp_log_signed(name))
    };
    let mut hashed = |expected: &str| -> Res<Option<Text>> {
        let hash = signature::sha256(std::fs::File::open(file)?, |n| on(n, None))?;
        Ok(hash.filter(|h| h == expected).map(msg::comp_log_hash))
    };
    let proved = match &proof {
        Proof::Signed(name) => signed(name),
        Proof::Sha256(hash) => hashed(hash)?,
        Proof::Either(hash, name) => hashed(hash)?.or_else(|| signed(name)),
    };
    proved.ok_or_else(|| ApiError { code: "wrong_file", message: msg::comp_wrong_file() })
}

/// The release that a file came from. `None` for a file newer than what alkaline knows, signed by its author.
fn tag_of(id: Id, asset: &str, online: &Online, engines: &[Build]) -> Option<String> {
    if id == Id::Llama {
        return engines.iter().max_by_key(|b| b.dir.metadata().and_then(|m| m.modified()).ok()).map(|b| b.tag.clone());
    }
    let new = detect::newest(id, online, Backend::Cpu).filter(|n| n.sha256.as_deref() == Some(asset));
    let ours = || catalog::item(id).tag.filter(|_| catalog::item(id).sha256() == Some(asset)).map(str::to_string);
    new.map(|n| n.tag).or_else(ours)
}

struct Windows<'a> {
    ctx: &'a Ctx,
}

impl Hands for Windows<'_> {
    fn elevated(&self) -> bool {
        self.ctx.elevated
    }

    fn prove(&self, file: &Path, proof: Proof, on: OnBytes) -> Res<Text> {
        prove(file, proof, on)
    }

    fn has_winget(&self) -> bool {
        elevated::winget().is_some() || !self.ctx.elevated
    }

    fn install(&self, item: &Item, file: Option<&Path>, proof: Proof, say: &mut dyn FnMut(Text)) -> Res<Outcome> {
        elevated::install(item, file, &[proof], say)
    }

    fn install_as_admin(&self, folder: &Path, batch: &[(Id, Proof)], on: &mut dyn FnMut(Report) -> bool) -> Res<()> {
        elevated::ask(folder, batch, on)
    }

    fn look(&self, id: Id) -> Found {
        let online = ONLINE.lock().clone();
        detect::look(self.ctx, id, &online)
    }

    fn remember(&self, id: Id, asset: Option<&str>, restart: bool) {
        let online = ONLINE.lock().clone();
        let tag = asset.and_then(|a| tag_of(id, a, &online, &runtime::builds(&self.ctx.paths)));
        let file = detect::file(self.ctx, id);
        let mut r = Receipt::new(id, tag.as_deref(), asset, file.as_deref(), now_ms());
        r.restart = restart.then(win::boot_id);
        // Without it, the versions that the programs declare are what is left to compare.
        let _ = receipt::save(&self.ctx.paths, &r);
    }

    fn starts(&self, dir: &Path) -> Res<()> {
        // Without Administrator rights, as whenever it opens. The first time, the antivirus reads every file.
        let engine = Child::start(&dir.join(runtime::SERVER), &["--version".into()], &[], |_| {})?;
        engine.wait(Duration::from_secs(90));
        match engine.exit_code() {
            Some(0) => Ok(()),
            _ => Err(ApiError::new(msg::comp_engine_broken())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};

    fn ctx(tag: &str) -> Arc<Ctx> {
        Ctx::new(Paths::at(temp_dir(tag)))
    }

    #[test]
    fn every_component_has_a_line() {
        let ctx = ctx("components-list");
        let s = status(&ctx, ()).unwrap();
        assert_eq!(s.items.len(), 7);
        assert!(!s.job.running && s.online.checked_ms.is_none());
        let engine = &s.items[2];
        // With Ollama or another program like it on this PC, it's optional.
        let alone = ai_programs::engines(&ai_programs::recent(&ctx)).is_empty();
        assert_eq!((engine.id, engine.state, engine.pending), (Id::Llama, State::Missing, alone));
        assert!(engine.backend.is_some() && engine.bytes > 20_000_000);
        // What can't be installed from here doesn't enter the queue.
        assert!(install(&ctx, InstallArgs { ids: vec![], backend: None }).is_err());
    }

    #[test]
    fn a_newer_version_seen_online_is_the_one_installed() {
        let package = |file: &str| catalog::Package { file: file.into(), sha256: "a".repeat(64), bytes: 9 };
        let args = |ids: &[Id]| InstallArgs { ids: ids.to_vec(), backend: Some(Backend::Cpu) };
        let online = Online {
            llama: Some(online::Release {
                tag: "b99999".into(),
                packages: vec![package("llama-b99999-bin-win-cpu-x64.zip")],
            }),
            openrgb: Some(online::Newer { tag: "release_1.2".into(), url: "u".into(), package: package("o.msi") }),
            ..Default::default()
        };
        let got = orders(&args(&[Id::Llama, Id::Openrgb, Id::Llama, Id::Vcredist]), &online);
        assert_eq!(got.len(), 3);
        assert!(matches!(&got[0], Order::Engine(e) if e.tag == "b99999" && e.packages.len() == 1));
        assert!(matches!(&got[1], Order::Newer(Id::Openrgb, ..)));
        assert_eq!(got[2], Order::Setup(Id::Vcredist));
        // A build without all its hashes stays out, and the one from the catalog is used.
        assert_eq!(engine(Backend::Vulkan, &online).tag, catalog::LLAMA);
    }

    #[test]
    fn a_file_needs_the_right_proof() {
        let f = temp_dir("components-proof").join("a.bin");
        std::fs::write(&f, b"abc").unwrap();
        const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let ok = |p: Proof| prove(&f, p, &mut |_, _| true).is_ok();
        assert!(ok(Proof::sha256(ABC)) && ok(Proof::Either(ABC, "nobody")));
        assert!(!ok(Proof::sha256(&"0".repeat(64))) && !ok(Proof::Signed("Microsoft Corporation")));
        // Stopping halfway proves nothing.
        assert!(prove(&f, Proof::sha256(ABC), &mut |_, _| false).is_err());
    }

    /// Downloads each installer from each address and checks its proof. None of them runs.
    #[test]
    #[ignore = "uses the internet and needs a real Windows"]
    fn every_installer_is_the_official_one() {
        let dir = temp_dir("components-official");
        let mut wrong = vec![];
        for (item, setup) in catalog::ITEMS.iter().filter_map(|i| Some((i, i.setup.as_ref()?))) {
            for (n, source) in setup.sources.iter().enumerate() {
                let to = dir.join(format!("{n}-{}", setup.file));
                let r = crate::core::download::file(source.url, &to, 1 << 30, &mut |_, _| true)
                    .and_then(|_| prove(&to, source.proof.clone(), &mut |_, _| true));
                let bytes = to.metadata().map_or(0, |m| m.len());
                println!("{:?} {} | {bytes} bytes | {:?} | {r:?}", item.id, source.url, signature::signer(&to));
                if r.is_err() {
                    wrong.push(source.url);
                }
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn removes_only_builds_of_its_own() {
        let ctx = ctx("components-remove");
        let dir = runtime::llama_folder(&ctx.paths).join("b1-cpu");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(runtime::SERVER), b"MZ").unwrap();
        runtime::sign(&dir, "b1", Backend::Cpu, 2).unwrap();
        assert!(remove(&ctx, RemoveArgs { tag: r"..\..".into(), backend: Backend::Cpu }).is_err());
        assert!(dir.exists());
        remove(&ctx, RemoveArgs { tag: "b1".into(), backend: Backend::Cpu }).unwrap();
        assert!(!dir.exists());
    }

    #[test]
    fn the_programs_are_looked_for_again_after_an_engine_comes_or_goes() {
        let ctx = ctx("components-recent");
        let dir = runtime::llama_folder(&ctx.paths).join("b1-cpu");
        let listed = || {
            let ours = |p: &ai_programs::Program| p.path.as_deref().is_some_and(|p| Path::new(p).starts_with(&dir));
            ai_programs::recent(&ctx).iter().any(ours)
        };
        // The list is one for the whole process, and other tests ask for it as well.
        let put = || {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(runtime::SERVER), b"MZ").unwrap();
            runtime::sign(&dir, "b1", Backend::Cpu, 2).unwrap();
            assert!((0..50).any(|_| {
                ai_programs::changed();
                listed()
            }));
        };
        put();
        remove(&ctx, RemoveArgs { tag: "b1".into(), backend: Backend::Cpu }).unwrap();
        assert!(!listed(), "still there after it was removed");
        put();
        std::fs::remove_dir_all(&dir).unwrap();
        reload(&ctx, Id::Llama);
        assert!(!listed(), "an old list after an installation");
    }
}
