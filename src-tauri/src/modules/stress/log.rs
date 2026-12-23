//! Histórico de testes com aprovação ou reprovação, em `stress.json`.

use super::{Peak, StartArgs, State};
use crate::core::load::Kind;
use crate::core::outcome::End;
use crate::core::paths::{read_json, write_json};
use crate::core::{Ctx, Res};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

const FILE: &str = "stress.json";
const KEEP: usize = 60;
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub ts: u64,
    pub cpu: bool,
    pub gpu: bool,
    pub kind: Kind,
    /// Duração pedida em segundos; `0` = livre.
    pub planned: u32,
    pub elapsed: f64,
    pub peak: Peak,
    pub end: End,
}

impl Entry {
    pub fn of(ts: u64, a: &StartArgs, s: &State) -> Self {
        Self {
            ts,
            cpu: a.cpu,
            gpu: a.gpu,
            kind: a.kind,
            planned: a.seconds,
            elapsed: s.elapsed,
            peak: s.peak,
            end: s.end.clone().unwrap_or_default(),
        }
    }
}

/// Mais recentes primeiro.
pub fn read(ctx: &Ctx) -> Vec<Entry> {
    read_json(&ctx.paths.file(FILE)).unwrap_or_default()
}

pub fn append(ctx: &Ctx, e: Entry) {
    let _g = LOCK.lock();
    let mut v = read(ctx);
    v.insert(0, e);
    v.truncate(KEEP);
    if let Err(e) = write_json(&ctx.paths.file(FILE), &v) {
        eprintln!("alkaline: histórico de stress não foi salvo: {e}");
    }
}

pub fn clear(ctx: &Ctx) -> Res<()> {
    let _g = LOCK.lock();
    write_json(&ctx.paths.file(FILE), &Vec::<Entry>::new())?;
    Ok(())
}
