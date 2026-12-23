//! Games installed in every store: real size, saves, and cleanup of logs and caches.

mod saves;
mod stores;
mod vdf;

use crate::core::scan::Progress;
use crate::core::win::{process_path, processes, shell_run};
use crate::core::wipe::Freed;
use crate::core::worker::{Status, Worker};
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::msg;
use parking_lot::Mutex;
use saves::Homes;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
pub use stores::Game;

/// Last list built. Details and cleanup only accept games that are in it.
static GAMES: Mutex<Vec<Game>> = Mutex::new(Vec::new());
static SIZES: LazyLock<Worker<Sizes>> = LazyLock::new(Worker::default);

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Size {
    bytes: u64,
    files: u64,
    /// Part of the total that is in the Steam Workshop.
    workshop: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Sizes {
    /// Measured size of each game, by id.
    sizes: BTreeMap<String, Size>,
    /// Game being measured now.
    current: Option<String>,
}

pub fn list(_: &Arc<Ctx>, _: ()) -> Res<Vec<Game>> {
    let l = stores::all();
    *GAMES.lock() = l.clone();
    Ok(l)
}

/// List used by other modules, without searching again on every call.
pub fn games() -> Vec<Game> {
    let mut g = GAMES.lock();
    if g.is_empty() {
        *g = stores::all();
    }
    g.clone()
}

#[derive(Deserialize)]
pub struct MeasureArgs {
    /// Measures all the games again, even the ones already measured.
    #[serde(default)]
    force: bool,
}

/// Measures on disk the folder of each game that has no measurement yet.
pub fn measure(_: &Arc<Ctx>, a: Option<MeasureArgs>) -> Res<Status<Sizes>> {
    let games = games();
    let mut old = SIZES.get();
    old.sizes.retain(|id, _| !a.as_ref().is_some_and(|a| a.force) && games.iter().any(|g| g.id == *id));
    let todo: Vec<Game> = games.into_iter().filter(|g| !old.sizes.contains_key(&g.id)).collect();
    if !todo.is_empty() && !SIZES.is_running() {
        SIZES.start("jogos-tamanho", old, move |w| {
            let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(6);
            for g in todo {
                w.update(|s| s.current = Some(g.name.clone()));
                let measure = |p: &Path| saves::folder_size(p, threads, &Progress::default(), w.cancel_flag());
                let extra = g.workshop().map_or(Some((0, 0)), |p| measure(&p));
                if let (Some((bytes, files)), Some((workshop, more))) = (measure(&g.path), extra) {
                    let size = Size { bytes: bytes + workshop, files: files + more, workshop };
                    w.update(|s| s.sizes.insert(g.id.clone(), size));
                }
                if w.cancelled() {
                    break;
                }
            }
            w.update(|s| s.current = None);
        })?;
    }
    Ok(SIZES.status())
}

pub fn status(_: &Arc<Ctx>, _: ()) -> Res<Status<Sizes>> {
    Ok(SIZES.status())
}

pub fn stop(_: &Arc<Ctx>, _: ()) -> Res<Status<Sizes>> {
    SIZES.stop();
    Ok(SIZES.status())
}

pub fn shutdown() {
    SIZES.stop();
}

#[derive(Deserialize)]
pub struct IdArgs {
    id: String,
}

fn find(id: &str) -> Res<Game> {
    games().into_iter().find(|g| g.id == id).ok_or_else(|| ApiError::invalid(msg::library_gone()))
}

#[derive(Serialize)]
pub struct Detail {
    saves: Vec<saves::Place>,
    junk: Vec<saves::Junk>,
    executables: Vec<PathBuf>,
    running: bool,
}

pub fn detail(_: &Arc<Ctx>, a: IdArgs) -> Res<Detail> {
    let g = find(&a.id)?;
    let h = Homes::real();
    Ok(Detail {
        saves: saves::find(&g, &h),
        junk: saves::junk(&g, &h),
        executables: saves::executables(&g),
        running: is_running(&g),
    })
}

fn is_running(g: &Game) -> bool {
    let root = format!("{}\\", g.path.to_string_lossy().trim_end_matches('\\').to_lowercase());
    processes().iter().any(|p| process_path(p.pid).is_some_and(|p| p.to_lowercase().starts_with(&root)))
}

#[derive(Deserialize)]
pub struct CleanArgs {
    id: String,
    /// Chosen items, as they came in `detail`.
    items: Vec<String>,
}

pub fn clean(_: &Arc<Ctx>, a: CleanArgs) -> Res<Freed> {
    let g = find(&a.id)?;
    if is_running(&g) {
        return Err(ApiError::new(msg::library_running(g.name)));
    }
    let freed = saves::clean(&saves::junk(&g, &Homes::real()), &a.items);
    // The size changed: the next measurement includes this game.
    SIZES.update(|s| {
        s.sizes.remove(&g.id);
    });
    Ok(freed)
}

/// Starts it through the store. When the store doesn't say how, opens the game's program, which calls the store if it
/// needs to.
pub fn launch(_: &Arc<Ctx>, a: IdArgs) -> Res<()> {
    let g = find(&a.id)?;
    let target = g
        .launch
        .clone()
        .or_else(|| saves::executables(&g).first().map(|p| p.to_string_lossy().into_owned()))
        .ok_or_else(|| ApiError::unsupported(msg::library_no_program()))?;
    shell_run(&target, &g.launch_args)
}
