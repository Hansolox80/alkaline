//! The calculators: how much memory a model needs, how to divide it between the card and the RAM, what each format costs
//! and what an upgrade would change. The math is in `core::llm`; here it meets this PC.

use super::catalog::{self, Entry};
use super::gguf;
use super::gpus;
use super::hardware::{self, Drive, Hardware};
use super::runs::{self, Run};
use crate::core::llm::{self, Cache, Fit, Model, Need, Plan, Room, Setup, GB, SYSTEM};
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::msg;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// Which model the question is about.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Pick {
    /// Only the size, in billions of parameters.
    Size { billions: f64 },
    /// One of the catalog.
    Known { id: String },
    /// A file on this PC.
    File { path: PathBuf },
}

/// A model with everything the calculators need.
#[derive(Clone, Debug)]
pub struct Target {
    pub name: String,
    pub model: Model,
    /// Format and size of the files that really exist.
    pub files: Vec<(String, f64)>,
}

impl Target {
    /// Size in a format, and whether it comes from a real file. A model released in 4 bits has only the files that exist.
    pub fn bytes(&self, quant: &str) -> Option<(f64, bool)> {
        if let Some((_, b)) = self.files.iter().find(|(q, _)| q.eq_ignore_ascii_case(quant)) {
            return Some((*b, true));
        }
        let files = self.files.iter().map(|(q, b)| (q.as_str(), *b));
        llm::quant(quant).filter(|_| !self.model.native).map(|q| (llm::estimate(self.model.params, files, q), false))
    }
}

impl From<&Entry> for Target {
    fn from(e: &Entry) -> Self {
        Self {
            name: e.name.into(),
            model: e.model.clone(),
            files: e.files.iter().map(|(q, b)| (q.to_string(), *b as f64)).collect(),
        }
    }
}

struct Opened {
    path: PathBuf,
    /// Size and time of the last change. The time alone isn't enough: two writes can fall in the same tick of the clock.
    stamp: Option<(u64, SystemTime)>,
    info: Arc<gguf::Info>,
}

/// The last file opened: the calculators ask about the same one at every movement of a slider.
static LAST: Mutex<Option<Opened>> = Mutex::new(None);

pub fn file_info(path: &Path) -> Res<Arc<gguf::Info>> {
    let stamp = std::fs::metadata(path).ok().and_then(|m| Some((m.len(), m.modified().ok()?)));
    if let Some(o) = LAST.lock().as_ref() {
        if o.path == path && o.stamp == stamp && stamp.is_some() {
            return Ok(o.info.clone());
        }
    }
    let all = gguf::open_all(path)?;
    let info = Arc::new(gguf::info(&all).ok_or_else(|| ApiError::invalid(msg::gguf_not()))?);
    *LAST.lock() = Some(Opened { path: path.to_path_buf(), stamp, info: info.clone() });
    Ok(info)
}

pub fn target(pick: &Pick) -> Res<Target> {
    Ok(match pick {
        Pick::Size { billions } => {
            let b = billions.clamp(0.1, 2000.0);
            Target {
                name: msg::ai_model_of(crate::core::fmt::num(b, u8::from(b.fract() != 0.0))).to_string(),
                model: llm::typical(b),
                files: vec![],
            }
        }
        Pick::Known { id } => catalog::find(id).ok_or_else(|| ApiError::invalid(msg::ai_unknown_model(id)))?.into(),
        Pick::File { path } => {
            let i = file_info(path)?;
            let name = i.name.clone().unwrap_or_else(|| super::models::name_of(path));
            let quant = i.quant.clone().unwrap_or_else(|| "GGUF".into());
            Target { name, model: i.model.clone(), files: vec![(quant, i.bytes as f64)] }
        }
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Args {
    pub pick: Pick,
    /// `null` = the format of the file.
    pub quant: Option<String>,
    pub context: u32,
    pub batch: u32,
    pub cache: Cache,
    pub flash: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuantRow {
    pub id: String,
    /// Average bits per weight of this model in this format.
    pub bits: f64,
    /// Rise of the perplexity in the table of llama.cpp. `null` = without an official number.
    pub loss: Option<f64>,
    pub bytes: f64,
    pub exact: bool,
    /// With the conversation, the working memory and the driver. It's never less than the file.
    pub total: u64,
    pub plan: Plan,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub layers: u32,
    pub vram: u64,
    pub tokens: Option<(f64, f64)>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Load {
    pub drive: Drive,
    /// Estimated seconds the first time, from the drive.
    pub seconds: Option<f64>,
    /// The same with the file still in the RAM. `null` = the free RAM can't keep it.
    pub again: Option<f64>,
}

/// Seconds that the engine takes to start, whatever the size of the model.
const START: f64 = 0.85;

/// Bytes per second from the file, already in the RAM, to where each layer runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    /// With everything on the card, and with a part in the RAM.
    whole: f64,
    split: f64,
}

/// What the validation PC does, for the ones that still haven't tested a model.
impl Default for Pace {
    fn default() -> Self {
        Self { whole: 1.8e9, split: 1.1e9 }
    }
}

impl Pace {
    /// What the best of the tests made on this PC says. The first test doesn't tell whether the file came from the drive
    /// or was still in the RAM, so it gives a range, and the usual pace only changes when it's outside.
    pub fn of(runs: &[Run], drive: Option<&Drive>) -> Self {
        let within = |whole: bool, usual: f64| {
            // The other programs start in their own way and don't count layers.
            let same = |r: &&Run| r.runtime.is_none() && (r.gpu_layers >= r.layers && r.cpu_moe == 0) == whole;
            // A small model says more about the start of the engine than about the rest.
            let large = || runs.iter().filter(same).filter(|r| r.bytes > 5e8 && r.load > START + 0.3);
            let read = |r: &Run| drive.and_then(|d| d.seconds(r.bytes)).unwrap_or(0.0);
            let pace = |r: &Run, reading: f64| r.bytes / (r.load - START - reading).max(0.01);
            let Some(least) = large().map(|r| pace(r, 0.0)).max_by(f64::total_cmp) else { return usual };
            if large().count() > 1 {
                return least;
            }
            let most = large().map(|r| pace(r, read(r))).fold(least, f64::max);
            usual.clamp(least, most)
        };
        let usual = Self::default();
        Self { whole: within(true, usual.whole), split: within(false, usual.split) }
    }
}

/// Estimated seconds until a model answers: the first time, from the drive, and with the file still in the RAM.
pub fn opening(bytes: f64, drive: &Drive, whole: bool, pace: Pace) -> (Option<f64>, f64) {
    let ready = START + bytes / if whole { pace.whole } else { pace.split };
    (drive.seconds(bytes).map(|read| read + ready), ready)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub name: String,
    pub model: Model,
    pub quant: String,
    pub bytes: f64,
    /// The size comes from a real file.
    pub exact: bool,
    pub need: Need,
    /// The longest conversation that still fits entirely on the card, with everything closed.
    pub longest: Option<u32>,
    /// With the memory that is free at this moment, and with the other programs closed.
    pub now: Plan,
    pub clean: Plan,
    pub quants: Vec<QuantRow>,
    pub curve: Vec<Step>,
    pub load: Option<Load>,
    pub vram_total: f64,
    /// The model that alkaline has open counts as free, because it leaves first. `open` tells how much it takes.
    pub vram_free: f64,
    pub open: f64,
    pub ram_total: f64,
    pub ram_free: f64,
}

/// The longest conversation with which the model still fits entirely on the card, in steps of 1024 tokens.
fn longest(m: &Model, bytes: f64, s: &Setup, room: Room) -> Option<u32> {
    let fits = |k: u32| m.need(bytes, &Setup { context: k * 1024, ..*s }).card as f64 <= room.bytes;
    let (mut low, mut high) = (0, (if m.context > 0 { m.context } else { 131_072 }) / 1024);
    while low < high {
        let mid = (low + high).div_ceil(2);
        if fits(mid) {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    (low > 0).then_some(low * 1024)
}

pub fn answer(h: &Hardware, t: &Target, quant: Option<&str>, s: &Setup, pace: Pace) -> Res<Answer> {
    let m = &t.model;
    // The format chosen for the last model may not exist in one that was released in 4 bits.
    let quant = quant.filter(|q| !m.native || t.bytes(q).is_some());
    let quant = quant.or(t.files.first().map(|f| f.0.as_str())).unwrap_or("Q4_K_M");
    let (bytes, exact) = t.bytes(quant).ok_or_else(|| ApiError::invalid(msg::ai_unknown_quant(quant)))?;
    let row = |id: &str, loss: Option<f64>, bytes: f64, exact: bool| QuantRow {
        id: id.into(),
        bits: if m.params > 0.0 { bytes * 8.0 / m.params } else { 0.0 },
        // The table of losses was made with a model of 16 bits.
        loss: loss.filter(|_| !m.native),
        bytes,
        exact,
        total: m.need(bytes, s).total,
        plan: llm::plan(m, bytes, s, h.room, h.ram_room()),
    };
    let usual = llm::QUANTS.iter().filter_map(|q| t.bytes(q.id).map(|(b, exact)| row(q.id, q.loss, b, exact)));
    // Formats of the file that aren't in the usual list, such as MXFP4.
    let others = t.files.iter().filter(|(q, _)| llm::quant(q).is_none()).map(|(q, b)| row(q, None, *b, true));
    let mut quants: Vec<QuantRow> = usual.chain(others).collect();
    quants.sort_by(|a, b| b.bytes.total_cmp(&a.bytes));
    let curve = h.room.map_or(vec![], |room| {
        llm::curve(m, bytes, s, room, h.ram_room())
            .into_iter()
            .map(|p| Step { layers: p.on_gpu, vram: p.vram, tokens: p.tokens })
            .collect()
    });
    let now = llm::plan(m, bytes, s, h.room_now, h.ram_room_now());
    let load = h.drive.clone().map(|drive| {
        let (seconds, again) = opening(bytes, &drive, now.fit == Fit::Gpu, pace);
        // Windows keeps in the free RAM the files that were read.
        Load { seconds, again: (bytes < h.ram_room_now().bytes).then_some(again), drive }
    });
    Ok(Answer {
        name: t.name.clone(),
        model: m.clone(),
        quant: quant.into(),
        bytes,
        exact,
        need: m.need(bytes, s),
        longest: h.room.and_then(|r| longest(m, bytes, s, r)),
        now,
        clean: llm::plan(m, bytes, s, h.room, h.ram_room()),
        quants,
        curve,
        load,
        vram_total: h.room.map_or(0.0, |r| r.bytes),
        vram_free: h.room_now.map_or(0.0, |r| r.bytes),
        open: h.open,
        ram_total: h.ram.total,
        ram_free: h.ram.free,
    })
}

pub fn status(ctx: &Arc<Ctx>, a: Args) -> Res<Answer> {
    let t = target(&a.pick)?;
    let context = a.context.clamp(256, 1 << 21);
    let s = Setup { context, batch: a.batch.clamp(32, 4096), cache: a.cache, flash: a.flash };
    // Without Flash Attention, llama.cpp doesn't accept the values of the conversation in a smaller format.
    let s = Setup { cache: if s.flash { s.cache } else { Cache::F16 }, ..s };
    let h = hardware::read(ctx);
    answer(&h, &t, a.quant.as_deref(), &s, Pace::of(&runs::read(ctx), h.drive.as_ref()))
}

// ---------------------------------------------------------------- which models run

/// One model of each size, from the catalog, to answer "what does this PC run?".
const SIZES: [&str; 16] = [
    "llama-3.2-1b",
    "llama-3.2-3b",
    "qwen3.5-4b",
    "llama-3.1-8b",
    "qwen3.5-9b",
    "ministral-3-14b",
    "devstral-small-2",
    "qwen3.8-27b",
    "gemma-4-31b",
    "llama-3.3-70b",
    "gpt-oss-20b",
    "mixtral-8x7b",
    "qwen4-35b-a3b",
    "qwen3-coder-next",
    "gpt-oss-120b",
    "deepseek-v4.1-flash",
];

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cell {
    pub quant: String,
    pub bytes: f64,
    /// Where the memory goes: two models of the same size can need very different amounts for the conversation.
    pub need: Need,
    pub plan: Plan,
}

impl Cell {
    /// With the usual conversation of 8K.
    pub fn of(m: &Model, quant: &str, bytes: f64, gpu: Option<Room>, ram: Room) -> Self {
        let s = Setup::default();
        Self { quant: quant.into(), bytes, need: m.need(bytes, &s), plan: llm::plan(m, bytes, &s, gpu, ram) }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: &'static str,
    pub name: &'static str,
    /// Billions of parameters.
    pub billions: f64,
    /// Billions that work on each token. `null` = all of them.
    pub active: Option<f64>,
    /// Most layers keep a summary of the conversation instead of all of it.
    pub summary: bool,
    pub cells: Vec<Cell>,
}

/// Every size against a card and a RAM.
pub fn matrix(gpu: Option<Room>, ram: Room) -> Vec<Row> {
    let of = |e: &'static Entry| Row {
        id: e.id,
        name: e.name,
        billions: e.model.params / GB,
        active: e.active(),
        summary: e.model.state > 0,
        cells: e.cells(false, gpu, ram),
    };
    SIZES.iter().filter_map(|id| catalog::find(id)).map(of).collect()
}

pub fn sizes(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Row>> {
    let h = hardware::read(ctx);
    Ok(matrix(h.room, h.ram_room()))
}

// ---------------------------------------------------------------- upgrade

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Option_ {
    pub name: &'static str,
    pub vram: f64,
    pub gbps: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeArgs {
    /// Name and memory (GB) of the new card. `null` = keep what the PC has.
    #[serde(default)]
    pub gpu: Option<(String, f64)>,
    /// New total of RAM, in GB.
    #[serde(default)]
    pub ram: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Upgrade {
    pub options: Vec<Option_>,
    pub before: Vec<Row>,
    pub after: Vec<Row>,
    /// Models that start to run, and models that start to fit entirely on the card.
    pub unlocked: usize,
    pub whole: usize,
}

pub fn upgrade(ctx: &Arc<Ctx>, a: UpgradeArgs) -> Res<Upgrade> {
    let h = hardware::read(ctx);
    let gpu = match &a.gpu {
        Some((name, vram)) => {
            let c = gpus::upgrades().find(|c| c.name == name && c.vram == *vram);
            let c = c.ok_or_else(|| ApiError::invalid(msg::ai_unknown_card(name)))?;
            // Windows keeps a part of the card, as on this PC.
            Some(Room { bytes: c.vram * (1u64 << 30) as f64 * 0.96, gbps: c.gbps })
        }
        None => h.room,
    };
    let now = h.ram_room();
    let ram = match a.ram {
        Some(gb) => Room { bytes: (gb.clamp(4.0, 1024.0) * (1u64 << 30) as f64 - SYSTEM).max(0.0), ..now },
        None => now,
    };
    let (before, after) = (matrix(h.room, now), matrix(gpu, ram));
    let count = |f: &dyn Fn(Fit, Fit) -> bool| {
        before.iter().zip(&after).filter(|(b, a)| f(b.cells[0].plan.fit, a.cells[0].plan.fit)).count()
    };
    let unlocked = count(&|b, a| b == Fit::No && a != Fit::No);
    let whole = count(&|b, a| b != Fit::Gpu && a == Fit::Gpu);
    let options = gpus::upgrades().map(|c| Option_ { name: c.name, vram: c.vram, gbps: c.gbps }).collect();
    Ok(Upgrade { options, before, after, unlocked, whole })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::ai::hardware::sample::laptop;

    fn ask(id: &str, quant: &str, s: Setup) -> Answer {
        answer(&laptop(), &target(&Pick::Known { id: id.into() }).unwrap(), Some(quant), &s, Pace::default()).unwrap()
    }

    #[test]
    fn a_model_by_size_has_a_clean_name() {
        let name = |billions| target(&Pick::Size { billions }).unwrap().name;
        assert_eq!(
            [name(0.5), name(1.7), name(8.0), name(405.0)],
            ["0.5B", "1.7B", "8B", "405B"].map(|b| format!("Model of {b}"))
        );
    }

    #[test]
    fn an_8b_model_on_a_card_with_6_gb() {
        let a = ask("llama-3.1-8b", "Q4_K_M", Setup { context: 4096, ..Default::default() });
        assert!(a.exact && a.need.total > a.need.weights);
        assert_eq!(a.clean.fit, Fit::Gpu, "{:?}", a.clean);
        // With a browser open there's less room, and part of it goes to the RAM.
        assert_eq!(a.now.fit, Fit::Split);
        assert!(a.now.on_gpu < a.now.layers && a.now.tokens.unwrap().1 < a.clean.tokens.unwrap().1);
        // The largest formats come first, and the size never grows along the list.
        assert_eq!(a.quants.len(), 8);
        assert!(a.quants.windows(2).all(|w| w[0].bytes >= w[1].bytes));
        assert_eq!(a.quants[0].id, "FP16");
        // Each layer on the card makes it faster.
        assert_eq!(a.curve.len(), 34);
        assert!(a.curve.windows(2).all(|w| w[1].tokens.unwrap().1 > w[0].tokens.unwrap().1 && w[1].vram >= w[0].vram));
        assert!(a.longest.is_some_and(|c| (4096..32_768).contains(&c)), "{:?}", a.longest);
    }

    /// Every model of the list, in every format and with every option of the calculator.
    #[test]
    fn the_numbers_of_a_model_always_add_up() {
        let h = laptop();
        for e in &catalog::MODELS {
            let t = Target::from(e);
            for context in [2048, 8192, 131_072] {
                for (flash, cache) in [(false, Cache::F16), (true, Cache::F16), (true, Cache::Q8), (true, Cache::Q4)] {
                    let s = Setup { context, batch: 512, cache, flash };
                    let a = answer(&h, &t, None, &s, Pace::default()).unwrap();
                    let n = a.need;
                    assert_eq!(n.weights, a.bytes as u64, "{}", e.id);
                    assert_eq!(n.total, n.weights + n.cache + n.work + n.driver, "{}", e.id);
                    assert_eq!(n.card, n.total - n.lookup, "{}", e.id);
                    let own = a.quants.iter().find(|q| q.id == a.quant).unwrap();
                    assert_eq!((own.bytes, own.total), (a.bytes, n.total), "{}", e.id);
                    for q in &a.quants {
                        assert!(q.total as f64 > q.bytes, "{} {}: {} in use, {} of file", e.id, q.id, q.total, q.bytes);
                    }
                    // A format with more bits never makes a smaller file, and the bits shown are the ones of the file.
                    let usual: Vec<f64> = a.quants.iter().filter_map(|q| Some(llm::quant(&q.id)?.bits)).collect();
                    assert!(usual.windows(2).all(|w| w[0] > w[1]), "{}: {usual:?}", e.id);
                    let size = |q: &QuantRow| q.bits * e.model.params / 8.0;
                    assert!(a.quants.iter().all(|q| (size(q) / q.bytes - 1.0).abs() < 1e-9), "{}", e.id);
                }
            }
        }
    }

    #[test]
    fn a_larger_model_of_the_same_family_never_fits_better() {
        let families: [&[&str]; 5] = [
            &["llama-3.2-1b", "llama-3.2-3b", "llama-3.1-8b", "llama-3.3-70b"],
            &["qwen3.5-0.8b", "qwen3.5-4b", "qwen3.5-9b"],
            &["ministral-3-8b", "ministral-3-14b", "devstral-small-2"],
            &["granite-4.2-3b", "granite-4.2-8b"],
            &["gpt-oss-20b", "gpt-oss-120b"],
        ];
        let rank = |p: &Plan| match p.fit {
            Fit::Gpu => 3,
            Fit::Split => 2,
            Fit::Ram => 1,
            Fit::No => 0,
        };
        for family in families {
            for context in [2048, 8192, 32_768, 131_072] {
                let s = Setup { context, ..Default::default() };
                let all: Vec<_> = family.iter().map(|id| catalog::find(id).unwrap()).collect();
                for gb in [0.0, 4.0, 5.65, 8.0, 12.0, 24.0, 96.0] {
                    let gpu = (gb > 0.0).then_some(Room { bytes: gb * GB, gbps: 336.0 });
                    let ram = Room { bytes: 28.0 * GB, gbps: 41.0 };
                    for w in all.windows(2) {
                        let of = |e: &Entry| {
                            let b = e.files[0].1 as f64;
                            (e.model.need(b, &s).total, rank(&llm::plan(&e.model, b, &s, gpu, ram)))
                        };
                        let (small, large) = (of(w[0]), of(w[1]));
                        assert!(small.0 < large.0, "{} {}", w[0].id, w[1].id);
                        assert!(small.1 >= large.1, "{} {} in {gb} GB, {context}", w[0].id, w[1].id);
                    }
                }
            }
        }
    }

    /// Seen on the laptop: the 9B fits on the card and the 8B doesn't. Three of every four layers of Qwen3.5 keep a summary
    /// of the conversation instead of all of it, so what it saves there is more than what its weights add.
    #[test]
    fn a_9b_can_fit_where_an_8b_does_not() {
        let room = Some(Room { bytes: 5.996 * (1u64 << 30) as f64 * 0.96, gbps: 336.0 });
        let of = |id: &str| {
            let (e, s) = (catalog::find(id).unwrap(), Setup::default());
            let b = e.files[0].1 as f64;
            (e.model.need(b, &s), llm::plan(&e.model, b, &s, room, laptop().ram_room()))
        };
        let ((llama, split), (qwen, whole)) = (of("llama-3.1-8b"), of("qwen3.5-9b"));
        assert_eq!((split.fit, whole.fit), (Fit::Split, Fit::Gpu));
        assert!(qwen.weights > llama.weights && qwen.cache * 3 < llama.cache && qwen.card < llama.card);
    }

    #[test]
    fn a_model_released_in_mxfp4_has_only_its_own_format() {
        // Every file of gpt-oss 120B, from Q2_K to F16, has between 62.6 and 65.4 GB: the experts stay in MXFP4. There is no
        // file with 234 GB, which is what 16 bits for each weight would give.
        let a = ask("gpt-oss-120b", "FP16", Setup::default());
        assert_eq!((a.quant.as_str(), a.bytes, a.exact), ("MXFP4", 63_387_346_208.0, true));
        assert!(a.model.native && a.quants.len() == 1 && a.quants[0].loss.is_none());
        let dense = ask("llama-3.1-8b", "FP16", Setup::default());
        assert!(!dense.model.native && dense.quant == "FP16" && dense.quants.len() == llm::QUANTS.len());
    }

    #[test]
    fn formats_outside_the_list_and_unknown_ones() {
        let a = ask("gpt-oss-20b", "MXFP4", Setup::default());
        assert!(a.exact && a.quants.iter().any(|q| q.id == "MXFP4" && q.exact && q.loss.is_none()));
        assert_eq!(a.clean.fit, Fit::Split);
        assert!(a.clean.cpu_moe > 0, "the experts go to the RAM: {:?}", a.clean);
        let t = target(&Pick::Size { billions: 7.0 }).unwrap();
        assert!(answer(&laptop(), &t, Some("Q9"), &Setup::default(), Pace::default()).is_err());
        assert!(target(&Pick::Known { id: "x".into() }).is_err());
    }

    #[test]
    fn a_file_uses_its_own_size() {
        let dir = crate::core::paths::temp_dir("ai-calc");
        let f = dir.join("small.gguf");
        std::fs::write(&f, gguf::sample::small()).unwrap();
        let t = target(&Pick::File { path: f.clone() }).unwrap();
        let size = std::fs::metadata(&f).unwrap().len() as f64;
        assert_eq!(t.files.len(), 1);
        let (q, b) = t.files[0].clone();
        assert_eq!((b, t.bytes(&q)), (size, Some((size, true))));
        // Without a choice, the answer is about the file itself, and never about another format of it.
        let a = answer(&laptop(), &t, None, &Setup::default(), Pace::default()).unwrap();
        assert_eq!((a.quant, a.bytes, a.exact), (q, size, true));
        // The second question doesn't open the file again.
        assert!(Arc::ptr_eq(&file_info(&f).unwrap(), &file_info(&f).unwrap()));
        // Another file in its place is noticed, even when both were written in the same tick of the clock.
        let when = std::fs::metadata(&f).unwrap().modified().unwrap();
        std::fs::write(&f, b"not a model").unwrap();
        std::fs::File::options().write(true).open(&f).unwrap().set_modified(when).unwrap();
        assert!(target(&Pick::File { path: f }).is_err());
    }

    /// Measured on the validation PC with 2.5 GB: 2.2 s whole on the card, 3.1 s on the processor. The drive alone, which
    /// was the estimate of before, says 1.4 s.
    #[test]
    fn opening_a_model_takes_more_than_reading_the_drive() {
        let mut h = laptop();
        let mut d = h.drive.take().unwrap();
        d.speed = Some(hardware::Speed { value: 1800.0, source: hardware::Source::Measured });
        let whole = opening(2.5e9, &d, true, Pace::default());
        assert!((3.0..4.5).contains(&whole.0.unwrap()) && (1.9..2.6).contains(&whole.1), "{whole:?}");
        let split = opening(2.5e9, &d, false, Pace::default());
        assert!(split.1 > whole.1 && split.0 > whole.0, "{split:?}");
        // The second time doesn't depend on the drive, if the RAM can keep the file.
        d.speed = None;
        let of = |free: f64| {
            let mut h = Hardware { drive: Some(d.clone()), ..laptop() };
            h.ram.free = free * GB;
            let t = target(&Pick::Known { id: "llama-3.1-8b".into() }).unwrap();
            answer(&h, &t, Some("Q4_K_M"), &Setup::default(), Pace::default()).unwrap().load.unwrap()
        };
        assert!(of(8.0).seconds.is_none() && of(8.0).again.is_some_and(|s| s > 2.0));
        assert_eq!(of(5.0).again, None);
    }

    #[test]
    fn the_tests_of_this_pc_say_how_fast_it_opens_models() {
        let run =
            |gb: f64, load, gpu_layers| Run { bytes: gb * GB, load, gpu_layers, layers: 33, ..Default::default() };
        // The first one came from the drive, and the last one is too small to tell the model apart from the engine.
        let p = Pace::of(&[run(4.0, 6.85, 33), run(4.0, 1.85, 33), run(0.1, 0.9, 33)], None);
        assert!((p.whole / GB - 4.0).abs() < 0.01, "{p:?}");
        assert_eq!(p.split, Pace::default().split);
        assert_eq!(Pace::of(&[], None), Pace::default());
        // A single test, with the file still in the drive or not: nobody knows how much of the time was the reading.
        let d = Drive {
            speed: Some(hardware::Speed { value: 1800.0, source: hardware::Source::Measured }),
            ..laptop().drive.unwrap()
        };
        assert_eq!(Pace::of(&[run(2.5, 3.6, 33)], Some(&d)), Pace::default(), "the drive explains the difference");
        let twice = Pace::of(&[run(2.5, 3.6, 33), run(2.5, 3.5, 33)], Some(&d)).whole / GB;
        assert!((0.9..1.0).contains(&twice), "the second one no longer waits for the drive: {twice}");
        // A model that took long to open in another program says nothing about the engine of alkaline.
        let theirs = Run { runtime: Some(super::super::runtime::Id::Ollama), layers: 0, ..run(4.0, 40.0, 0) };
        assert_eq!(Pace::of(&[theirs], None), Pace::default());
        let slow = Pace::of(&[run(2.5, 12.0, 33)], Some(&d)).whole / GB;
        assert!((0.2..0.3).contains(&slow), "the drive doesn't explain this one: {slow}");
    }

    #[test]
    fn the_matrix_grows_with_the_hardware() {
        let h = laptop();
        let rows = matrix(h.room, h.ram_room());
        assert_eq!(rows.len(), SIZES.len(), "an id of the list isn't in the catalog");
        let fit = |rows: &[Row], id: &str| rows.iter().find(|r| r.id == id).unwrap().cells[0].plan.fit;
        assert_eq!(fit(&rows, "llama-3.2-1b"), Fit::Gpu);
        assert_eq!(fit(&rows, "llama-3.3-70b"), Fit::No);
        assert_eq!(fit(&rows, "deepseek-v4.1-flash"), Fit::No);
        let big = matrix(Some(Room { bytes: 24.0 * GB, gbps: 1008.0 }), Room { bytes: 60.0 * GB, gbps: 60.0 });
        assert_eq!(fit(&big, "qwen3.8-27b"), Fit::Gpu);
        assert_eq!(fit(&big, "llama-3.3-70b"), Fit::Split);
        let none = matrix(None, h.ram_room());
        assert_eq!(fit(&none, "llama-3.1-8b"), Fit::Ram);
    }

    #[test]
    fn an_upgrade_shows_what_it_unlocks() {
        let ctx = Ctx::new(crate::core::paths::Paths::at(crate::core::paths::temp_dir("ai-upgrade")));
        let same = upgrade(&ctx, UpgradeArgs { gpu: None, ram: None }).unwrap();
        assert_eq!((same.unlocked, same.whole), (0, 0));
        let better =
            upgrade(&ctx, UpgradeArgs { gpu: Some(("GeForce RTX 5090".into(), 32.0)), ram: Some(128.0) }).unwrap();
        assert!(better.whole > 5, "{} {}", better.unlocked, better.whole);
        assert!(upgrade(&ctx, UpgradeArgs { gpu: Some(("Voodoo 2".into(), 0.0)), ram: None }).is_err());
    }
}
