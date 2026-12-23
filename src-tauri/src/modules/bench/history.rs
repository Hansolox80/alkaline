//! Results kept on this PC, to compare before and after a change.

use super::ai;
use crate::core::{paths, Ctx, Res};
use crate::i18n::{Key, Text};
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
    pub fn title(self) -> Key {
        match self {
            Self::Render => Key::bench_render,
            Self::Scene => Key::bench_scene,
            Self::Physics => Key::bench_physics,
            Self::Memory => Key::bench_memory,
            Self::Disk => Key::bench_disk,
            Self::Ai => Key::bench_ai,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Metric {
    pub id: String,
    pub label: Text,
    pub value: f64,
    pub unit: String,
    /// The lower, the better (latencies and times).
    #[serde(default)]
    pub lower: bool,
}

impl Metric {
    pub fn new(id: &str, label: impl Into<Text>, value: f64, unit: &str) -> Self {
        Self { id: id.into(), label: label.into(), value, unit: unit.into(), lower: false }
    }
    pub fn lower(id: &str, label: impl Into<Text>, value: f64, unit: &str) -> Self {
        Self { lower: true, ..Self::new(id, label, value, unit) }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub ts: u64,
    pub id: Bench,
    /// Options used, as text.
    pub config: Text,
    /// Only results with the same key can be compared.
    pub key: String,
    pub score: Option<f64>,
    pub metrics: Vec<Metric>,
    pub cpu: String,
    #[serde(default)]
    pub gpu: Option<String>,
    /// Latency (ns) for each block size (KB).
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
