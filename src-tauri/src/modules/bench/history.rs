//! Resultados guardados neste PC, para comparar antes e depois de uma mudança.

use super::ai;
use crate::core::{paths, Ctx, Res};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

const FILE: &str = "benchmarks.json";
const KEEP: usize = 300;
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Bench {
    #[default]
    Render,
    Scene,
    Physics,
    Memory,
    Disk,
    Ai,
}

impl Bench {
    pub fn title(self) -> &'static str {
        match self {
            Self::Render => "Render CPU",
            Self::Scene => "Cena 3D",
            Self::Physics => "Física CPU",
            Self::Memory => "Memória",
            Self::Disk => "Disco",
            Self::Ai => "IA local",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Metric {
    pub id: String,
    pub label: String,
    pub value: f64,
    pub unit: String,
    /// Quanto menor, melhor (latências e tempos).
    #[serde(default)]
    pub lower: bool,
}

impl Metric {
    pub fn new(id: &str, label: &str, value: f64, unit: &str) -> Self {
        Self { id: id.into(), label: label.into(), value, unit: unit.into(), lower: false }
    }
    pub fn lower(id: &str, label: &str, value: f64, unit: &str) -> Self {
        Self { lower: true, ..Self::new(id, label, value, unit) }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub ts: u64,
    pub id: Bench,
    /// Opções usadas, em texto.
    pub config: String,
    /// Só resultados com a mesma chave podem ser comparados.
    pub key: String,
    pub score: Option<f64>,
    pub metrics: Vec<Metric>,
    pub cpu: String,
    #[serde(default)]
    pub gpu: Option<String>,
    /// Latência (ns) para cada tamanho de bloco (KB).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curve: Vec<(f64, f64)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ai::Row>,
}

pub fn read(ctx: &Ctx) -> Vec<Entry> {
    let _g = LOCK.lock();
    paths::read_json(&ctx.paths.file(FILE)).unwrap_or_default()
}

pub fn append(ctx: &Ctx, e: Entry) -> Res<()> {
    let _g = LOCK.lock();
    let path = ctx.paths.file(FILE);
    let mut all: Vec<Entry> = paths::read_json(&path).unwrap_or_default();
    all.push(e);
    let extra = all.len().saturating_sub(KEEP);
    all.drain(..extra);
    Ok(paths::write_json(&path, &all)?)
}

pub fn remove(ctx: &Ctx, ts: u64) -> Res<()> {
    let _g = LOCK.lock();
    let path = ctx.paths.file(FILE);
    let mut all: Vec<Entry> = paths::read_json(&path).unwrap_or_default();
    all.retain(|e| e.ts != ts);
    Ok(paths::write_json(&path, &all)?)
}
