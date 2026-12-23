//! Jogos instalados em todas as lojas: tamanho real, saves e limpeza de logs e caches.

mod saves;
mod stores;
mod vdf;

use crate::core::scan::Progress;
use crate::core::win::{process_path, processes, shell_run};
use crate::core::wipe::Freed;
use crate::core::worker::{Status, Worker};
use crate::core::{ApiError, Ctx, Res};
use parking_lot::Mutex;
use saves::Homes;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
pub use stores::Game;

/// Última lista montada. Detalhes e limpeza só aceitam jogos que estão nela.
static GAMES: Mutex<Vec<Game>> = Mutex::new(Vec::new());
static SIZES: LazyLock<Worker<Sizes>> = LazyLock::new(Worker::default);

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Size {
    bytes: u64,
    files: u64,
    /// Parte do total que está na Oficina Steam.
    workshop: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Sizes {
    /// Tamanho medido de cada jogo, pelo id.
    sizes: BTreeMap<String, Size>,
    /// Jogo sendo medido agora.
    current: Option<String>,
}

pub fn list(_: &Arc<Ctx>, _: ()) -> Res<Vec<Game>> {
    let l = stores::all();
    *GAMES.lock() = l.clone();
    Ok(l)
}

/// Lista usada por outros módulos, sem refazer a busca a cada chamada.
pub fn games() -> Vec<Game> {
    let mut g = GAMES.lock();
    if g.is_empty() {
        *g = stores::all();
    }
    g.clone()
}

#[derive(Deserialize)]
pub struct MeasureArgs {
    /// Mede de novo todos os jogos, mesmo os já medidos.
    #[serde(default)]
    force: bool,
}

/// Mede no disco a pasta de cada jogo que ainda não tem medida.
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
    games().into_iter().find(|g| g.id == id).ok_or_else(|| ApiError::invalid("Este jogo não está mais instalado."))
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
    /// Itens escolhidos, como vieram em `detail`.
    items: Vec<String>,
}

pub fn clean(_: &Arc<Ctx>, a: CleanArgs) -> Res<Freed> {
    let g = find(&a.id)?;
    if is_running(&g) {
        return Err(ApiError::new(format!("Feche {} antes de limpar.", g.name)));
    }
    let freed = saves::clean(&saves::junk(&g, &Homes::real()), &a.items);
    // O tamanho mudou: a próxima medição inclui este jogo.
    SIZES.update(|s| {
        s.sizes.remove(&g.id);
    });
    Ok(freed)
}

/// Inicia pela loja. Quando ela não informa como, abre o programa do jogo, que chama a loja se precisar.
pub fn launch(_: &Arc<Ctx>, a: IdArgs) -> Res<()> {
    let g = find(&a.id)?;
    let target = g
        .launch
        .clone()
        .or_else(|| saves::executables(&g).first().map(|p| p.to_string_lossy().into_owned()))
        .ok_or_else(|| ApiError::unsupported("Não achei o programa que inicia este jogo. Abra pela loja."))?;
    shell_run(&target, &g.launch_args)
}
