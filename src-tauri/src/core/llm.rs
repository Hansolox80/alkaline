//! What a language model needs from the memory and how fast that memory can feed it. Pure math, shared by the Local AI
//! pillar and the memory benchmark. Every speed here is an estimate, and the interface says so.
//!
//! Generating a token means reading the whole model from memory once. That's why the speed limit is the bandwidth divided
//! by the bytes read, and why a few layers left in RAM slow everything down.

use serde::{Deserialize, Serialize};

pub const GB: f64 = 1e9;
#[cfg(test)]
const MIB: f64 = 1048576.0;
/// Part of the bandwidth that programs like llama.cpp use in practice.
const EFFICIENCY: (f64, f64) = (0.55, 0.85);
/// Time per token that doesn't depend on the memory: choosing the token, preparing the next one. In seconds.
const STEP: (f64, f64) = (1.5e-3, 0.5e-3);
/// What the driver takes from the card just to open the program.
pub const DRIVER: f64 = 0.35 * GB;
/// Working memory of the part that runs on the CPU.
const CPU_WORK: f64 = 0.3 * GB;
/// RAM left for Windows and the other programs, when the question is "does this PC run it?" and not "does it fit now?".
pub const SYSTEM: f64 = 4.0 * GB;

/// Format of the weights. Average bits per weight, measured by llama.cpp with Llama 3.1 8B.
pub struct Quant {
    pub id: &'static str,
    pub bits: f64,
    /// How much the perplexity rises, in the table of llama.cpp (Llama 3 8B). Two formats have no official number.
    pub loss: Option<f64>,
}

pub const QUANTS: [Quant; 8] = [
    Quant { id: "FP16", bits: 16.0005, loss: Some(0.0) },
    Quant { id: "Q8_0", bits: 8.5008, loss: Some(0.0026) },
    Quant { id: "Q6_K", bits: 6.5633, loss: Some(0.0217) },
    Quant { id: "Q5_K_M", bits: 5.7036, loss: Some(0.0569) },
    Quant { id: "Q4_K_M", bits: 4.8944, loss: Some(0.1754) },
    Quant { id: "Q3_K_M", bits: 3.9960, loss: Some(0.6569) },
    Quant { id: "IQ4_XS", bits: 4.4597, loss: None },
    Quant { id: "IQ2_XXS", bits: 2.3824, loss: None },
];

pub fn quant(id: &str) -> Option<&'static Quant> {
    QUANTS.iter().find(|q| q.id.eq_ignore_ascii_case(id))
}

/// Format of the conversation kept in memory (KV cache).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cache {
    #[default]
    F16,
    Q8,
    Q4,
}

impl Cache {
    fn bytes(self) -> f64 {
        match self {
            Self::F16 => 2.0,
            // Blocks of 32 numbers with one 16-bit scale.
            Self::Q8 => 34.0 / 32.0,
            Self::Q4 => 18.0 / 32.0,
        }
    }

    /// The name in the llama.cpp options and in `OLLAMA_KV_CACHE_TYPE`.
    pub fn flag(self) -> &'static str {
        match self {
            Self::F16 => "f16",
            Self::Q8 => "q8_0",
            Self::Q4 => "q4_0",
        }
    }
}

/// How the program is going to open the model.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Setup {
    /// Size of the conversation, in tokens.
    pub context: u32,
    /// Tokens of the prompt processed at a time (`--ubatch-size`).
    pub batch: u32,
    pub cache: Cache,
    pub flash: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Self { context: 8192, batch: 512, cache: Cache::F16, flash: true }
    }
}

/// A model, as far as memory and speed are concerned.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Model {
    pub params: f64,
    pub layers: u32,
    pub embd: u32,
    pub heads: u32,
    pub vocab: u32,
    /// Longest conversation it was trained for, in tokens.
    pub context: u32,
    /// Numbers kept for each token of the conversation: keys and values of every layer.
    pub keys: u64,
    /// The same, in the layers that only look at the last `window` tokens.
    pub window_keys: u64,
    pub window: u32,
    /// Fixed memory of the layers that summarize the conversation instead of keeping it, in bytes.
    pub state: u64,
    /// Mixture of experts: how many exist and how many each token uses. Zero in the other models.
    pub experts: u32,
    pub experts_used: u32,
    /// Part of the weights that is in the experts.
    pub expert_share: f64,
    /// Part of the weights in tables that are only looked up. They stay in RAM and cost almost nothing.
    pub lookup_share: f64,
}

/// Bytes of the weights, by what happens to them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Weights {
    pub total: f64,
    pub experts: f64,
    pub lookup: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Need {
    pub weights: u64,
    pub cache: u64,
    /// Working memory of the calculation.
    pub work: u64,
    /// What the driver takes to open the program on the card.
    pub driver: u64,
    pub total: u64,
}

/// The conversation is kept in blocks of 256 tokens.
fn cells(tokens: u32) -> f64 {
    tokens.div_ceil(256) as f64 * 256.0
}

impl Model {
    pub fn is_moe(&self) -> bool {
        self.experts > 0 && self.expert_share > 0.0
    }

    pub fn bytes(&self, q: &Quant) -> f64 {
        self.params * q.bits / 8.0
    }

    pub fn weights(&self, bytes: f64) -> Weights {
        Weights { total: bytes, experts: bytes * self.expert_share, lookup: bytes * self.lookup_share }
    }

    /// Part of the experts that a token reads.
    fn used(&self) -> f64 {
        if self.experts == 0 {
            1.0
        } else {
            (self.experts_used as f64 / self.experts as f64).clamp(0.0, 1.0)
        }
    }

    /// Bytes read from memory to generate one token.
    pub fn read(&self, w: &Weights) -> f64 {
        (w.total - w.lookup - w.experts).max(0.0) + w.experts * self.used()
    }

    /// Memory of the conversation (KV cache), in bytes.
    pub fn cache(&self, s: &Setup) -> f64 {
        let near = s.context.min(self.window.saturating_add(s.batch));
        (self.keys as f64 * cells(s.context) + self.window_keys as f64 * cells(near)) * s.cache.bytes()
            + self.state as f64
    }

    /// Working memory: the numbers of each layer for the whole batch, plus the table of who sees whom. Without Flash
    /// Attention, that table exists once per head. Adjusted to what llama.cpp 1.2 reserves (see the tests).
    pub fn work(&self, s: &Setup) -> f64 {
        let batch = s.batch.min(s.context) as f64;
        let layer = self.embd as f64 * batch * 4.0;
        let table = cells(s.context) * batch;
        if s.flash {
            16.0 * layer + table * 2.0
        } else {
            8.0 * layer + table * (self.heads as f64 + 1.0) * 4.0
        }
    }

    /// Everything on the card.
    pub fn need(&self, bytes: f64, s: &Setup) -> Need {
        let (weights, cache, work) = (bytes - self.weights(bytes).lookup, self.cache(s), self.work(s));
        Need {
            weights: weights as u64,
            cache: cache as u64,
            work: work as u64,
            driver: DRIVER as u64,
            total: (weights + cache + work + DRIVER) as u64,
        }
    }
}

/// Available memory, in bytes, and bandwidth, in GB/s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub bytes: f64,
    pub gbps: f64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// Fits entirely in VRAM.
    Gpu,
    /// Part in VRAM, part in RAM.
    Split,
    /// Only in RAM, calculated by the CPU or by the integrated GPU.
    Ram,
    No,
}

/// The best way to open a model with the memory there is.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub fit: Fit,
    /// Layers on the card (`--n-gpu-layers`), out of `layers`. The last one is the output.
    pub on_gpu: u32,
    pub layers: u32,
    /// Only with experts: layers whose experts stay in RAM so that the rest fits on the card (`--n-cpu-moe`).
    pub cpu_moe: u32,
    /// Part of the weights on the card, from 0 to 1.
    pub share: f64,
    pub vram: u64,
    pub ram: u64,
    /// Estimated range of tokens per second.
    pub tokens: Option<(f64, f64)>,
}

/// Estimated range of tokens per second for what is read from each memory, in bytes per token.
pub fn speed(gpu: Option<(f64, f64)>, ram: (f64, f64)) -> (f64, f64) {
    let time = |efficiency: f64, step: f64| {
        let read = |(bytes, gbps): (f64, f64)| if bytes > 0.0 { bytes / (gbps * GB * efficiency) } else { 0.0 };
        1.0 / (gpu.map_or(0.0, read) + read(ram) + step)
    };
    (time(EFFICIENCY.0, STEP.0), time(EFFICIENCY.1, STEP.1))
}

/// One way of dividing the model: `on_gpu` layers on the card, the experts of `cpu_moe` of them in RAM.
pub fn divide(m: &Model, bytes: f64, s: &Setup, on_gpu: u32, cpu_moe: u32, gpu: Option<Room>, ram: Room) -> Plan {
    let w = m.weights(bytes);
    let count = m.layers.max(1) as f64;
    let (body, experts) = (w.total - w.lookup - w.experts, w.experts);
    // The output isn't separated in the size of the file: it counts as one more layer.
    let layer = body / (count + 1.0);
    let moe_on_card = on_gpu.min(m.layers).saturating_sub(cpu_moe) as f64 / count;
    let on_card = layer * on_gpu as f64 + experts * moe_on_card;
    let cache = m.cache(s);
    let cache_on_card = cache * on_gpu.min(m.layers) as f64 / count;
    let vram = if on_gpu == 0 { 0.0 } else { on_card + cache_on_card + m.work(s) + DRIVER };
    let all_on_card = on_gpu > m.layers && cpu_moe == 0;
    let rest = w.total - on_card - if all_on_card { w.lookup } else { 0.0 };
    let in_ram = rest + cache - cache_on_card + if all_on_card { 0.0 } else { CPU_WORK };
    let read_card = layer * on_gpu as f64 + experts * moe_on_card * m.used();
    let read_ram = (m.read(&w) - read_card).max(0.0);
    let fits_card = gpu.is_some_and(|g| vram <= g.bytes) || on_gpu == 0;
    let fit = match () {
        _ if !fits_card => Fit::No,
        _ if all_on_card => Fit::Gpu,
        _ if in_ram > ram.bytes => Fit::No,
        _ if on_gpu > 0 => Fit::Split,
        _ => Fit::Ram,
    };
    let tokens = (fit != Fit::No).then(|| {
        let card = gpu.filter(|_| on_gpu > 0).map(|g| (read_card, g.gbps));
        speed(card, (if all_on_card { 0.0 } else { read_ram }, ram.gbps))
    });
    let share = if w.total > w.lookup { on_card / (w.total - w.lookup) } else { 0.0 };
    Plan { fit, on_gpu, layers: m.layers + 1, cpu_moe, share, vram: vram as u64, ram: in_ram.max(0.0) as u64, tokens }
}

/// Finds the division with the most of the model on the card. With experts, it's better to keep only them in RAM: they are
/// most of the size and little of what each token reads.
pub fn plan(m: &Model, bytes: f64, s: &Setup, gpu: Option<Room>, ram: Room) -> Plan {
    let all = m.layers + 1;
    let of = |on_gpu, cpu_moe| divide(m, bytes, s, on_gpu, cpu_moe, gpu, ram);
    if gpu.is_some() {
        let whole = of(all, 0);
        if whole.fit == Fit::Gpu {
            return whole;
        }
        let by_layers = (1..all).rev().map(|n| of(n, 0)).find(|p| p.fit != Fit::No);
        let by_experts = m.is_moe().then(|| (1..=m.layers).map(|n| of(all, n)).find(|p| p.fit != Fit::No)).flatten();
        let fast = |p: &Plan| p.tokens.map_or(0.0, |t| t.1);
        let best = by_layers.into_iter().chain(by_experts).max_by(|a, b| fast(a).total_cmp(&fast(b)));
        if let Some(p) = best {
            return p;
        }
    }
    let p = of(0, 0);
    Plan { share: 0.0, ..p }
}

/// Speed with each number of layers on the card, to show what every layer that goes to RAM costs.
pub fn curve(m: &Model, bytes: f64, s: &Setup, gpu: Room, ram: Room) -> Vec<Plan> {
    let free = |r: Room| Room { bytes: f64::INFINITY, ..r };
    (0..=m.layers + 1).map(|n| divide(m, bytes, s, n, 0, Some(free(gpu)), free(ram))).collect()
}

/// Typical models of each size, for when only the number of parameters is known.
const TYPICAL: [(f64, u32, u32, u32, u64); 8] = [
    // billions, layers, embd, heads, keys
    (1.24, 16, 2048, 32, 16 * 8 * 64 * 2),
    (3.21, 28, 3072, 24, 28 * 8 * 128 * 2),
    (8.03, 32, 4096, 32, 32 * 8 * 128 * 2),
    (13.51, 40, 5120, 32, 40 * 8 * 128 * 2),
    (23.57, 40, 5120, 32, 40 * 8 * 128 * 2),
    (32.76, 64, 5120, 64, 64 * 8 * 128 * 2),
    (70.55, 80, 8192, 64, 80 * 8 * 128 * 2),
    (122.6, 88, 12288, 96, 88 * 8 * 128 * 2),
];

/// A model with `billions` of parameters and the shape of the closest common size.
pub fn typical(billions: f64) -> Model {
    let away = |b: f64| (b / billions.max(0.01)).ln().abs();
    let &(_, layers, embd, heads, keys) =
        TYPICAL.iter().min_by(|a, b| away(a.0).total_cmp(&away(b.0))).expect("the table isn't empty");
    Model { params: billions * GB, layers, embd, heads, keys, context: 131072, ..Default::default() }
}

/// How the work is divided between cards (`--tensor-split`): in proportion to the free memory of each one.
pub fn split(free: &[f64]) -> Vec<f64> {
    let room: Vec<f64> = free.iter().map(|f| (f - DRIVER).max(0.0)).collect();
    let total: f64 = room.iter().sum();
    room.iter().map(|r| if total > 0.0 { r / total } else { 0.0 }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Llama 3.1 8B: the numbers come from its GGUF.
    pub fn llama_8b() -> Model {
        Model { lookup_share: 0.0, ..typical(8.03) }
    }

    /// gpt-oss-20b: 91% of the weights in experts, 4 of 32 used per token.
    fn gpt_oss() -> Model {
        Model {
            params: 20.91 * GB,
            layers: 24,
            embd: 2880,
            heads: 64,
            context: 131072,
            keys: 12 * 8 * 64 * 2,
            window_keys: 12 * 8 * 64 * 2,
            window: 128,
            experts: 32,
            experts_used: 4,
            expert_share: 0.914,
            ..Default::default()
        }
    }

    const NONE: Room = Room { bytes: 0.0, gbps: 1.0 };

    #[test]
    fn the_cache_matches_what_llama_cpp_prints() {
        // "llama_kv_cache: size = 1024.00 MiB (8192 cells, 32 layers, 1/1 seqs), K (f16): 512.00 MiB, V (f16): 512.00 MiB"
        let m = llama_8b();
        let s = Setup::default();
        assert_eq!(m.cache(&s) / MIB, 1024.0);
        assert_eq!(m.cache(&Setup { cache: Cache::Q8, ..s }) / MIB, 544.0);
        assert_eq!(m.cache(&Setup { cache: Cache::Q4, ..s }) / MIB, 288.0);
        // The conversation is kept in blocks of 256 tokens.
        assert_eq!(m.cache(&Setup { context: 8000, ..s }), m.cache(&s));
    }

    #[test]
    fn the_working_memory_is_close_to_what_llama_cpp_reserves() {
        // "compute buffer size", printed by llama-server 1.2 for real files: embd, heads, context, batch, flash, MiB.
        let printed = [
            (576, 9, 4096, 512, true, 18.64),     // SmolLM2 135M
            (576, 9, 8192, 2048, true, 90.57),    // SmolLM2 135M
            (576, 9, 8192, 512, false, 166.39),   // SmolLM2 135M
            (1024, 8, 32768, 512, true, 67.02),   // Qwen3.5 0.8B
            (1024, 8, 32768, 512, false, 600.02), // Qwen3.5 0.8B
            (4096, 32, 8192, 512, true, 132.02),  // Llama 3.1 8B
            (4096, 32, 8192, 512, false, 572.01), // Llama 3.1 8B
            (3840, 16, 8192, 512, true, 137.03),  // Gemma 4 12B
            (5120, 24, 8192, 512, true, 160.02),  // Qwen3.8 27B
        ];
        for (embd, heads, context, batch, flash, real) in printed {
            let m = Model { embd, heads, ..Default::default() };
            let mib = m.work(&Setup { context, batch, flash, cache: Cache::F16 }) / MIB;
            assert!(
                (mib - real).abs() < 12.0 + real * 0.05,
                "{embd} {context} {batch} {flash}: {mib} instead of {real}"
            );
        }
    }

    #[test]
    fn a_window_stops_the_cache_from_growing() {
        let m = gpt_oss();
        let at = |context| m.cache(&Setup { context, ..Default::default() });
        let full = |tokens: f64| (12 * 8 * 64 * 2 * 2) as f64 * tokens;
        assert_eq!(at(8192), full(8192.0) + full(768.0));
        assert_eq!(at(131072) - at(8192), full(131072.0 - 8192.0));
        // A conversation shorter than the window doesn't need it whole.
        assert_eq!(at(256), 2.0 * full(256.0));
    }

    #[test]
    fn a_dense_model_that_fits_reads_everything_from_the_card() {
        // RTX 3060 laptop: 6 GB of VRAM at 336 GB/s. 8B in Q4 with a short conversation doesn't fit; 3B does.
        let (gpu, ram) = (Room { bytes: 5.6 * GB, gbps: 336.0 }, Room { bytes: 12.0 * GB, gbps: 42.0 });
        let m = typical(3.21);
        let p = plan(&m, 2.02 * GB, &Setup::default(), Some(gpu), ram);
        assert_eq!((p.fit, p.on_gpu, p.layers, p.cpu_moe), (Fit::Gpu, 29, 29, 0));
        assert_eq!((p.share, p.ram), (1.0, 0));
        let (low, high) = p.tokens.unwrap();
        // 2.02 GB in 336 GB/s take 6 ms.
        assert!((79.0..83.0).contains(&low) && (130.0..137.0).contains(&high), "{low} {high}");
        let need = m.need(2.02 * GB, &Setup::default());
        assert_eq!(p.vram, need.total);
        assert_eq!(need.weights + need.cache + need.work + need.driver, need.total);
    }

    #[test]
    fn every_layer_in_ram_costs_speed() {
        let (gpu, ram) = (Room { bytes: 5.6 * GB, gbps: 336.0 }, Room { bytes: 12.0 * GB, gbps: 42.0 });
        let (m, s, bytes) = (llama_8b(), Setup::default(), 4.92 * GB);
        let p = plan(&m, bytes, &s, Some(gpu), ram);
        assert_eq!((p.fit, p.layers), (Fit::Split, 33));
        assert!(p.on_gpu > 20 && p.on_gpu < 33, "{p:?}");
        assert!(p.vram as f64 <= gpu.bytes && p.tokens.unwrap().1 < 45.0, "{p:?}");
        // One more layer wouldn't fit.
        assert_eq!(divide(&m, bytes, &s, p.on_gpu + 1, 0, Some(gpu), ram).fit, Fit::No);
        let c = curve(&m, bytes, &s, gpu, ram);
        assert_eq!(c.len(), 34);
        assert!(c.windows(2).all(|w| w[0].tokens.unwrap().1 < w[1].tokens.unwrap().1));
        assert_eq!(c[p.on_gpu as usize].tokens, p.tokens);
    }

    #[test]
    fn experts_stay_in_ram_before_whole_layers_do() {
        let (gpu, ram) = (Room { bytes: 7.5 * GB, gbps: 336.0 }, Room { bytes: 28.0 * GB, gbps: 60.0 });
        let m = gpt_oss();
        let p = plan(&m, 12.11 * GB, &Setup::default(), Some(gpu), ram);
        assert_eq!((p.fit, p.on_gpu), (Fit::Split, 25));
        assert!(p.cpu_moe > 0 && p.cpu_moe < 24, "{p:?}");
        let by_layers = (1..25).rev().map(|n| divide(&m, 12.11 * GB, &Setup::default(), n, 0, Some(gpu), ram));
        let by_layers = by_layers.into_iter().find(|p| p.fit != Fit::No).unwrap();
        assert!(by_layers.tokens.unwrap().1 < p.tokens.unwrap().1);
        // Each token reads 1 of every 8 bytes of the experts.
        let w = m.weights(12.11 * GB);
        assert!((m.read(&w) / GB - 2.42).abs() < 0.02, "{}", m.read(&w));
    }

    #[test]
    fn without_a_card_it_uses_ram_and_too_big_is_said() {
        let ram = Room { bytes: 28.0 * GB, gbps: 60.0 };
        let p = plan(&llama_8b(), 4.92 * GB, &Setup::default(), None, ram);
        assert_eq!((p.fit, p.on_gpu, p.vram, p.share), (Fit::Ram, 0, 0, 0.0));
        let t = p.tokens.unwrap();
        assert!((6.0..7.0).contains(&t.0) && (9.5..10.5).contains(&t.1), "{t:?}");
        let big = plan(&typical(70.55), 42.52 * GB, &Setup::default(), None, ram);
        assert_eq!((big.fit, big.tokens), (Fit::No, None));
        let none = plan(&typical(70.55), 42.52 * GB, &Setup::default(), Some(Room { bytes: 6e9, gbps: 300.0 }), NONE);
        assert_eq!(none.fit, Fit::No);
    }

    #[test]
    fn a_table_that_is_only_looked_up_stays_out_of_the_card() {
        let m = Model { lookup_share: 0.4, ..typical(8.03) };
        let need = m.need(10.0 * GB, &Setup::default());
        assert_eq!(need.weights, 6_000_000_000);
        assert_eq!(m.read(&m.weights(10.0 * GB)), 6.0 * GB);
    }

    #[test]
    fn sizes_follow_the_bits_of_each_format() {
        let m = llama_8b();
        let gb = |id| (m.bytes(quant(id).unwrap()) / GB * 100.0).round() / 100.0;
        assert_eq!((gb("FP16"), gb("Q8_0"), gb("Q4_K_M"), gb("iq2_xxs")), (16.06, 8.53, 4.91, 2.39));
        assert!(quant("Q9").is_none());
        // Only two formats have no official loss.
        assert_eq!(QUANTS.iter().filter(|q| q.loss.is_none()).count(), 2);
    }

    #[test]
    fn picks_the_typical_shape_of_a_size() {
        assert_eq!((typical(7.0).layers, typical(1.0).layers, typical(200.0).layers), (32, 16, 88));
        assert_eq!(typical(7.0).params, 7.0 * GB);
        assert_eq!(typical(0.0).layers, 16);
    }

    #[test]
    fn divides_the_work_by_the_free_memory() {
        let s = split(&[24.35 * GB, 8.35 * GB]);
        assert!((s[0] - 0.75).abs() < 1e-9 && (s[1] - 0.25).abs() < 1e-9, "{s:?}");
        assert_eq!(split(&[0.0]), [0.0]);
    }
}
