//! Each request of the benchmarks, in the words of whoever runs the model: a llama-server that exists only for the test, or a
//! program that the person already had. The program itself gives the numbers when it measures them. When it doesn't, the
//! clock does, and the result says so.

use super::engine::{self, Engine};
use super::ports::{self, Kind, Loaded};
use super::programs;
use super::runs::{self, Run};
use super::settings::Options;
use super::talk::{self, Server};
use super::vram::Meter;
use super::{calc, runtime};
use crate::core::fmt::num;
use crate::core::local::{self, Call, Place};
use crate::core::{win, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Long, because most programs let the model decide where the story ends.
const STORY: &str =
    "Write a very long story, with many chapters, about a small robot that learns to paint in an old workshop by the sea.";
/// A slow PC reads the longest question for many minutes, without a word.
const SILENCE: Duration = Duration::from_secs(900);
/// Tokens written at the end of a long conversation.
pub const AFTER: u32 = 128;
/// Bytes on the card. With less than this, only the window of the program is there, and not a model.
const A_MODEL: f64 = 512.0 * 1024.0 * 1024.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// Reads this many tokens and writes a single one.
    Read(u32),
    /// Writes a story of this many tokens, or a little shorter when the model decides to end it.
    Write(u32),
    /// Reads this many and writes `AFTER` at the end of them.
    Fill(u32),
}

/// What one request measured. Zero = nobody said.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Round {
    /// Milliseconds until the first token.
    pub first: f64,
    /// Tokens per second.
    pub reading: f64,
    pub writing: f64,
    /// Milliseconds between the tokens.
    pub gaps: Vec<f64>,
    /// Tokens really read and written.
    pub read: u32,
    pub wrote: u32,
    /// Seconds opening the model.
    pub load: f64,
}

type Quit<'a> = &'a dyn Fn() -> bool;
/// Receives how many tokens each piece brought.
type Each<'a> = &'a mut dyn FnMut(u32);

fn rate(n: u32, seconds: f64) -> f64 {
    if seconds > 0.0 {
        f64::from(n) / seconds
    } else {
        0.0
    }
}

// ---------------------------------------------------------------- the clock

struct Clock {
    began: Instant,
    first: Option<Instant>,
    last: Option<Instant>,
    gaps: Vec<f64>,
    pieces: u32,
}

impl Clock {
    fn new() -> Self {
        Self { began: Instant::now(), first: None, last: None, gaps: vec![], pieces: 0 }
    }

    /// A piece arrived. Letters that need more than one token arrive together.
    fn tick(&mut self, count: u32) {
        let now = Instant::now();
        self.first.get_or_insert(now);
        if let Some(l) = self.last.replace(now) {
            let each = (now - l).as_secs_f64() * 1000.0 / f64::from(count);
            self.gaps.extend(std::iter::repeat_n(each, count as usize));
        }
        self.pieces += count;
    }

    fn since(&self, t: Instant) -> f64 {
        (t - self.began).as_secs_f64()
    }

    /// Seconds until the first piece, or until the end of an answer without any.
    fn first(&self) -> f64 {
        self.since(self.first.unwrap_or_else(Instant::now))
    }

    /// Everything by the clock. The first token is the end of the reading, except for what was known from the last question.
    fn round(self, read: u32, wrote: u32, known: u32) -> Round {
        let first = self.first();
        let writing = self.first.zip(self.last).map_or(0.0, |(a, b)| (b - a).as_secs_f64());
        let wrote = if wrote > 0 { wrote } else { self.pieces };
        Round {
            first: first * 1000.0,
            reading: rate(read.saturating_sub(known), first),
            writing: rate(wrote.saturating_sub(1), writing),
            gaps: self.gaps,
            read,
            wrote,
            load: 0.0,
        }
    }
}

/// Asks and gives each line of the answer. `None` = canceled.
fn follow(call: Call, quit: Quit, line: &mut dyn FnMut(Value) -> bool) -> Res<Option<()>> {
    let answer = match call.send() {
        Err(_) if quit() => return Ok(None),
        r => r?,
    };
    if answer.status != 200 {
        let status = answer.status;
        let v = answer.text().ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or_default();
        return Err(talk::refusal(&v).unwrap_or_else(|| ApiError::new(msg::local_refused(status))));
    }
    let mut failure = None;
    let read = answer.lines(&mut |l| {
        let l = l.strip_prefix("data:").unwrap_or(l).trim();
        if l == "[DONE]" {
            return false;
        }
        let Ok(v) = serde_json::from_str::<Value>(l) else { return true };
        failure = talk::refusal(&v);
        failure.is_none() && line(v)
    });
    if quit() {
        return Ok(None);
    }
    if let Some(e) = failure {
        return Err(e);
    }
    read?;
    Ok(Some(()))
}

// ---------------------------------------------------------------- llama.cpp

/// Always the same tokens, so that every test reads the same thing. The first ones of a vocabulary and the last ones are
/// usually signals and not words.
fn tokens(n: u32, vocab: u64) -> Vec<u64> {
    let (low, high) = if vocab > 4000 { (1000, vocab * 6 / 10) } else { (vocab / 4, vocab.max(8)) };
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    (0..n).map(|_| low + next(&mut x) % (high - low).max(1)).collect()
}

fn next(x: &mut u64) -> u64 {
    *x ^= *x << 13;
    *x ^= *x >> 7;
    *x ^= *x << 17;
    *x
}

fn llama(at: &Place, prompt: Value, n: u32, quit: Quit, each: Each) -> Res<Option<Round>> {
    let body = json!({
        "prompt": prompt, "n_predict": n, "ignore_eos": true, "cache_prompt": false, "stream": true,
        "temperature": 0.8, "seed": 42, "return_tokens": true,
    })
    .to_string();
    let (mut c, mut end) = (Clock::new(), None);
    let call = Call { cancelled: quit, ..Call::post(at, "/completion", &body, SILENCE) };
    let done = follow(call, quit, &mut |v| {
        if v["stop"] == true {
            end = Some(v);
            return false;
        }
        let count = v["tokens"].as_array().map_or(1, Vec::len).max(1) as u32;
        c.tick(count);
        each(count);
        true
    })?;
    if done.is_none() {
        return Ok(None);
    }
    let end = end.ok_or_else(|| ApiError::new(msg::ai_no_answer()))?;
    let t = &end["timings"];
    let ms = |k: &str| t[k].as_f64().unwrap_or(0.0);
    let count = |k: &str| t[k].as_u64().unwrap_or(0) as u32;
    // A single token can arrive already with the end.
    let first = if c.first.is_some() { c.first() * 1000.0 } else { ms("prompt_ms") };
    Ok(Some(Round {
        first,
        reading: ms("prompt_per_second"),
        writing: ms("predicted_per_second"),
        gaps: c.gaps,
        read: count("prompt_n"),
        wrote: count("predicted_n"),
        load: 0.0,
    }))
}

// ---------------------------------------------------------------- the other programs

/// Short words that are a single token in almost every vocabulary.
const WORDS: [&str; 64] = [
    "the", "of", "and", "to", "in", "is", "that", "for", "it", "as", "was", "with", "be", "by", "on", "not", "he",
    "his", "but", "at", "are", "this", "have", "from", "or", "had", "an", "they", "which", "one", "you", "were", "all",
    "her", "she", "there", "would", "their", "we", "him", "been", "has", "when", "who", "will", "no", "more", "if",
    "out", "so", "up", "said", "what", "its", "about", "than", "into", "them", "can", "only", "other", "time", "new",
    "some",
];

/// A text with this many words. Each turn begins in another way: these programs remember the beginning of the last question,
/// and reading it again would take no time.
fn words(n: u32, turn: u32) -> String {
    let mut x = 0x2545_F491_4F6C_DD1Du64 ^ (u64::from(turn) + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let first = WORDS[turn as usize % WORDS.len()];
    let rest = (1..n).map(|_| WORDS[(next(&mut x) >> 20) as usize % WORDS.len()]);
    std::iter::once(first).chain(rest).collect::<Vec<_>>().join(" ")
}

/// How Ollama opens the model. Any difference between two requests would open it again.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Open {
    context: u32,
    gpu_layers: Option<u32>,
    threads: Option<u32>,
}

fn ollama_body(model: &str, o: Open, prompt: &str, raw: bool, n: u32) -> Value {
    let mut options = json!({ "num_ctx": o.context, "num_predict": n, "temperature": 0.8, "seed": 42 });
    for (k, v) in [("num_gpu", o.gpu_layers), ("num_thread", o.threads)] {
        if let Some(v) = v {
            options[k] = v.into();
        }
    }
    // `raw` = without the format of a conversation around the words.
    json!({ "model": model, "prompt": prompt, "raw": raw, "stream": true, "keep_alive": "10m", "options": options })
}

fn ollama(to: &Server, body: &Value, quit: Quit, each: Each) -> Res<Option<Round>> {
    let (body, mut c, mut end) = (body.to_string(), Clock::new(), None);
    let call = Call { cancelled: quit, ..Call::post(&to.at, "/api/generate", &body, SILENCE) };
    let done = follow(call, quit, &mut |v| {
        if ["response", "thinking"].iter().any(|k| v[k].as_str().is_some_and(|t| !t.is_empty())) {
            c.tick(1);
            each(1);
        }
        let last = v["done"] == true;
        if last {
            end = Some(v);
        }
        !last
    })?;
    if done.is_none() {
        return Ok(None);
    }
    let end = end.ok_or_else(|| ApiError::new(msg::ai_no_answer()))?;
    Ok(Some(of_ollama(&end, c)))
}

/// Its own measurements, in nanoseconds. What it already had from the last question doesn't count as read.
fn of_ollama(v: &Value, c: Clock) -> Round {
    let seconds = |k: &str| v[k].as_f64().unwrap_or(0.0) / 1e9;
    let count = |k: &str| v[k].as_u64().unwrap_or(0) as u32;
    let (read, wrote) = (count("prompt_eval_count"), count("eval_count"));
    let fresh = read.saturating_sub(count("prompt_eval_cached_count"));
    let load = seconds("load_duration");
    // The opening of the model isn't part of the answer.
    let whole = if c.first.is_some() { c.first() } else { seconds("total_duration") };
    Round {
        first: (whole - load).max(0.0) * 1000.0,
        reading: rate(fresh, seconds("prompt_eval_duration")),
        writing: rate(wrote, seconds("eval_duration")),
        gaps: c.gaps,
        read,
        wrote,
        load,
    }
}

fn openai_body(to: &Server, prompt: &str, n: u32) -> Value {
    let mut b = json!({ "messages": [{ "role": "user", "content": prompt }], "max_tokens": n, "temperature": 0.8 });
    if let Some(m) = &to.model {
        b["model"] = m.as_str().into();
    }
    // GPT4All refuses what it doesn't know.
    if to.kind != Kind::Gpt4all {
        b["stream"] = true.into();
        b["stream_options"] = json!({ "include_usage": true });
        b["seed"] = 42.into();
    }
    if to.kind == Kind::Vllm {
        b["ignore_eos"] = true.into();
    }
    b
}

fn openai(to: &Server, prompt: &str, n: u32, quit: Quit, each: Each) -> Res<Option<Round>> {
    let (body, mut c, mut usage) = (openai_body(to, prompt, n).to_string(), Clock::new(), (0, 0, 0));
    let count = |v: &Value| v.as_u64().unwrap_or(0) as u32;
    let path = to.at.page("/chat/completions");
    let call = Call { cancelled: quit, ..Call::post(&to.at, &path, &body, SILENCE) };
    if to.kind == Kind::Gpt4all {
        let r = call.send().and_then(|a| Ok((a.status, a.text()?)));
        if quit() {
            return Ok(None);
        }
        let (status, text) = r?;
        let v: Value = serde_json::from_str(&text).unwrap_or_default();
        if status != 200 {
            return Err(talk::refusal(&v).unwrap_or_else(|| ApiError::new(msg::local_refused(status))));
        }
        return Ok(Some(all_at_once(&v, c.since(Instant::now()), each)));
    }
    let done = follow(call, quit, &mut |v| {
        let u = &v["usage"];
        if u.is_object() {
            let known = &u["prompt_tokens_details"]["cached_tokens"];
            usage = (count(&u["prompt_tokens"]), count(&u["completion_tokens"]), count(known));
        }
        let d = &v["choices"][0]["delta"];
        let said = |k: &str| d[k].as_str().is_some_and(|t| !t.is_empty());
        if said("content") || said("reasoning_content") || said("reasoning") {
            c.tick(1);
            each(1);
        }
        true
    })?;
    if done.is_none() {
        return Ok(None);
    }
    let mut r = c.round(usage.0, usage.1, usage.2);
    if to.kind == Kind::Koboldcpp {
        by_kobold(&to.at, &mut r);
    }
    Ok(Some(r))
}

/// KoboldCpp keeps the measurements of the last answer in a page of its own.
fn by_kobold(at: &Place, r: &mut Round) {
    let Ok(p) = local::json::<Value>(at, "/api/extra/perf", Duration::from_secs(3)) else { return };
    let good = |k: &str| p[k].as_f64().filter(|v| v.is_finite() && *v > 0.0);
    r.reading = good("last_process_speed").unwrap_or(r.reading);
    r.writing = good("last_eval_speed").unwrap_or(r.writing);
}

/// GPT4All only answers when the whole text is ready. With one token, the time is of the reading. With many, almost all of it
/// is of the writing.
fn all_at_once(v: &Value, seconds: f64, each: Each) -> Round {
    let count = |k: &str| v["usage"][k].as_u64().unwrap_or(0) as u32;
    let (read, wrote) = (count("prompt_tokens"), count("completion_tokens"));
    each(wrote);
    let alone = wrote <= 1;
    Round {
        first: if alone { seconds * 1000.0 } else { 0.0 },
        reading: if alone { rate(read, seconds) } else { 0.0 },
        writing: if alone { 0.0 } else { rate(wrote, seconds) },
        read,
        wrote,
        ..Round::default()
    }
}

/// "8.0B", "26B-A4B" or "270M", as the programs write how many parameters a model has.
fn params(text: &str) -> Option<f64> {
    let t = text.trim();
    let end = t.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
    let unit = match t[end..].chars().next()?.to_ascii_uppercase() {
        'T' => 1e12,
        'B' => 1e9,
        'M' => 1e6,
        'K' => 1e3,
        _ => return None,
    };
    t[..end].parse::<f64>().ok().map(|n| n * unit).filter(|n| *n > 0.0)
}

// ---------------------------------------------------------------- who is measured

enum Who {
    Own {
        engine: Engine,
        vocab: u64,
    },
    Program {
        to: Server,
        open: Open,
        /// Largest conversation that the model accepts. Zero = nobody said.
        most: u32,
        /// It was already in the memory before the test, and stays there.
        stays: bool,
        /// Where it runs there is a graphics chip, or nobody knows.
        has_gpu: bool,
        /// Tokens of each word of `WORDS` in this model, once it's known.
        per_word: f64,
        turn: u32,
    },
}

pub struct Subject {
    who: Who,
    /// The result, with what is known before the first question.
    pub run: Run,
    /// Tokens that fit in the conversation. Zero = nobody said.
    pub context: u32,
}

impl Subject {
    /// Opens a file in a server that exists only for this. `None` = canceled.
    pub fn own(ctx: &Arc<Ctx>, kind: runs::Kind, o: &Options, quit: Quit) -> Res<Option<Self>> {
        let o = Options { port: engine::free_port()?, ..o.clone() };
        let launch = engine::prepare(ctx, &o)?;
        let info = calc::file_info(&launch.model)?;
        let began = Instant::now();
        let engine = Engine::start(launch)?;
        if !engine.wait_ready(quit)? {
            return Ok(None);
        }
        let run = Run { load: began.elapsed().as_secs_f64(), ..Run::of(ctx, kind, &engine.launch, &info) };
        let (context, vocab) = (engine.launch.context, u64::from(info.model.vocab.max(64)));
        Ok(Some(Self { who: Who::Own { engine, vocab }, run, context }))
    }

    /// Gets a program ready, with the model open. `None` = canceled.
    pub fn program(ctx: &Arc<Ctx>, kind: runs::Kind, p: &Program, context: u32, quit: Quit) -> Res<Option<Self>> {
        let name = p.id.name();
        let e = ports::read(&p.to.at, p.to.kind).ok_or_else(|| ApiError::new(msg::ai_runtime_off(&name)))?;
        let (to, m) = p.model(&e)?;
        let model = m.name.clone();
        let stays = e.loaded.iter().any(|l| l.name == model);
        if stays && to.kind == Kind::Ollama && kind == runs::Kind::Speed {
            // Out of the memory, so that opening it can be measured. The other programs would lose the choices of the person.
            ports::let_go(&to.at, to.kind, &[Loaded { name: model.clone(), ..Loaded::default() }])?;
        }
        let here = to.at.is_here();
        let blank = Run::blank(ctx, kind);
        let run = Run {
            runtime: Some(p.id),
            model,
            quant: m.quant.clone(),
            params: m.params.as_deref().and_then(params).unwrap_or(0.0),
            bytes: m.size.unwrap_or(0.0),
            label: name.to_string(),
            tag: e.version.unwrap_or_default(),
            clock: !matches!(to.kind, Kind::Ollama | Kind::Koboldcpp | Kind::Llama),
            // The parts of this PC say nothing about a model that runs on another one.
            gpu: blank.gpu.clone().filter(|_| here),
            cpu: if here { blank.cpu.clone() } else { String::new() },
            on_ac: blank.on_ac.filter(|_| here),
            ..blank
        };
        let most = m.context.and_then(|c| u32::try_from(c).ok()).unwrap_or(0);
        let open = Open { context, gpu_layers: p.gpu_layers, threads: p.threads };
        let has_gpu = !here || super::has_gpu(ctx);
        let mut x = Self { who: Who::Program { to, open, most, stays, has_gpu, per_word: 1.0, turn: 0 }, run, context };
        Ok(x.resize(context, quit)?.then_some(x))
    }

    /// The same subject also does the next size of conversation. llama.cpp needs a server for each one.
    pub fn lasts(&self) -> bool {
        matches!(self.who, Who::Program { .. })
    }

    /// Makes room for a conversation of this size. The first question opens the model and pays for the warming of the card.
    /// `false` = canceled.
    pub fn resize(&mut self, size: u32, quit: Quit) -> Res<bool> {
        let Who::Program { to, open, most, turn, .. } = &mut self.who else { return Ok(true) };
        if *turn > 0 && to.kind != Kind::Ollama {
            // Only the person changes the size, in the program itself.
            return Ok(true);
        }
        open.context = if *most > 0 { size.min(*most) } else { size };
        let Some(r) = self.round(Ask::Write(16), quit, &mut |_| ())? else { return Ok(false) };
        if r.load > 0.0 {
            self.run.load = r.load;
        }
        self.look();
        // How many tokens the words of the next questions have.
        Ok(self.round(Ask::Read(128), quit, &mut |_| ())?.is_some())
    }

    /// What the program says about the model, now that it's open.
    fn look(&mut self) {
        let Who::Program { to, open, most, has_gpu, .. } = &self.who else { return };
        let l = ports::loaded(&to.at, to.kind, &self.run.model).unwrap_or_default().in_a_pc(*has_gpu);
        self.context = match to.kind {
            Kind::Ollama => open.context,
            Kind::Vllm => *most,
            _ => l.context.and_then(|c| u32::try_from(c).ok()).unwrap_or(0),
        };
        self.run.context = self.context;
        self.run.on_card = l.vram.zip(l.size).filter(|(_, all)| *all > 0.0).map(|(v, all)| (v / all).clamp(0.0, 1.0));
        self.run.vram = l.vram.filter(|v| *v > 0.0);
    }

    pub fn round(&mut self, ask: Ask, quit: Quit, each: Each) -> Res<Option<Round>> {
        let (to, open, per_word, turn) = match &mut self.who {
            Who::Own { engine, vocab } => {
                let at = engine.launch.port.into();
                let (prompt, n) = match ask {
                    Ask::Read(n) => (json!(tokens(n, *vocab)), 1),
                    Ask::Write(n) => (json!(STORY), n),
                    Ask::Fill(n) => (json!(tokens(n, *vocab)), AFTER),
                };
                return llama(&at, prompt, n, quit, each);
            }
            Who::Program { to, open, per_word, turn, .. } => (to, *open, per_word, turn),
        };
        *turn += 1;
        let size = |n: u32| ((f64::from(n) / *per_word) as u32).max(8);
        let (asked, prompt, n) = match ask {
            Ask::Read(n) => (size(n), words(size(n), *turn), 1),
            Ask::Write(n) => (0, STORY.to_string(), n),
            Ask::Fill(n) => (size(n), format!("{}\n\n{STORY}", words(size(n), *turn)), AFTER),
        };
        let r = match to.kind {
            Kind::Ollama => {
                let raw = matches!(ask, Ask::Read(_));
                ollama(to, &ollama_body(to.model.as_deref().unwrap_or_default(), open, &prompt, raw, n), quit, each)?
            }
            Kind::Llama => llama(&to.at, json!(prompt), n, quit, each)?,
            _ => openai(to, &prompt, n, quit, each)?,
        };
        if let (Some(r), true) = (&r, asked > 0) {
            if r.read > asked / 4 {
                // The next question gets closer to the size that was asked.
                *per_word = (f64::from(r.read) / f64::from(asked)).clamp(0.5, 4.0);
            } else if r.read > 0 {
                // Nobody would write a fourth of a token in each word.
                return Err(ApiError::new(msg::ai_bench_cut(num(f64::from(r.read), 0))));
            }
        }
        Ok(r)
    }

    /// Whose memory to follow during the test.
    pub fn watch(&self) -> Watch {
        match &self.who {
            Who::Own { engine, .. } => {
                let on_card = engine.launch.gpu_layers > 0;
                Watch { pids: vec![engine.pid()], meter: on_card.then(|| Meter::of(engine.pid())).flatten() }
            }
            Who::Program { .. } if !self.is_here() => Watch { pids: vec![], meter: None },
            Who::Program { .. } => {
                let pids = processes(self.run.runtime.and_then(runtime::Id::program));
                Watch { meter: Meter::of_all(&pids), pids }
            }
        }
    }

    /// Does the card do the work? When the program doesn't say, the memory that it has there tells.
    pub fn on_card(&self, w: &mut Watch) -> bool {
        match &self.who {
            Who::Own { engine, .. } => engine.launch.gpu_layers > 0,
            Who::Program { .. } => {
                self.run.on_card.map_or_else(|| w.card().is_some_and(|c| c.0 > A_MODEL), |s| s > 0.0)
            }
        }
    }

    /// The model runs on this PC, and not on another one of the network.
    pub fn is_here(&self) -> bool {
        !matches!(&self.who, Who::Program { to, .. } if !to.at.is_here())
    }

    /// If the server closed in the middle, its own words explain more than "the connection was lost".
    pub fn reason(&self, e: ApiError) -> ApiError {
        let Who::Own { engine, .. } = &self.who else { return e };
        std::thread::sleep(Duration::from_millis(200));
        if engine.is_running() {
            return e;
        }
        ApiError::new(engine.failure())
    }
}

/// The memory goes back to how it was before the test.
impl Drop for Subject {
    fn drop(&mut self) {
        match &self.who {
            Who::Own { engine, .. } => engine.stop(),
            Who::Program { to, stays: false, .. } => {
                let mine = ports::read(&to.at, to.kind).map(|e| e.loaded).unwrap_or_default();
                let mine: Vec<Loaded> = mine.into_iter().filter(|l| l.name == self.run.model).collect();
                // Without this, the model only stays there a little longer.
                let _ = ports::let_go(&to.at, to.kind, &mine);
            }
            Who::Program { .. } => {}
        }
    }
}

/// A program of the person, with the model of the test and what the person chose for it.
#[derive(Clone, Debug)]
pub struct Program {
    pub id: runtime::Id,
    pub to: Server,
    /// Only Ollama lets each question choose these.
    pub gpu_layers: Option<u32>,
    pub threads: Option<u32>,
}

impl Program {
    /// The model of the test, as it is in the list of the program. Without a choice, the first one.
    fn model(&self, e: &ports::Endpoint) -> Res<(Server, ports::Model)> {
        let named = |n: &String| e.models.iter().find(|m| m.name == *n).cloned();
        let m = match &self.to.model {
            // Ollama also runs models of its online service, which aren't in this list.
            Some(n) if self.to.kind == Kind::Ollama => named(n).ok_or_else(|| ApiError::invalid(msg::ai_share_model())),
            Some(n) => Ok(named(n).unwrap_or_else(|| ports::Model { name: n.clone(), ..Default::default() })),
            None => e.models.first().cloned().ok_or_else(|| ApiError::invalid(msg::ai_no_model())),
        }?;
        Ok((Server { model: Some(m.name.clone()), ..self.to.clone() }, m))
    }

    /// Largest conversation that the model accepts. Zero = nobody said.
    pub fn trained(&self) -> u32 {
        let m = ports::read(&self.to.at, self.to.kind).and_then(|e| self.model(&e).ok()).map(|x| x.1);
        m.and_then(|m| m.context).and_then(|c| u32::try_from(c).ok()).unwrap_or(0)
    }

    /// Why a test can't be done with this program.
    pub fn unfit(&self, kind: runs::Kind) -> Option<Text> {
        match kind {
            runs::Kind::Sustained if !self.to.at.is_here() => Some(msg::ai_bench_far()),
            runs::Kind::Sustained if self.to.kind == Kind::Gpt4all => Some(msg::ai_bench_whole(self.id.name())),
            _ => None,
        }
    }
}

/// Every process of a program: the models usually run in one of their own.
fn processes(id: Option<programs::Id>) -> Vec<u32> {
    let mine = |p: &win::ProcEntry| {
        let path = win::process_path(p.pid).unwrap_or_default();
        programs::of_process(&p.name, &path).is_some_and(|k| Some(k.id) == id)
    };
    if id.is_none() {
        return vec![];
    }
    win::processes().into_iter().filter(mine).map(|p| p.pid).collect()
}

/// The memory of whoever is being measured.
pub struct Watch {
    pids: Vec<u32>,
    meter: Option<Meter>,
}

impl Watch {
    /// Bytes on the card, and bytes of RAM that the card is using.
    pub fn card(&mut self) -> Option<(f64, f64)> {
        self.meter.as_mut()?.read()
    }

    pub fn ram(&self) -> Option<f64> {
        let all: Vec<u64> = self.pids.iter().filter_map(|p| win::working_set(*p)).collect();
        (!all.is_empty()).then(|| all.iter().sum::<u64>() as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::super::ports::sample;
    use super::*;
    use crate::core::local::sample::server;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::providers::gpu::Adapter;

    const NEVER: Quit = &|| false;

    fn at(port: u16, kind: Kind) -> Server {
        Server { at: port.into(), kind, model: Some("m:4b".into()), once: false }
    }

    #[test]
    fn the_same_words_every_time_and_inside_the_vocabulary() {
        let a = tokens(512, 151_936);
        assert_eq!(a, tokens(512, 151_936));
        assert!(a.iter().all(|t| (1000..91_161).contains(t)));
        assert!(a.iter().collect::<std::collections::HashSet<_>>().len() > 400);
        for vocab in [64, 300, 4001] {
            assert!(tokens(2000, vocab).iter().all(|t| *t < vocab), "{vocab}");
        }
        // For the programs that only take text, each question begins in another way.
        let (a, b) = (words(512, 1), words(512, 2));
        assert_eq!((a.split(' ').count(), &a), (512, &words(512, 1)));
        assert_ne!(a.split(' ').next(), b.split(' ').next());
        assert!(WORDS.iter().all(|w| w.len() <= 5 && w.is_ascii()));
    }

    #[test]
    fn measures_one_request_of_llama_cpp() {
        let (port, asked) = server(
            vec![
                "HTTP/1.1 200 OK\r\n\r\n",
                "data: {\"index\":0,\"content\":\"a\",\"tokens\":[5],\"stop\":false}\n\n",
                "data: {\"index\":0,\"content\":\"b\",\"tokens\":[5],\"stop\":false}\n\n",
                "data: {\"index\":0,\"content\":\"ã\",\"tokens\":[6,7],\"stop\":false}\n\n",
                "data: {\"index\":0,\"content\":\"\",\"stop\":true,\"timings\":{\"prompt_per_second\":496.0,\"predicted_per_second\":78.8,\"prompt_ms\":10.0,\"prompt_n\":3,\"predicted_n\":4}}\n\n",
            ],
            60,
        );
        let mut count = 0;
        let r = llama(&port.into(), json!([1, 2, 3]), 4, NEVER, &mut |n| count += n).unwrap().unwrap();
        assert_eq!((r.reading, r.writing, count, r.gaps.len()), (496.0, 78.8, 4, 3));
        assert_eq!((r.read, r.wrote), (3, 4));
        assert!(r.first >= 50.0 && r.gaps[0] > r.gaps[1], "{r:?}");
        assert_eq!(r.gaps[1], r.gaps[2], "two tokens share the time of one piece");
        let asked = asked.join().unwrap();
        assert!(asked.contains("\"prompt\":[1,2,3]") && asked.contains("\"ignore_eos\":true"), "{asked}");
    }

    #[test]
    fn ollama_gives_its_own_exact_numbers() {
        // The end of a real answer has the times in nanoseconds.
        let (port, asked) = server(
            vec![
                "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\n\r\n",
                "{\"model\":\"m:4b\",\"response\":\"\",\"thinking\":\"Hm\",\"done\":false}\n",
                "{\"model\":\"m:4b\",\"response\":\"Once\",\"done\":false}\n",
                "{\"model\":\"m:4b\",\"response\":\"\",\"done\":true,\"done_reason\":\"length\",\"total_duration\":5250000000,\"load_duration\":2000000000,\"prompt_eval_count\":520,\"prompt_eval_cached_count\":8,\"prompt_eval_duration\":1024000000,\"eval_count\":128,\"eval_duration\":3200000000}\n",
            ],
            40,
        );
        let open = Open { context: 4096, gpu_layers: Some(20), threads: None };
        let mut count = 0;
        let body = ollama_body("m:4b", open, "the of", true, 128);
        let r = ollama(&at(port, Kind::Ollama), &body, NEVER, &mut |n| count += n).unwrap().unwrap();
        assert_eq!((r.reading, r.writing, r.load, r.read, r.wrote), (500.0, 40.0, 2.0, 520, 128));
        assert_eq!((count, r.gaps.len()), (2, 1));
        let asked = asked.join().unwrap();
        assert!(asked.starts_with("POST /api/generate") && asked.contains("\"num_ctx\":4096"), "{asked}");
        assert!(asked.contains("\"num_gpu\":20") && !asked.contains("num_thread") && asked.contains("\"raw\":true"));
    }

    #[test]
    fn an_answer_of_ollama_without_words_still_has_its_times() {
        // One token that is only part of a letter: nothing arrives before the end.
        let v = json!({ "done": true, "total_duration": 1_500_000_000u64, "load_duration": 500_000_000u64,
                        "prompt_eval_count": 512, "prompt_eval_duration": 900_000_000u64, "eval_count": 1 });
        let r = of_ollama(&v, Clock::new());
        assert_eq!((r.first, r.wrote, r.writing), (1000.0, 1, 0.0));
        assert!((r.reading - 568.9).abs() < 0.1, "{r:?}");
    }

    #[test]
    fn the_clock_measures_whoever_does_not() {
        let (port, asked) = server(
            vec![
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n",
                "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"a\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"b\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"c\"},\"finish_reason\":\"length\"}]}\n\n",
                "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":3}}\n\ndata: [DONE]\n\n",
            ],
            100,
        );
        let clock = std::time::Instant::now();
        let r = openai(&at(port, Kind::Lmstudio), "Hi", 3, NEVER, &mut |_| ()).unwrap().unwrap();
        // On a busy PC the pauses are longer than what was asked for, but never longer than the whole answer.
        let whole = clock.elapsed().as_secs_f64() * 1000.0;
        assert_eq!((r.read, r.wrote, r.gaps.len()), (100, 3, 2));
        // Two pauses before the first word, and two between the three.
        assert!((180.0..whole).contains(&r.first), "{r:?}");
        assert!((r.reading - 100_000.0 / r.first).abs() < 1.0, "{r:?}");
        assert!((2000.0 / whole..11.0).contains(&r.writing), "{r:?}");
        let asked = asked.join().unwrap();
        assert!(asked.contains("\"include_usage\":true") && !asked.contains("ignore_eos"), "{asked}");
    }

    #[test]
    fn koboldcpp_and_gpt4all_are_measured_in_their_own_way() {
        let mut r = Round { reading: 1.0, writing: 1.0, ..Round::default() };
        let port = sample::server(&[("/api/extra/perf", r#"{"last_process_speed":812.5,"last_eval_speed":31.25}"#)]);
        by_kobold(&port.into(), &mut r);
        assert_eq!((r.reading, r.writing), (812.5, 31.25));
        let v = |wrote: u32| json!({ "usage": { "prompt_tokens": 500, "completion_tokens": wrote } });
        let mut seen = 0;
        let r = all_at_once(&v(1), 2.0, &mut |n| seen += n);
        assert_eq!((r.first, r.reading, r.writing), (2000.0, 250.0, 0.0));
        let r = all_at_once(&v(100), 4.0, &mut |n| seen += n);
        assert_eq!((r.first, r.reading, r.writing, seen), (0.0, 0.0, 25.0, 101));
        let b = openai_body(&at(1, Kind::Gpt4all), "Hi", 5);
        assert!(b.get("stream").is_none() && b.get("seed").is_none(), "{b}");
        assert_eq!(openai_body(&at(1, Kind::Vllm), "Hi", 5)["ignore_eos"], true);
    }

    #[test]
    fn explains_a_refusal() {
        let page = "HTTP/1.1 404 Not Found\r\n\r\n{\"error\":\"model 'm:4b' not found\"}";
        let (port, _t) = server(vec![page], 0);
        let e = ollama(&at(port, Kind::Ollama), &json!({}), NEVER, &mut |_| ()).unwrap_err();
        assert!(e.message.has("model 'm:4b' not found"), "{e}");
    }

    #[test]
    fn reads_how_many_parameters_a_model_has() {
        assert_eq!((params("8.0B"), params("26B-A4B"), params("270M")), (Some(8e9), Some(26e9), Some(270e6)));
        assert_eq!((params(""), params("7"), params("B"), params("big")), (None, None, None, None));
    }

    const TAGS: &str = r#"{"models":[{"name":"m:4b","size":2600000000,"details":{"parameter_size":"4.0B","quantization_level":"Q4_K_M","context_length":32768}}]}"#;
    const DONE: &str = r#"{"response":"a","done":true,"total_duration":3000000000,"load_duration":2500000000,"prompt_eval_count":128,"prompt_eval_duration":256000000,"eval_count":16,"eval_duration":400000000}"#;

    fn program(id: runtime::Id, to: Server) -> Program {
        Program { id, to, gpu_layers: None, threads: None }
    }

    #[test]
    fn a_test_with_ollama_needs_nothing_else() {
        let ctx = Ctx::new(Paths::at(temp_dir("ai-rounds")));
        ctx.hub.gpus.lock().adapters = Arc::new(vec![Adapter::for_test()]);
        const PS: &str =
            r#"{"models":[{"name":"m:4b","size":4000000000,"size_vram":3000000000,"context_length":4096}]}"#;
        let port = sample::server(&[
            ("/api/ps", PS),
            ("/api/version", r#"{"version":"0.21.3"}"#),
            ("/api/tags", TAGS),
            ("/api/generate", DONE),
        ]);
        let p = program(runtime::Id::Ollama, at(port, Kind::Ollama));
        assert_eq!(p.trained(), 32768);
        let mut x = Subject::program(&ctx, runs::Kind::Speed, &p, 4096, NEVER).unwrap().unwrap();
        let r = &x.run;
        assert_eq!((r.label.as_str(), r.tag.as_str(), r.clock, r.load), ("Ollama", "0.21.3", false, 2.5));
        assert_eq!((r.params, r.bytes, r.quant.as_deref()), (4e9, 2.6e9, Some("Q4_K_M")));
        assert_eq!((r.on_card, r.vram, x.context), (Some(0.75), Some(3e9), 4096));
        assert!(x.on_card(&mut Watch { pids: vec![], meter: None }) && x.is_here() && x.lasts());
        let r = x.round(Ask::Write(16), NEVER, &mut |_| ()).unwrap().unwrap();
        assert_eq!((r.reading, r.writing), (500.0, 40.0));
        // The model never gets a conversation larger than the one that it was trained for.
        assert!(x.resize(65536, NEVER).unwrap());
        assert_eq!(x.context, 32768);
        // A model of its online service would send the text away.
        let gone = program(runtime::Id::Ollama, Server { model: Some("big:cloud".into()), ..at(port, Kind::Ollama) });
        assert!(Subject::program(&ctx, runs::Kind::Speed, &gone, 4096, NEVER).is_err());
        // Without a choice, the first of the list.
        let any = program(runtime::Id::Ollama, Server { model: None, ..at(port, Kind::Ollama) });
        let x = Subject::program(&ctx, runs::Kind::Context, &any, 4096, NEVER).unwrap().unwrap();
        assert_eq!(x.run.model, "m:4b");
        // Ollama says that part of it is on a card even in a PC that has none.
        ctx.hub.gpus.lock().adapters = Arc::default();
        let x = Subject::program(&ctx, runs::Kind::Speed, &any, 4096, NEVER).unwrap().unwrap();
        assert_eq!((x.run.on_card, x.run.vram), (Some(0.0), None));
    }

    #[test]
    fn a_program_that_is_not_open_says_so() {
        let ctx = Ctx::new(Paths::at(temp_dir("ai-rounds-off")));
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let p = program(runtime::Id::Lmstudio, at(port, Kind::Lmstudio));
        let e = Subject::program(&ctx, runs::Kind::Speed, &p, 4096, NEVER).err().unwrap();
        assert!(e.message.has("LM Studio"), "{e}");
        assert_eq!(p.trained(), 0);
    }

    #[test]
    fn some_tests_need_the_words_one_by_one_and_this_pc() {
        use runs::Kind::{Speed, Sustained};
        let whole = program(runtime::Id::Gpt4all, at(1, Kind::Gpt4all));
        assert!(whole.unfit(Speed).is_none() && whole.unfit(Sustained).unwrap().has("GPT4All"));
        let far = Server { at: Place::parse("192.168.0.9", 11434).unwrap(), ..at(1, Kind::Ollama) };
        let far = program(runtime::Id::Ollama, far);
        assert!(far.unfit(Speed).is_none() && far.unfit(Sustained).is_some());
        assert!(program(runtime::Id::Ollama, at(1, Kind::Ollama)).unfit(Sustained).is_none());
    }

    #[test]
    fn the_question_gets_the_size_that_was_asked() {
        let subject = |port: u16| {
            let to = at(port, Kind::Ollama);
            let open = Open::default();
            let who = Who::Program { to, open, most: 0, stays: true, has_gpu: true, per_word: 1.0, turn: 0 };
            Subject { who, run: Run::default(), context: 0 }
        };
        let port =
            sample::server(&[("/api/generate", r#"{"done":true,"prompt_eval_count":768,"prompt_eval_duration":1}"#)]);
        let mut x = subject(port);
        x.round(Ask::Read(512), NEVER, &mut |_| ()).unwrap();
        // 512 words gave 768 tokens: the next question needs two thirds of the words.
        assert!(matches!(x.who, Who::Program { per_word, .. } if (per_word - 1.5).abs() < 0.01));
        // A program that throws away most of the question can't say that it read all of it.
        let port =
            sample::server(&[("/api/generate", r#"{"done":true,"prompt_eval_count":2000,"prompt_eval_duration":1}"#)]);
        let e = subject(port).round(Ask::Fill(16000), NEVER, &mut |_| ()).unwrap_err();
        assert!(e.message.has("2,000"), "{e}");
    }
}
