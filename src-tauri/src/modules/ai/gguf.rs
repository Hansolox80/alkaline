//! Reader of GGUF, the file format of the models that llama.cpp runs. It reads only the header (what the model is and where
//! each tensor is), so a 40 GB model opens in an instant and nothing goes to RAM or VRAM.
//!
//! These files come from the internet: every size written in them is compared with the size of the file before it is used.

use crate::core::llm::Model;
use crate::core::{win, ApiError};
use crate::i18n::msg;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::{Path, PathBuf};

/// Longest text that is kept. The rules of the conversation (chat template) have a few dozen KB.
const TEXT: u64 = 1 << 20;
/// Longest list whose values are kept: there is one value per layer. Of the vocabulary, only the size matters.
const LIST: u64 = 4096;
const MAX_DIMS: u32 = 4;

#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Bad {
    /// Another kind of file.
    NotGguf,
    /// Version 1, from 2023, or one that doesn't exist yet.
    Version(u32),
    /// Made for processors that read the bytes in the opposite order.
    BigEndian,
    /// The file ends in the middle of the header, or the header doesn't make sense.
    Header,
    /// Only in the cloud. Not even the beginning is read, because Windows would download the whole file.
    Cloud,
    /// Moved or deleted.
    Gone,
    Io(String),
}

impl From<std::io::Error> for Bad {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::UnexpectedEof => Self::Header,
            std::io::ErrorKind::NotFound => Self::Gone,
            _ => Self::Io(e.to_string()),
        }
    }
}

impl From<Bad> for ApiError {
    fn from(b: Bad) -> Self {
        ApiError::invalid(match b {
            Bad::NotGguf => msg::gguf_not(),
            Bad::Version(v) => msg::gguf_version(v),
            Bad::BigEndian => msg::gguf_big_endian(),
            Bad::Header => msg::gguf_header(),
            Bad::Cloud => msg::gguf_in_cloud(),
            Bad::Gone => msg::win_file_gone(),
            Bad::Io(e) => return ApiError::new(crate::i18n::Text::plain(e)),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Uint(u64),
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(String),
    /// Size of the list and, when it is short and not made of texts, its values.
    List(u64, Vec<Value>),
}

impl Value {
    pub fn uint(&self) -> Option<u64> {
        match self {
            Self::Uint(v) => Some(*v),
            Self::Int(v) => u64::try_from(*v).ok(),
            Self::Bool(v) => Some(*v as u64),
            _ => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tensor {
    pub name: String,
    pub dims: Vec<u64>,
    pub kind: u32,
    /// Position inside the data part of the file.
    pub offset: u64,
}

impl Tensor {
    pub fn count(&self) -> u64 {
        self.dims.iter().fold(1, |a: u64, d| a.saturating_mul(*d))
    }

    /// Size in the file, if this version knows the format.
    pub fn bytes(&self) -> Option<u64> {
        let (_, block, size) = kind(self.kind)?;
        self.dims[0].is_multiple_of(block).then(|| (self.count() / block).saturating_mul(size))
    }
}

/// Four bits with one scale for each 32 numbers. gpt-oss was the first model released in it.
const MXFP4: u32 = 39;

/// Formats of the numbers: name, numbers per block and bytes per block.
pub fn kind(id: u32) -> Option<(&'static str, u64, u64)> {
    Some(match id {
        0 => ("F32", 1, 4),
        1 => ("F16", 1, 2),
        2 => ("Q4_0", 32, 18),
        3 => ("Q4_1", 32, 20),
        6 => ("Q5_0", 32, 22),
        7 => ("Q5_1", 32, 24),
        8 => ("Q8_0", 32, 34),
        9 => ("Q8_1", 32, 36),
        10 => ("Q2_K", 256, 84),
        11 => ("Q3_K", 256, 110),
        12 => ("Q4_K", 256, 144),
        13 => ("Q5_K", 256, 176),
        14 => ("Q6_K", 256, 210),
        15 => ("Q8_K", 256, 292),
        16 => ("IQ2_XXS", 256, 66),
        17 => ("IQ2_XS", 256, 74),
        18 => ("IQ3_XXS", 256, 98),
        19 => ("IQ1_S", 256, 50),
        20 => ("IQ4_NL", 32, 18),
        21 => ("IQ3_S", 256, 110),
        22 => ("IQ2_S", 256, 82),
        23 => ("IQ4_XS", 256, 136),
        24 => ("I8", 1, 1),
        25 => ("I16", 1, 2),
        26 => ("I32", 1, 4),
        27 => ("I64", 1, 8),
        28 => ("F64", 1, 8),
        29 => ("IQ1_M", 256, 56),
        30 => ("BF16", 1, 2),
        34 => ("TQ1_0", 256, 54),
        35 => ("TQ2_0", 256, 66),
        MXFP4 => ("MXFP4", 32, 17),
        40 => ("NVFP4", 64, 36),
        41 => ("Q1_0", 128, 18),
        42 => ("Q2_0", 64, 18),
        43 => ("F8_E4M3", 1, 1),
        143 => ("PTQ1_0", 128, 28),
        _ => return None,
    })
}

/// Name of the quantization of the whole file (`general.file_type`).
pub fn file_type(id: u64) -> Option<&'static str> {
    Some(match id {
        0 => "F32",
        1 => "F16",
        2 => "Q4_0",
        3 => "Q4_1",
        7 => "Q8_0",
        8 => "Q5_0",
        9 => "Q5_1",
        10 => "Q2_K",
        11 => "Q3_K_S",
        12 => "Q3_K_M",
        13 => "Q3_K_L",
        14 => "Q4_K_S",
        15 => "Q4_K_M",
        16 => "Q5_K_S",
        17 => "Q5_K_M",
        18 => "Q6_K",
        19 => "IQ2_XXS",
        20 => "IQ2_XS",
        21 => "Q2_K_S",
        22 => "IQ3_XS",
        23 => "IQ3_XXS",
        24 => "IQ1_S",
        25 => "IQ4_NL",
        26 => "IQ3_S",
        27 => "IQ3_M",
        28 => "IQ2_S",
        29 => "IQ2_M",
        30 => "IQ4_XS",
        31 => "IQ1_M",
        32 => "BF16",
        36 => "TQ1_0",
        37 => "TQ2_0",
        38 => "MXFP4",
        39 => "NVFP4",
        40 => "Q1_0",
        41 => "Q2_0",
        42 => "F8_E4M3",
        143 => "PTQ1_0",
        _ => return None,
    })
}

struct Input<R> {
    r: BufReader<R>,
    at: u64,
    size: u64,
}

impl<R: Read + Seek> Input<R> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], Bad> {
        let mut b = [0; N];
        self.r.read_exact(&mut b)?;
        self.at += N as u64;
        Ok(b)
    }

    fn u32(&mut self) -> Result<u32, Bad> {
        Ok(u32::from_le_bytes(self.take()?))
    }

    fn u64(&mut self) -> Result<u64, Bad> {
        Ok(u64::from_le_bytes(self.take()?))
    }

    /// `n` items of at least `each` bytes have to fit in what is left of the file.
    fn room(&self, n: u64, each: u64) -> Result<(), Bad> {
        match n.checked_mul(each) {
            Some(b) if b <= self.size - self.at => Ok(()),
            _ => Err(Bad::Header),
        }
    }

    fn skip(&mut self, n: u64) -> Result<(), Bad> {
        self.room(n, 1)?;
        self.r.seek_relative(i64::try_from(n).map_err(|_| Bad::Header)?)?;
        self.at += n;
        Ok(())
    }

    fn text(&mut self) -> Result<String, Bad> {
        let n = self.u64()?;
        self.room(n, 1)?;
        let mut b = vec![0; n.min(TEXT) as usize];
        self.r.read_exact(&mut b)?;
        self.at += b.len() as u64;
        self.skip(n - b.len() as u64)?;
        Ok(String::from_utf8_lossy(&b).into_owned())
    }

    fn value(&mut self, kind: u32, depth: u32) -> Result<Value, Bad> {
        Ok(match kind {
            0 => Value::Uint(self.take::<1>()?[0] as u64),
            1 => Value::Int(i8::from_le_bytes(self.take()?) as i64),
            2 => Value::Uint(u16::from_le_bytes(self.take()?) as u64),
            3 => Value::Int(i16::from_le_bytes(self.take()?) as i64),
            4 => Value::Uint(self.u32()? as u64),
            5 => Value::Int(i32::from_le_bytes(self.take()?) as i64),
            6 => Value::Float(f32::from_le_bytes(self.take()?) as f64),
            7 => Value::Bool(self.take::<1>()?[0] != 0),
            8 => Value::Text(self.text()?),
            9 if depth < 4 => {
                let (of, len) = (self.u32()?, self.u64()?);
                let each = [1, 1, 2, 2, 4, 4, 4, 1, 8, 12, 8, 8, 8].get(of as usize).copied().ok_or(Bad::Header)?;
                self.room(len, each)?;
                let mut items = vec![];
                match of {
                    // Texts are only counted: the vocabulary has hundreds of thousands.
                    8 => {
                        for _ in 0..len {
                            let n = self.u64()?;
                            self.skip(n)?;
                        }
                    }
                    9 => {
                        for _ in 0..len {
                            self.value(9, depth + 1)?;
                        }
                    }
                    _ if len <= LIST => {
                        for _ in 0..len {
                            items.push(self.value(of, depth + 1)?);
                        }
                    }
                    _ => self.skip(len * each)?,
                }
                Value::List(len, items)
            }
            10 => Value::Uint(self.u64()?),
            11 => Value::Int(i64::from_le_bytes(self.take()?)),
            12 => Value::Float(f64::from_le_bytes(self.take()?)),
            _ => return Err(Bad::Header),
        })
    }
}

#[derive(Clone, Debug)]
pub struct Gguf {
    pub version: u32,
    /// Size of the file.
    pub size: u64,
    pub values: BTreeMap<String, Value>,
    pub tensors: Vec<Tensor>,
    /// Where the data starts.
    pub data: u64,
    pub alignment: u64,
}

impl Gguf {
    pub fn open(path: &Path) -> Result<Self, Bad> {
        if win::only_in_cloud(path) {
            return Err(Bad::Cloud);
        }
        let f = File::open(path)?;
        let size = f.metadata()?.len();
        Self::read(f, size)
    }

    fn read(from: impl Read + Seek, size: u64) -> Result<Self, Bad> {
        let mut i = Input { r: BufReader::with_capacity(256 << 10, from), at: 0, size };
        if size < 24 || &i.take::<4>()? != b"GGUF" {
            return Err(Bad::NotGguf);
        }
        let version = i.u32()?;
        match version {
            2 | 3 => {}
            v if v.swap_bytes() <= 3 => return Err(Bad::BigEndian),
            v => return Err(Bad::Version(v)),
        }
        let (tensors, pairs) = (i.u64()?, i.u64()?);
        // The shortest tensor and the shortest value that exist.
        i.room(tensors, 24)?;
        i.room(pairs, 13)?;
        let mut values = BTreeMap::new();
        for _ in 0..pairs {
            let key = i.text()?;
            let kind = i.u32()?;
            values.insert(key, i.value(kind, 0)?);
        }
        let list = (0..tensors)
            .map(|_| {
                let name = i.text()?;
                let n = i.u32()?;
                if n == 0 || n > MAX_DIMS {
                    return Err(Bad::Header);
                }
                let dims = (0..n).map(|_| i.u64()).collect::<Result<Vec<_>, _>>()?;
                // No model gets close to this, and the product of the dimensions stays far from the limit of 64 bits.
                if dims.iter().try_fold(1u64, |a, d| a.checked_mul(*d)).is_none_or(|p| p > 1 << 48) {
                    return Err(Bad::Header);
                }
                Ok(Tensor { name, dims, kind: i.u32()?, offset: i.u64()? })
            })
            .collect::<Result<Vec<_>, Bad>>()?;
        let alignment = match values.get("general.alignment").and_then(Value::uint) {
            None => 32,
            Some(a) if a.is_power_of_two() && a <= 1 << 20 => a,
            Some(_) => return Err(Bad::Header),
        };
        Ok(Self { version, size, values, tensors: list, data: i.at.next_multiple_of(alignment), alignment })
    }

    pub fn arch(&self) -> Option<&str> {
        self.text("general.architecture")
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        self.values.get(key).and_then(Value::text).map(str::trim).filter(|s| !s.is_empty())
    }

    pub fn uint(&self, key: &str) -> Option<u64> {
        self.values.get(key).and_then(Value::uint)
    }

    /// A value of the architecture, such as "llama.block_count".
    fn of(&self, key: &str) -> Option<&Value> {
        self.values.get(&format!("{}.{key}", self.arch()?))
    }

    fn number(&self, key: &str) -> Option<u64> {
        self.of(key).and_then(Value::uint)
    }

    /// The value for a layer: some models write one number for all of them, others write a list.
    fn layer(&self, key: &str, i: usize) -> Option<u64> {
        match self.of(key)? {
            Value::List(_, v) => v.get(i).and_then(Value::uint),
            v => v.uint(),
        }
    }

    pub fn params(&self) -> u64 {
        self.tensors.iter().fold(0, |a: u64, t| a.saturating_add(t.count()))
    }

    /// Part number and how many parts the model was divided into.
    pub fn part(&self) -> (u64, u64) {
        let count = self.uint("split.count").unwrap_or(1).max(1);
        (self.uint("split.no").map_or(1, |n| n.saturating_add(1)), count)
    }

    /// Where the file has to end, if this version knows every format in it.
    pub fn end(&self) -> Option<u64> {
        let ends = self.tensors.iter().map(|t| t.offset.checked_add(t.bytes()?)?.checked_add(self.data));
        ends.collect::<Option<Vec<_>>>().map(|v| v.into_iter().max().unwrap_or(self.data))
    }
}

/// What the check of the structure found.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Integrity {
    Ok,
    /// The download stopped in the middle: the last tensors are missing.
    Truncated {
        missing: u64,
    },
    /// The tensors overlap or leave holes: the file was damaged or assembled wrongly.
    Scrambled,
    /// It has a format of numbers that this version doesn't know.
    Unknown,
}

pub fn check(g: &Gguf) -> Integrity {
    let mut at = 0u64;
    let mut order: Vec<&Tensor> = g.tensors.iter().collect();
    order.sort_by_key(|t| t.offset);
    for t in order {
        let Some(bytes) = t.bytes() else { return Integrity::Unknown };
        if t.offset != at {
            return Integrity::Scrambled;
        }
        // Past the largest number there is no file.
        let Some(next) = at.checked_add(bytes).and_then(|a| a.checked_next_multiple_of(g.alignment)) else {
            return Integrity::Scrambled;
        };
        at = next;
    }
    match g.end() {
        Some(end) if end > g.size => Integrity::Truncated { missing: end - g.size },
        _ => Integrity::Ok,
    }
}

/// The other parts of a model divided into several files: "x-00001-of-00003.gguf".
pub fn parts(path: &Path) -> Vec<PathBuf> {
    let alone = || vec![path.to_path_buf()];
    let Some(stem) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".gguf")) else {
        return alone();
    };
    let digits = |s: &str| (s.len() == 5).then(|| s.parse::<u32>().ok()).flatten();
    let Some((rest, count)) = stem.rsplit_once("-of-").and_then(|(r, c)| Some((r, digits(c)?))) else {
        return alone();
    };
    let Some((base, _)) = rest.rsplit_once('-').filter(|(_, n)| digits(n).is_some()) else { return alone() };
    if !(2..=999).contains(&count) {
        return alone();
    }
    (1..=count).map(|i| path.with_file_name(format!("{base}-{i:05}-of-{count:05}.gguf"))).collect()
}

/// Architectures that repeat the pattern "all the layers look at a window, except one in every N", without writing the
/// pattern in the file. The numbers come from llama.cpp.
fn window_period(arch: &str) -> Option<u64> {
    Some(match arch {
        "gemma2" | "gpt-oss" => 2,
        "gemma3" | "gemma-embedding" => 6,
        "gemma3n" => 5,
        "cohere2" | "olmo2" | "exaone4" | "exaone-moe" | "llama4" | "mellum" | "afmoe" | "smallthinker" => 4,
        "plamo3" => 8,
        _ => return None,
    })
}

/// Memory and speed of the model, from the headers of all its parts.
pub fn model(all: &[Gguf]) -> Model {
    let Some(g) = all.first() else { return Model::default() };
    let n = |key: &str| g.number(key).unwrap_or(0);
    let tensors = || all.iter().flat_map(|g| &g.tensors);
    // The layers that guess the next tokens (MTP) are only loaded on request.
    let layers = n("block_count").saturating_sub(n("nextn_predict_layers")).min(LIST);
    let heads = g.layer("attention.head_count", 0).unwrap_or(0);
    let embd = n("embedding_length");
    let default = embd.checked_div(heads).unwrap_or(0);
    let key = g.number("attention.key_length").unwrap_or(default);
    let value = g.number("attention.value_length").unwrap_or(default);
    let near =
        (g.number("attention.key_length_swa").unwrap_or(key), g.number("attention.value_length_swa").unwrap_or(value));
    let arch = g.arch().unwrap_or("");
    let window = n("attention.sliding_window");
    let windowed = |i: u64| {
        window > 0
            && match g.of("attention.sliding_window_pattern") {
                Some(Value::List(..)) => g.layer("attention.sliding_window_pattern", i as usize) == Some(1),
                Some(v) => v.uint().is_some_and(|p| p > 0 && i % p < p - 1),
                None => window_period(arch).is_some_and(|p| i % p < p - 1),
            }
    };
    // Layers that summarize the conversation instead of keeping it.
    let hybrid = matches!(arch, "qwen3next" | "qwen35" | "qwen35moe" | "qwen4exp");
    let recurrent = |i: u64| match g.of("attention.recurrent_layers") {
        Some(Value::List(..)) => g.layer("attention.recurrent_layers", i as usize) == Some(1),
        _ if hybrid => !(i + 1).is_multiple_of(g.number("full_attention_interval").unwrap_or(4).max(1)),
        _ => false,
    };
    let shared = if arch == "gemma3n" { layers.saturating_sub(20) } else { n("attention.shared_kv_layers") };
    let (mut keys, mut window_keys, mut summaries) = (0, 0, 0);
    for i in 0..layers {
        let kv = g.layer("attention.head_count_kv", i as usize).unwrap_or(heads);
        if recurrent(i) || kv == 0 {
            summaries += 1;
        } else if i >= layers.saturating_sub(shared) {
            // It reads what an earlier layer kept.
        } else if windowed(i) {
            window_keys = kv.saturating_mul(near.0.saturating_add(near.1)).saturating_add(window_keys);
        } else {
            keys = kv.saturating_mul(key.saturating_add(value)).saturating_add(keys);
        }
    }
    let (conv, inner) = (n("ssm.conv_kernel").saturating_sub(1), n("ssm.inner_size"));
    let states = n("ssm.state_size");
    let times = |a: u64, b: u64| a.saturating_mul(b);
    let summary = times(conv, times(2 * n("ssm.group_count").min(LIST), states).saturating_add(inner))
        .saturating_add(times(states, inner))
        .saturating_add(times(embd, n("shortconv.l_cache").saturating_sub(1)));

    let size = |f: &dyn Fn(&str) -> bool| -> f64 {
        tensors().filter(|t| f(&t.name)).map(|t| t.bytes().unwrap_or(0) as f64).sum()
    };
    let total = size(&|_| true).max(1.0);
    // Without an output of its own, the model uses the table of the input again, and then it has to be on the card.
    let own_output = tensors().any(|t| t.name == "output.weight");
    let table = |n: &str| n == "per_layer_token_embd.weight" || (own_output && n == "token_embd.weight");
    let expert = |n: &str| n.contains("_exps.");
    let used = g.number("expert_used_count").unwrap_or(0);
    let experts = if used > 0 { n("expert_count") } else { 0 };
    let count = |f: &dyn Fn(&str) -> bool| tensors().filter(|t| f(&t.name)).map(|t| t.count() as f64).sum::<f64>();
    let params = count(&|_| true);
    let in_experts = count(&expert);
    let is_moe = experts > 0 && in_experts > 0.0;
    let active = params - count(&table) - in_experts * (1.0 - (used as f64 / experts.max(1) as f64).min(1.0));
    let vocab = match g.values.get("tokenizer.ggml.tokens") {
        Some(Value::List(n, _)) => *n,
        _ => n("vocab_size"),
    };
    Model {
        params,
        layers: layers as u32,
        embd: embd as u32,
        heads: heads as u32,
        vocab: vocab as u32,
        context: n("context_length").min(u32::MAX as u64) as u32,
        keys,
        window_keys,
        window: if window_keys > 0 { window as u32 } else { 0 },
        state: times(summaries * 4, summary),
        experts: experts as u32,
        experts_used: used as u32,
        active: if is_moe { active } else { 0.0 },
        expert_share: size(&expert) / total,
        lookup_share: size(&table) / total,
        native: is_moe && tensors().filter(|t| expert(&t.name)).all(|t| t.kind == MXFP4),
    }
}

/// What the file is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Writes text.
    Text,
    /// Turns texts into numbers, for searches. It doesn't talk.
    Embedding,
    /// The eyes or the ears of another model (mmproj).
    Senses,
    /// A small change on top of another model (LoRA).
    Adapter,
    /// Images, vocabularies and the rest.
    Other,
}

fn role(g: &Gguf) -> Role {
    let arch = g.arch().unwrap_or_default();
    match g.text("general.type") {
        Some("mmproj") => return Role::Senses,
        Some("adapter") => return Role::Adapter,
        Some("vocab" | "imatrix") => return Role::Other,
        _ if arch == "clip" => return Role::Senses,
        _ => {}
    }
    // Only the models of texts say how many layers they have.
    if g.number("block_count").is_none() || g.number("embedding_length").is_none() {
        Role::Other
    } else if g.number("attention.causal") == Some(0) || g.number("pooling_type").is_some_and(|p| p > 0) {
        Role::Embedding
    } else {
        Role::Text
    }
}

/// What the inspector shows.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub version: u32,
    pub role: Role,
    pub parts: u64,
    pub bytes: u64,
    pub arch: String,
    pub name: Option<String>,
    pub author: Option<String>,
    pub license: Option<String>,
    pub quant: Option<String>,
    /// Average bits per weight.
    pub bits: f64,
    pub model: Model,
    /// Fewest and most heads that share the same keys (GQA).
    pub kv_heads: Option<(u64, u64)>,
    pub feed_forward: Option<u64>,
    pub tokenizer: Option<String>,
    /// Size of the rules of the conversation, in letters. Without them, the program has to guess the format.
    pub chat_template: Option<usize>,
    /// Formats used inside: name, tensors and bytes.
    pub kinds: Vec<(String, u32, u64)>,
}

pub fn info(all: &[Gguf]) -> Option<Info> {
    let g = all.first()?;
    let model = model(all);
    let mut kinds: BTreeMap<u32, (u32, u64)> = BTreeMap::new();
    for t in all.iter().flat_map(|g| &g.tensors) {
        let k = kinds.entry(t.kind).or_default();
        k.0 += 1;
        k.1 = k.1.saturating_add(t.bytes().unwrap_or(0));
    }
    let mut kinds: Vec<_> = kinds
        .into_iter()
        .map(|(id, (n, bytes))| (kind(id).map_or_else(|| format!("#{id}"), |k| k.0.to_string()), n, bytes))
        .collect();
    kinds.sort_by_key(|k| std::cmp::Reverse(k.2));
    let weights: f64 = kinds.iter().map(|k| k.2 as f64).sum();
    let heads: Vec<u64> = (0..model.layers as usize)
        .filter_map(|i| g.layer("attention.head_count_kv", i).or(g.layer("attention.head_count", i)))
        .filter(|h| *h > 0)
        .collect();
    let feed_forward = g.layer("feed_forward_length", 0).or(g.number("expert_feed_forward_length")).filter(|n| *n > 0);
    let own = |key: &str| g.text(key).map(str::to_string);
    let quant = g.uint("general.file_type").and_then(file_type).map(str::to_string);
    Some(Info {
        version: g.version,
        role: role(g),
        parts: all.len() as u64,
        bytes: all.iter().map(|g| g.size).sum(),
        arch: g.arch().unwrap_or("?").to_string(),
        name: own("general.name").or(own("general.basename")),
        author: own("general.author").or(own("general.organization")).or(own("general.quantized_by")),
        license: own("general.license.name").or(own("general.license")),
        quant,
        bits: if model.params > 0.0 { weights * 8.0 / model.params } else { 0.0 },
        kv_heads: heads.iter().min().copied().zip(heads.iter().max().copied()),
        feed_forward,
        tokenizer: own("tokenizer.ggml.model"),
        chat_template: g.text("tokenizer.chat_template").map(|t| t.chars().count()),
        kinds,
        model,
    })
}

/// Opens a model and the other parts of it.
pub fn open_all(path: &Path) -> Result<Vec<Gguf>, Bad> {
    parts(path).iter().map(|p| Gguf::open(p)).collect()
}

/// Writes small files for the tests.
#[cfg(test)]
pub mod sample {
    #[derive(Clone)]
    pub enum V {
        U(u32),
        F(f32),
        B(bool),
        S(&'static str),
        Texts(u64),
        Bools(Vec<bool>),
        Ints(Vec<i32>),
    }

    fn text(o: &mut Vec<u8>, s: &str) {
        o.extend((s.len() as u64).to_le_bytes());
        o.extend(s.as_bytes());
    }

    /// A GGUF file with these values and tensors: name, dimensions and format.
    pub fn file(version: u32, values: &[(&str, V)], tensors: &[(&str, &[u64], u32)]) -> Vec<u8> {
        let (mut o, data) = begin(version, values, tensors);
        o.resize(o.len().next_multiple_of(32) + data as usize, 7);
        o
    }

    /// Only the beginning of the file, for tensors of any size.
    pub fn header(version: u32, values: &[(&str, V)], tensors: &[(&str, &[u64], u32)]) -> Vec<u8> {
        begin(version, values, tensors).0
    }

    /// The header, and how many bytes come after it.
    fn begin(version: u32, values: &[(&str, V)], tensors: &[(&str, &[u64], u32)]) -> (Vec<u8>, u64) {
        let mut o = b"GGUF".to_vec();
        o.extend(version.to_le_bytes());
        o.extend((tensors.len() as u64).to_le_bytes());
        o.extend((values.len() as u64).to_le_bytes());
        for (k, v) in values {
            text(&mut o, k);
            let mut head = |kind: u32| o.extend(kind.to_le_bytes());
            match v {
                V::U(n) => (head(4), o.extend(n.to_le_bytes())).1,
                V::F(n) => (head(6), o.extend(n.to_le_bytes())).1,
                V::B(b) => (head(7), o.push(*b as u8)).1,
                V::S(s) => (head(8), text(&mut o, s)).1,
                V::Texts(n) => {
                    head(9);
                    head(8);
                    o.extend(n.to_le_bytes());
                    (0..*n).for_each(|i| text(&mut o, &format!("word {i}")));
                }
                V::Bools(b) => {
                    head(9);
                    head(7);
                    o.extend((b.len() as u64).to_le_bytes());
                    o.extend(b.iter().map(|b| *b as u8));
                }
                V::Ints(n) => {
                    head(9);
                    head(5);
                    o.extend((n.len() as u64).to_le_bytes());
                    n.iter().for_each(|n| o.extend(n.to_le_bytes()));
                }
            }
        }
        let mut at = 0u64;
        for (name, dims, kind) in tensors {
            text(&mut o, name);
            o.extend((dims.len() as u32).to_le_bytes());
            dims.iter().for_each(|d| o.extend(d.to_le_bytes()));
            o.extend(kind.to_le_bytes());
            o.extend(at.to_le_bytes());
            let t = super::Tensor { name: String::new(), dims: dims.to_vec(), kind: *kind, offset: 0 };
            at = at.saturating_add(t.bytes().unwrap_or(32)).checked_next_multiple_of(32).unwrap_or(0);
        }
        (o, at)
    }

    /// A tiny model with two layers and the names of a real one.
    pub fn small() -> Vec<u8> {
        let values = [
            ("general.architecture", V::S("llama")),
            ("general.name", V::S("Tiny Llama")),
            ("general.organization", V::S("Example")),
            ("general.license", V::S("apache-2.0")),
            ("general.file_type", V::U(7)),
            ("llama.block_count", V::U(2)),
            ("llama.context_length", V::U(4096)),
            ("llama.embedding_length", V::U(64)),
            ("llama.feed_forward_length", V::U(128)),
            ("llama.attention.head_count", V::U(4)),
            ("llama.attention.head_count_kv", V::U(2)),
            ("llama.rope.freq_base", V::F(10000.0)),
            ("tokenizer.ggml.model", V::S("gpt2")),
            ("tokenizer.ggml.tokens", V::Texts(320)),
            ("tokenizer.ggml.add_bos_token", V::B(true)),
            ("tokenizer.chat_template", V::S("{{ messages }}")),
        ];
        let tensors: [(&str, &[u64], u32); 6] = [
            ("token_embd.weight", &[64, 320], 8),
            ("blk.0.attn_q.weight", &[64, 64], 8),
            ("blk.0.ffn_down.weight", &[128, 64], 8),
            ("blk.1.attn_q.weight", &[64, 64], 8),
            ("blk.1.ffn_down.weight", &[128, 64], 8),
            ("output_norm.weight", &[64], 0),
        ];
        file(3, &values, &tensors)
    }
}

#[cfg(test)]
mod tests {
    use super::sample::V;
    use super::*;
    use crate::core::paths::temp_dir;
    use crate::core::shake;

    fn open(data: &[u8]) -> Result<Gguf, Bad> {
        // The tests run side by side.
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let p = temp_dir(&format!("gguf-{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))).join("x.gguf");
        std::fs::write(&p, data).unwrap();
        Gguf::open(&p)
    }

    #[test]
    fn reads_what_the_model_is_without_reading_the_weights() {
        let g = open(&sample::small()).unwrap();
        assert_eq!((g.version, g.tensors.len(), check(&g)), (3, 6, Integrity::Ok));
        let i = info(std::slice::from_ref(&g)).unwrap();
        assert_eq!(
            (i.arch.as_str(), i.name.as_deref(), i.author.as_deref()),
            ("llama", Some("Tiny Llama"), Some("Example"))
        );
        assert_eq!((i.license.as_deref(), i.quant.as_deref()), (Some("apache-2.0"), Some("Q8_0")));
        assert_eq!((i.kv_heads, i.feed_forward, i.chat_template), (Some((2, 2)), Some(128), Some(14)));
        let weights = (64 * 320 + 2 * (64 * 64 + 128 * 64)) / 32 * 34;
        assert_eq!(i.kinds, [("Q8_0".to_string(), 5, weights), ("F32".to_string(), 1, 256)]);
        let m = i.model;
        assert_eq!((m.layers, m.embd, m.heads, m.vocab, m.context), (2, 64, 4, 320, 4096));
        assert_eq!(m.params, (64 * 320 + 2 * (64 * 64 + 128 * 64) + 64) as f64);
        // 2 layers with 2 heads of 16 numbers, for the keys and for the values.
        assert_eq!((m.keys, m.window_keys, m.experts, m.lookup_share), (2 * 2 * 16 * 2, 0, 0, 0.0));
        assert!((8.4..8.7).contains(&i.bits), "{}", i.bits);
    }

    #[test]
    fn a_download_that_stopped_is_noticed() {
        let whole = sample::small();
        let g = open(&whole[..whole.len() - 1000]).unwrap();
        // The file is filled up to the alignment: 256 bytes of the last tensor are a multiple of 32.
        assert_eq!(check(&g), Integrity::Truncated { missing: 1000 });
        // Cut inside the header, there is nothing to read.
        assert_eq!(open(&whole[..300]).unwrap_err(), Bad::Header);
        assert_eq!(open(b"GGUF").unwrap_err(), Bad::NotGguf);
        assert_eq!(open(&[b"PK\x03\x04".as_slice(), &[0; 60]].concat()).unwrap_err(), Bad::NotGguf);
        // The words of Windows for this come in the language of Windows, with a number in front.
        let gone = Gguf::open(&crate::core::paths::temp_dir("gguf-gone").join("x.gguf")).unwrap_err();
        assert_eq!(gone, Bad::Gone);
        assert_eq!(ApiError::from(gone).message, msg::win_file_gone());
    }

    #[test]
    fn holes_between_the_tensors_are_noticed() {
        let g = open(&sample::small()).unwrap();
        let mut moved = g.clone();
        moved.tensors[2].offset += 32;
        assert_eq!(check(&moved), Integrity::Scrambled);
        let mut future = g;
        future.tensors[1].kind = 200;
        assert_eq!((check(&future), future.end()), (Integrity::Unknown, None));
    }

    #[test]
    fn versions_2_and_3_are_read_and_the_others_are_explained() {
        assert!(open(&sample::file(2, &[("general.architecture", V::S("llama"))], &[])).is_ok());
        assert_eq!(open(&sample::file(1, &[], &[])).unwrap_err(), Bad::Version(1));
        assert_eq!(open(&sample::file(9, &[], &[])).unwrap_err(), Bad::Version(9));
        assert_eq!(open(&sample::file(3u32.swap_bytes(), &[], &[])).unwrap_err(), Bad::BigEndian);
    }

    #[test]
    fn absurd_sizes_never_become_memory() {
        let whole = sample::small();
        let with = |at: usize, v: u64| {
            let mut b = whole.clone();
            b[at..at + 8].copy_from_slice(&v.to_le_bytes());
            open(&b).unwrap_err()
        };
        // Number of tensors, of values and size of the first key.
        assert_eq!(with(8, u64::MAX), Bad::Header);
        assert_eq!(with(16, 1 << 60), Bad::Header);
        assert_eq!(with(24, u64::MAX / 2), Bad::Header);
        // Lists inside lists end, instead of filling the stack.
        let mut deep = b"GGUF\x03\0\0\0".to_vec();
        deep.extend([0u64.to_le_bytes(), 1u64.to_le_bytes(), 1u64.to_le_bytes()].concat());
        deep.push(b'k');
        deep.extend(9u32.to_le_bytes());
        (0..200).for_each(|_| {
            deep.extend(9u32.to_le_bytes());
            deep.extend(1u64.to_le_bytes());
        });
        assert_eq!(open(&deep).unwrap_err(), Bad::Header);
        // Alignment and dimensions out of the ordinary.
        assert_eq!(open(&sample::file(3, &[("general.alignment", V::U(7))], &[])).unwrap_err(), Bad::Header);
        let mut huge = sample::file(3, &[], &[("t", &[64, 64], 24)]);
        assert!(open(&huge).is_ok());
        huge[37..45].copy_from_slice(&(1u64 << 40).to_le_bytes());
        huge[45..53].copy_from_slice(&(1u64 << 40).to_le_bytes());
        assert_eq!(open(&huge).unwrap_err(), Bad::Header);
    }

    #[test]
    fn random_damage_never_brings_the_app_down() {
        let whole = sample::small();
        let header = 1500.min(whole.len());
        let mut seed = 0x2545_F491u32;
        let dir = temp_dir("gguf-changed");
        for _ in 0..3000 {
            let mut b = whole.clone();
            for _ in 0..3 {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                b[8 + seed as usize % (header - 8)] = (seed >> 24) as u8;
            }
            let p = dir.join("changed.gguf");
            std::fs::write(&p, &b).unwrap();
            if let Ok(g) = Gguf::open(&p) {
                check(&g);
                info(&[g]);
            }
        }
    }

    #[test]
    fn experts_windows_and_shared_layers_are_counted_right() {
        // gpt-oss: half of the layers look at the last 128 tokens, and 4 of 32 experts work on each token.
        let values = |arch: &'static str| {
            vec![
                ("general.architecture", V::S(arch)),
                ("gpt-oss.block_count", V::U(24)),
                ("gpt-oss.embedding_length", V::U(2880)),
                ("gpt-oss.attention.head_count", V::U(64)),
                ("gpt-oss.attention.head_count_kv", V::U(8)),
                ("gpt-oss.attention.key_length", V::U(64)),
                ("gpt-oss.attention.value_length", V::U(64)),
                ("gpt-oss.attention.sliding_window", V::U(128)),
                ("gpt-oss.expert_count", V::U(32)),
                ("gpt-oss.expert_used_count", V::U(4)),
            ]
        };
        let tensors: [(&str, &[u64], u32); 4] = [
            ("token_embd.weight", &[64, 64], 1),
            ("output.weight", &[64, 64], 1),
            ("blk.0.ffn_up_exps.weight", &[64, 64, 4], 1),
            ("blk.0.attn_q.weight", &[64, 64, 2], 1),
        ];
        let m = model(&[open(&sample::file(3, &values("gpt-oss"), &tensors)).unwrap()]);
        assert_eq!((m.keys, m.window_keys, m.window), (12 * 8 * 128, 12 * 8 * 128, 128));
        assert_eq!((m.experts, m.experts_used, m.expert_share, m.lookup_share), (32, 4, 0.5, 0.125));
        // An eighth of the experts, the output and the rest, without the table that is only looked up.
        assert_eq!((m.params, m.active, m.native), (32_768.0, 14_336.0, false));

        // The experts of the real files are all in MXFP4, whatever the name of the file. One in another format is enough
        // to know that somebody converted the model.
        let kinds = |a: u32, b: u32| {
            let experts: [(&str, &[u64], u32); 3] = [
                ("token_embd.weight", &[64, 64], 1),
                ("blk.0.ffn_up_exps.weight", &[64, 64, 4], a),
                ("blk.1.ffn_up_exps.weight", &[64, 64, 4], b),
            ];
            model(&[open(&sample::file(3, &values("gpt-oss"), &experts)).unwrap()]).native
        };
        assert!(kinds(MXFP4, MXFP4) && !kinds(MXFP4, 12));

        // Gemma 4: a list of heads, a pattern of windows with other sizes and layers that reuse the memory of earlier ones.
        let values = [
            ("general.architecture", V::S("gemma4")),
            ("gemma4.block_count", V::U(6)),
            ("gemma4.embedding_length", V::U(1536)),
            ("gemma4.attention.head_count", V::U(8)),
            ("gemma4.attention.head_count_kv", V::Ints(vec![1, 1, 2, 1, 1, 2])),
            ("gemma4.attention.key_length", V::U(512)),
            ("gemma4.attention.value_length", V::U(512)),
            ("gemma4.attention.key_length_swa", V::U(256)),
            ("gemma4.attention.value_length_swa", V::U(256)),
            ("gemma4.attention.sliding_window", V::U(1024)),
            ("gemma4.attention.sliding_window_pattern", V::Bools(vec![true, true, false, true, true, false])),
            ("gemma4.attention.shared_kv_layers", V::U(2)),
        ];
        let m = model(&[open(&sample::file(3, &values, &[])).unwrap()]);
        assert_eq!((m.keys, m.window_keys, m.window), (2 * 1024, 3 * 512, 1024));

        // Qwen 3.5: only one in every four layers keeps the conversation; the others keep a summary of fixed size.
        let values = [
            ("general.architecture", V::S("qwen35")),
            ("qwen35.block_count", V::U(8)),
            ("qwen35.embedding_length", V::U(1024)),
            ("qwen35.attention.head_count", V::U(8)),
            ("qwen35.attention.head_count_kv", V::U(2)),
            ("qwen35.attention.key_length", V::U(256)),
            ("qwen35.attention.value_length", V::U(256)),
            ("qwen35.ssm.conv_kernel", V::U(4)),
            ("qwen35.ssm.state_size", V::U(128)),
            ("qwen35.ssm.group_count", V::U(8)),
            ("qwen35.ssm.inner_size", V::U(2048)),
        ];
        let m = model(&[open(&sample::file(3, &values, &[])).unwrap()]);
        assert_eq!(m.keys, 2 * 2 * 512);
        assert_eq!(m.state, 6 * 4 * (3 * (2048 + 2 * 8 * 128) + 128 * 2048));
    }

    #[test]
    fn finds_the_other_parts_of_a_divided_model() {
        let all = parts(Path::new(r"D:\m\Big-Q4_K_M-00002-of-00003.gguf"));
        assert_eq!(all.len(), 3);
        assert!(all[0].ends_with("Big-Q4_K_M-00001-of-00003.gguf"));
        for alone in ["a.gguf", "a-00001-of-00001.gguf", "a-1-of-3.gguf", "x-of-y.gguf", "a-00001-of-99999.gguf"] {
            assert_eq!(parts(Path::new(alone)), [PathBuf::from(alone)]);
        }
    }

    /// Everything that the app does with the header of a file.
    fn understand(b: &[u8]) {
        let Ok(g) = Gguf::read(std::io::Cursor::new(b), b.len() as u64) else { return };
        let _ = (check(&g), g.end(), g.part(), g.params());
        drop(info(&[g.clone(), g]));
    }

    #[test]
    fn a_damaged_file_stops_nothing() {
        let good = sample::small();
        assert_eq!(Gguf::read(std::io::Cursor::new(&good), good.len() as u64).unwrap().tensors.len(), 6);
        shake::bytes(&good, understand);
    }

    #[test]
    fn absurd_numbers_stop_nothing() {
        const MOST: V = V::U(u32::MAX);
        for arch in ["llama", "gemma3", "gemma3n", "gpt-oss", "qwen3next", "lfm2"] {
            let keys: Vec<String> = [
                "block_count",
                "context_length",
                "embedding_length",
                "feed_forward_length",
                "attention.head_count",
                "attention.head_count_kv",
                "attention.key_length",
                "attention.value_length",
                "attention.key_length_swa",
                "attention.value_length_swa",
                "attention.sliding_window",
                "expert_count",
                "expert_used_count",
                "ssm.conv_kernel",
                "ssm.inner_size",
                "ssm.group_count",
                "ssm.state_size",
                "shortconv.l_cache",
                "vocab_size",
            ]
            .map(|k| format!("{arch}.{k}"))
            .to_vec();
            let mut values = vec![("general.architecture", V::S(arch)), ("split.no", MOST), ("split.count", MOST)];
            values.extend(keys.iter().map(|k| (k.as_str(), MOST)));
            let one = |kind| [("blk.0.ffn_up_exps.weight", &[1u64 << 24, 1 << 23][..], kind)];
            understand(&sample::header(3, &values, &one(0)));
            understand(&sample::header(3, &values, &one(28)));
        }
        // Together, more bytes than a number can count.
        let (large, small) = ([1u64 << 24, 1 << 24], V::U(1));
        let many: Vec<_> = (0..9000).map(|_| ("blk.0.ffn_up.weight", &large[..], 28)).collect();
        understand(&sample::header(3, &[("general.architecture", V::S("llama")), ("llama.block_count", small)], &many));
    }
}
