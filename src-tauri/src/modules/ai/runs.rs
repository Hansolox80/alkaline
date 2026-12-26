//! Results of the AI benchmarks kept on this PC, to compare models, formats and accelerators.

use super::engine::Launch;
use super::{gguf, runtime};
use crate::core::llm::Cache;
use crate::core::runtime::Backend;
use crate::core::telemetry::Power;
use crate::core::{paths, win, Ctx, Res};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const FILE: &str = "ai-benchmarks.json";
const KEEP: usize = 200;
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Reading and writing speed, with the energy.
    #[default]
    Speed,
    /// The same with longer and longer conversations.
    Context,
    /// Several minutes without a pause.
    Sustained,
}

/// Tokens per second, and the times that the person feels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Speed {
    /// Reading a question of 512 and of 2048 tokens.
    pub pp512: Option<f64>,
    pub pp2048: Option<f64>,
    /// Writing 128 and 512 tokens.
    pub tg128: Option<f64>,
    pub tg512: Option<f64>,
    /// Milliseconds until the first token of the answer to a question of 512 tokens.
    pub ttft: Option<f64>,
    /// Milliseconds between one token and the next: average, and the limit of 95% and 99% of them.
    pub tpot: Option<f64>,
    pub p95: Option<f64>,
    pub p99: Option<f64>,
}

/// Parts of the PC without a power reading during a measurement: the real draw is higher.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Missing {
    pub cpu: bool,
    pub gpu: bool,
}

impl Missing {
    pub fn of(p: &Power) -> Self {
        Self { cpu: p.missing.contains(&"CPU"), gpu: p.missing.contains(&"GPU") }
    }

    pub fn or(self, other: Self) -> Self {
        Self { cpu: self.cpu || other.cpu, gpu: self.gpu || other.gpu }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Energy {
    /// Average draw while writing, and with the PC at rest before the test.
    pub watts: f64,
    pub rest: f64,
    /// The measurement is of the whole PC (battery) and not only of the CPU and the GPU.
    pub whole: bool,
    pub missing: Missing,
    /// Tokens per second for each watt.
    pub per_watt: f64,
    /// Energy spent above the rest to write one million tokens, in kWh.
    pub kwh_million: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Point {
    pub context: u32,
    pub reading: f64,
    pub writing: f64,
    pub vram: Option<f64>,
    pub shared: Option<f64>,
    /// Layers on the card with this context.
    pub layers: u32,
    /// Part of the model on the card, from 0 to 1, in the programs that don't count layers.
    #[serde(rename = "onCard")]
    pub on_card: Option<f64>,
}

/// One second of the long test. Short names: there are hundreds of these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sample {
    /// Seconds since the start.
    pub t: f64,
    pub speed: f64,
    pub gpu: Option<f64>,
    pub hotspot: Option<f64>,
    pub memory: Option<f64>,
    pub cpu: Option<f64>,
    /// Clock of whoever does the work: the card, or the processor in the CPU build.
    pub mhz: Option<f64>,
    pub watts: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    #[default]
    Good,
    /// Lost a little speed.
    Warm,
    /// The temperature cut the speed.
    Throttled,
    /// It reached the temperature limit of the person before the end.
    Stopped,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Heat {
    pub seconds: f64,
    /// Average speed at the start and at the end.
    pub first: f64,
    pub last: f64,
    /// % of the time with the clock reduced by temperature and by the power limit. `null` = the hardware doesn't say.
    pub thermal: Option<f64>,
    pub power: Option<f64>,
    pub verdict: Verdict,
    pub samples: Vec<Sample>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Run {
    pub id: String,
    pub ts: u64,
    pub kind: Kind,
    /// Program of the person that ran it. `None` = llama.cpp, opened by alkaline.
    pub runtime: Option<runtime::Id>,
    /// The program doesn't measure itself: the times are of a clock on this side.
    pub clock: bool,
    pub model: String,
    pub quant: Option<String>,
    pub arch: String,
    pub params: f64,
    pub bytes: f64,
    pub backend: Option<Backend>,
    pub label: String,
    pub tag: String,
    pub context: u32,
    pub gpu_layers: u32,
    pub layers: u32,
    pub cpu_moe: u32,
    pub threads: u32,
    /// Part of the model on the card, from 0 to 1, in the programs that don't count layers.
    pub on_card: Option<f64>,
    pub cache: Cache,
    pub flash: bool,
    pub gpu: Option<String>,
    pub cpu: String,
    pub on_ac: Option<bool>,
    /// Seconds loading the model.
    pub load: f64,
    /// Most bytes of the server on the card and in RAM.
    pub vram: Option<f64>,
    pub ram: Option<f64>,
    pub speed: Speed,
    pub energy: Option<Energy>,
    pub curve: Vec<Point>,
    pub heat: Option<Heat>,
}

impl Run {
    /// Only this PC and this moment.
    pub fn blank(ctx: &Ctx, kind: Kind) -> Self {
        let s = ctx.hub.latest();
        let ts = win::now_ms();
        Self {
            id: format!("{ts:x}"),
            ts,
            kind,
            flash: true,
            gpu: super::card(&s).map(|g| g.name.clone()),
            cpu: s.cpu.name.clone(),
            on_ac: s.on_ac,
            ..Default::default()
        }
    }

    pub fn of(ctx: &Ctx, kind: Kind, l: &Launch, info: &gguf::Info) -> Self {
        let blank = Self::blank(ctx, kind);
        Self {
            model: l.name.clone(),
            quant: info.quant.clone(),
            arch: info.arch.clone(),
            params: info.model.params,
            bytes: info.bytes as f64,
            backend: Some(l.backend),
            label: l.label.into(),
            tag: l.tag.clone(),
            context: l.context,
            gpu_layers: l.gpu_layers,
            layers: l.layers,
            cpu_moe: l.cpu_moe,
            threads: l.threads,
            cache: l.cache,
            flash: l.flash,
            gpu: blank.gpu.clone().filter(|_| l.gpu_layers > 0),
            ..blank
        }
    }
}

/// The newest at the end, as in the other benchmarks.
pub fn read(ctx: &Ctx) -> Vec<Run> {
    let list: Vec<serde_json::Value> = paths::read_json(&ctx.paths.file(FILE)).unwrap_or_default();
    // One damaged result doesn't erase the others.
    let mut all: Vec<Run> = list.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect();
    all.sort_by_key(|r| r.ts);
    all
}

pub fn add(ctx: &Ctx, mut run: Run) -> Res<Run> {
    let _g = LOCK.lock();
    let mut all = read(ctx);
    while all.iter().any(|r| r.id == run.id) {
        run.id.push('x');
    }
    all.push(run.clone());
    all.drain(..all.len().saturating_sub(KEEP));
    paths::write_json(&ctx.paths.file(FILE), &all)?;
    Ok(run)
}

/// For the report of the PC: without the readings of each second, which would be most of the file.
pub fn brief(ctx: &Ctx) -> Vec<Run> {
    let mut all = read(ctx);
    all.iter_mut().filter_map(|r| r.heat.as_mut()).for_each(|h| h.samples.clear());
    all
}

pub fn list(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Run>> {
    Ok(read(ctx))
}

#[derive(Debug, Deserialize)]
pub struct ById {
    pub id: String,
}

pub fn delete(ctx: &Arc<Ctx>, a: ById) -> Res<Vec<Run>> {
    let _g = LOCK.lock();
    let mut all = read(ctx);
    all.retain(|r| r.id != a.id);
    paths::write_json(&ctx.paths.file(FILE), &all)?;
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};

    #[test]
    fn keeps_the_newest_and_survives_a_damaged_file() {
        let ctx = Ctx::new(Paths::at(temp_dir("ai-runs")));
        assert!(read(&ctx).is_empty());
        for i in 0..KEEP + 3 {
            add(&ctx, Run { id: "same".into(), context: i as u32, ..Default::default() }).unwrap();
        }
        let all = read(&ctx);
        assert_eq!((all.len(), all[0].context, all[KEEP - 1].context), (KEEP, 3, KEEP as u32 + 2), "newest at the end");
        let ids: std::collections::HashSet<_> = all.iter().map(|r| &r.id).collect();
        assert_eq!(ids.len(), KEEP, "each result can be deleted on its own");
        let left = delete(&ctx, ById { id: all[0].id.clone() }).unwrap();
        assert_eq!(left.len(), KEEP - 1);
        std::fs::write(ctx.paths.file(FILE), r#"[{"id":"ok","ts":5},{"id":7},"x"]"#).unwrap();
        assert_eq!(read(&ctx).iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["ok"]);
        // The interface takes the last one as the newest, whatever the order in the file.
        std::fs::write(ctx.paths.file(FILE), r#"[{"id":"new","ts":9},{"id":"old","ts":2},{"id":"mid","ts":5}]"#)
            .unwrap();
        assert_eq!(read(&ctx).iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["old", "mid", "new"]);
        std::fs::write(ctx.paths.file(FILE), "{broken").unwrap();
        assert!(read(&ctx).is_empty());
    }

    #[test]
    fn the_report_leaves_out_the_readings_of_each_second() {
        let ctx = Ctx::new(Paths::at(temp_dir("ai-runs-brief")));
        let heat = Heat { last: 21.0, samples: vec![Sample::default(); 600], ..Default::default() };
        add(&ctx, Run { kind: Kind::Sustained, heat: Some(heat), ..Default::default() }).unwrap();
        add(&ctx, Run { model: "Model".into(), ..Default::default() }).unwrap();
        let all = brief(&ctx);
        assert_eq!((all.len(), all[1].model.as_str()), (2, "Model"));
        let heat = all[0].heat.as_ref().unwrap();
        assert_eq!((heat.last, heat.samples.len()), (21.0, 0));
    }
}
