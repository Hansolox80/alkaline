//! Benchmarks with a real model, in a server that exists only during the test: reading and writing speed, energy, long
//! conversations, and minutes without a pause.

use super::engine::{self, Engine};
use super::runs::{self, Energy, Heat, Kind, Missing, Point, Run, Sample, Verdict};
use super::settings::{self, Options};
use super::vram::Meter;
use super::{calc, gguf, server};
use crate::core::fmt::{num, temp};
use crate::core::heavy::Heavy;
use crate::core::local::Call;
use crate::core::providers::Limit;
use crate::core::runtime::Backend;
use crate::core::telemetry::Snapshot;
use crate::core::worker::{Status, Worker};
use crate::core::{win, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// Sizes of the test of long conversations.
const SIZES: [u32; 5] = [2048, 4096, 8192, 16384, 32768];
/// A slow PC would take many minutes to read one of the sizes. It stops before that one.
const PATIENCE: f64 = 300.0;
const STORY: &str = "Write a long story about a small robot that learns to paint in an old workshop by the sea.";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Args {
    pub kind: Kind,
    /// How to open the model. `None` = as in the managed server.
    #[serde(default)]
    pub options: Option<Options>,
    /// Also the longer rounds.
    #[serde(default)]
    pub full: bool,
    /// One result for each of these builds.
    #[serde(default)]
    pub backends: Vec<Backend>,
    /// Largest conversation.
    #[serde(default)]
    pub largest: Option<u32>,
    #[serde(default)]
    pub minutes: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct State {
    pub kind: Kind,
    pub step: Option<Text>,
    pub done: u32,
    pub total: u32,
    /// Tokens per second at this moment.
    pub live: Option<f64>,
    /// What has already been measured.
    pub run: Option<Run>,
    /// Results saved in this test.
    pub saved: Vec<String>,
    pub notes: Vec<Text>,
    pub error: Option<Text>,
    pub stopped: bool,
}

static W: LazyLock<Worker<State>> = LazyLock::new(Default::default);
type Job = &'static Worker<State>;

pub fn start(ctx: &Arc<Ctx>, a: Args) -> Res<Status<State>> {
    let o = a.options.clone().unwrap_or_else(|| settings::read(ctx).server);
    if o.model.is_none() {
        return Err(ApiError::invalid(msg::ai_no_model()));
    }
    let heavy = Heavy::begin(msg::ai_bench())?;
    let c = ctx.clone();
    let first = State { kind: a.kind, step: Some(msg::ai_step_rest()), total: 1, ..Default::default() };
    W.start("ai-bench", first, move |w| {
        let _heavy = heavy;
        let _paused = server::pause(&c);
        let _fast = c.hub.fast();
        let r = match a.kind {
            Kind::Speed => every_backend(&c, w, &o, &a),
            Kind::Context => context(&c, w, &o, a.largest.unwrap_or(16384)),
            Kind::Sustained => sustained(&c, w, &o, a.minutes.unwrap_or(5).clamp(1, 60)),
        };
        w.update(|s| {
            s.live = None;
            s.stopped = w.cancelled();
            if let (Err(e), false) = (r, s.stopped) {
                s.error = Some(e.message);
            }
        });
    })?;
    Ok(W.status())
}

pub fn status(_: &Arc<Ctx>, _: ()) -> Res<Status<State>> {
    Ok(W.status())
}

pub fn stop(_: &Arc<Ctx>, _: ()) -> Res<Status<State>> {
    W.stop_and_wait(Duration::from_secs(10));
    Ok(W.status())
}

pub fn shutdown() {
    W.stop_and_wait(Duration::from_secs(10));
}

// ---------------------------------------------------------------- one request

/// What one request measured.
#[derive(Clone, Debug, Default)]
struct Round {
    /// Milliseconds until the first token.
    first: f64,
    /// Tokens per second.
    reading: f64,
    writing: f64,
    /// Milliseconds between the tokens.
    gaps: Vec<f64>,
}

/// Always the same tokens, so that every test reads the same thing. The first ones of a vocabulary and the last ones are
/// usually signals and not words.
fn tokens(n: u32, vocab: u64) -> Vec<u64> {
    let (low, high) = if vocab > 4000 { (1000, vocab * 6 / 10) } else { (vocab / 4, vocab.max(8)) };
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            low + x % (high - low).max(1)
        })
        .collect()
}

/// `None` = canceled. `each` runs with every token.
fn request(port: u16, prompt: Value, n: u32, w: Job, each: &mut dyn FnMut()) -> Res<Option<Round>> {
    let body = json!({
        "prompt": prompt, "n_predict": n, "ignore_eos": true, "cache_prompt": false, "stream": true,
        "temperature": 0.8, "seed": 42, "return_tokens": true,
    })
    .to_string();
    let cancelled = || w.cancelled();
    let began = Instant::now();
    let call = Call { cancelled: &cancelled, ..Call::post(port, "/completion", &body, Duration::from_secs(900)) };
    let answer = match call.send() {
        Err(_) if w.cancelled() => return Ok(None),
        r => r?,
    };
    let status = answer.status;
    if status != 200 {
        let said = answer.text().unwrap_or_default();
        let v: Value = serde_json::from_str(&said).unwrap_or_default();
        let why = v["error"]["message"].as_str().unwrap_or("?").to_string();
        return Err(ApiError::new(msg::ai_server_refused(why)));
    }
    let (mut r, mut last, mut end) = (Round::default(), None::<Instant>, None);
    let read = answer.lines(&mut |l| {
        let Some(v) = l.strip_prefix("data:").and_then(|l| serde_json::from_str::<Value>(l).ok()) else { return true };
        if v["stop"] == true || !v["error"].is_null() {
            end = Some(v);
            return false;
        }
        let now = Instant::now();
        // Letters that need more than one token arrive together.
        let count = v["tokens"].as_array().map_or(1, Vec::len).max(1);
        match last {
            None => r.first = (now - began).as_secs_f64() * 1000.0,
            Some(l) => {
                let each = (now - l).as_secs_f64() * 1000.0 / count as f64;
                r.gaps.extend(std::iter::repeat_n(each, count));
            }
        }
        last = Some(now);
        each();
        true
    });
    if w.cancelled() {
        return Ok(None);
    }
    read?;
    let end = end.ok_or_else(|| ApiError::new(msg::ai_no_answer()))?;
    if let Some(e) = end["error"]["message"].as_str() {
        return Err(ApiError::new(msg::ai_server_refused(e.to_string())));
    }
    let t = &end["timings"];
    let ms = |k: &str| t[k].as_f64().unwrap_or(0.0);
    r.reading = ms("prompt_per_second");
    r.writing = ms("predicted_per_second");
    if r.first == 0.0 {
        // A single token can arrive already with the end.
        r.first = ms("prompt_ms");
    }
    Ok(Some(r))
}

/// The value that p% of the list doesn't exceed.
fn percentile(sorted: &[f64], p: f64) -> Option<f64> {
    let i = (p / 100.0 * sorted.len() as f64).ceil() as usize;
    sorted.get(i.clamp(1, sorted.len().max(1)) - 1).copied()
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    v.sort_by(f64::total_cmp);
    percentile(&v, 50.0)
}

// ---------------------------------------------------------------- readings during the test

/// Memory and energy while the server works.
struct Eyes {
    ctx: Arc<Ctx>,
    pid: u32,
    meter: Option<Meter>,
    looked: Option<Instant>,
    vram: Option<f64>,
    shared: Option<f64>,
    ram: Option<f64>,
    count: u32,
}

impl Eyes {
    fn new(ctx: &Arc<Ctx>, e: &Engine) -> Self {
        Self {
            ctx: ctx.clone(),
            pid: e.pid(),
            meter: (e.launch.gpu_layers > 0).then(|| Meter::of(e.pid())).flatten(),
            looked: None,
            vram: None,
            shared: None,
            ram: None,
            count: 0,
        }
    }

    /// At each token: counts and, twice a second, looks at the memory.
    fn token(&mut self, w: Job) {
        self.count += 1;
        if self.looked.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
            return;
        }
        if let Some(t) = self.looked {
            let speed = f64::from(self.count) / t.elapsed().as_secs_f64();
            // The first interval of a round also has the reading of the question.
            w.update(|s| s.live = (t.elapsed() < Duration::from_millis(1500)).then_some(speed));
        }
        (self.looked, self.count) = (Some(Instant::now()), 0);
        let most = |a: Option<f64>, b: Option<f64>| a.into_iter().chain(b).reduce(f64::max);
        if let Some((on_card, shared)) = self.meter.as_mut().and_then(Meter::read) {
            (self.vram, self.shared) = (most(self.vram, Some(on_card)), most(self.shared, Some(shared)));
        }
        self.ram = most(self.ram, win::working_set(self.pid).map(|b| b as f64));
    }

    fn snapshot(&self) -> Arc<Snapshot> {
        self.ctx.hub.latest()
    }
}

/// Readings of each half of the window that tells if the draw is still falling. Two arrive per second.
const HALF: usize = 4;

/// The measured draw, from one source only.
#[derive(Default)]
struct Draw {
    ts: u64,
    source: Option<&'static str>,
    values: Vec<f64>,
    missing: Missing,
}

impl Draw {
    fn add(&mut self, s: &Snapshot) {
        let Some(w) = s.power.measured_w.get().filter(|_| s.ts != self.ts) else { return };
        self.ts = s.ts;
        if self.source.replace(s.power.source) != Some(s.power.source) {
            // It was unplugged or plugged in: the two measurements can't be mixed.
            (self.values, self.missing) = Default::default();
        }
        self.values.push(w);
        self.missing = self.missing.or(Missing::of(&s.power));
    }

    fn average(&self) -> Option<f64> {
        (self.values.len() > 2).then(|| self.values.iter().sum::<f64>() / self.values.len() as f64)
    }

    fn newest(&mut self) {
        let old = self.values.len().saturating_sub(HALF);
        self.values.drain(..old);
    }

    /// Did the draw stop falling?
    fn is_calm(&self) -> bool {
        let Some(old) = self.values.len().checked_sub(2 * HALF) else { return false };
        let sum = |v: &[f64]| v.iter().sum::<f64>();
        sum(&self.values[old + HALF..]) >= sum(&self.values[old..old + HALF]) * 0.97
    }
}

/// Draw of the PC before opening the model. After some work, a card takes several seconds to slow down.
fn at_rest(ctx: &Arc<Ctx>, w: Job) -> Draw {
    let (mut d, began) = (Draw::default(), Instant::now());
    while !d.is_calm() && w.sleep(Duration::from_millis(250)) {
        d.add(&ctx.hub.latest());
        // Not every PC has something to read.
        if began.elapsed() > Duration::from_secs(if d.values.is_empty() { 4 } else { 20 }) {
            break;
        }
    }
    d.newest();
    d
}

fn energy(rest: &Draw, busy: &Draw, speed: f64) -> Option<Energy> {
    let (watts, before) = (busy.average()?, rest.average()?);
    if rest.source != busy.source || watts <= 0.0 || speed <= 0.0 {
        return None;
    }
    let extra = watts - before;
    Some(Energy {
        watts,
        rest: before,
        whole: busy.source == Some("battery"),
        missing: rest.missing.or(busy.missing),
        per_watt: speed / watts,
        // One million tokens take 1,000,000 / speed seconds; 3,600,000 joules are one kWh.
        kwh_million: (extra > 0.0).then(|| extra / speed / 3.6),
    })
}

// ---------------------------------------------------------------- the tests

/// Opens the model. `None` = canceled.
fn open(ctx: &Arc<Ctx>, w: Job, o: &Options) -> Res<Option<(Engine, Arc<gguf::Info>, f64)>> {
    w.update(|s| (s.step, s.live) = (Some(msg::ai_step_loading()), None));
    let o = Options { port: engine::free_port()?, ..o.clone() };
    let launch = engine::prepare(ctx, &o)?;
    let info = calc::file_info(&launch.model)?;
    let began = Instant::now();
    let e = Engine::start(launch)?;
    let ready = e.wait_ready(&|| w.cancelled())?;
    Ok(ready.then(|| (e, info, began.elapsed().as_secs_f64())))
}

/// If the program closed in the middle, its own words explain more than "the connection was lost".
fn reason(e: ApiError, engine: &Engine) -> ApiError {
    std::thread::sleep(Duration::from_millis(200));
    if engine.is_running() {
        return e;
    }
    ApiError::new(engine.failure())
}

fn every_backend(ctx: &Arc<Ctx>, w: Job, o: &Options, a: &Args) -> Res<()> {
    let list: Vec<Option<Backend>> =
        if a.backends.is_empty() { vec![o.backend] } else { a.backends.iter().copied().map(Some).collect() };
    let each = if a.full { 11 } else { 7 };
    w.update(|s| s.total = each * list.len() as u32);
    let mut failure = None;
    for (i, backend) in list.iter().enumerate() {
        if w.cancelled() {
            return Ok(());
        }
        w.update(|s| (s.done, s.step) = (each * i as u32, Some(msg::ai_step_rest())));
        match speed(ctx, w, &Options { backend: *backend, ..o.clone() }, a.full) {
            Ok(Some(run)) => {
                let run = runs::add(ctx, run)?;
                w.update(|s| {
                    s.saved.push(run.id.clone());
                    s.run = Some(run);
                });
            }
            Ok(None) => return Ok(()),
            // Another one may work: the comparison goes on without this one.
            Err(e) => {
                if let Some(b) = backend.filter(|_| list.len() > 1) {
                    w.update(|s| s.notes.push(msg::ai_note_failed(b.label(), &e.message)));
                }
                failure = Some(e);
            }
        }
    }
    match failure.filter(|_| w.update(|s| s.saved.is_empty())) {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

fn speed(ctx: &Arc<Ctx>, w: Job, o: &Options, full: bool) -> Res<Option<Run>> {
    let rest = at_rest(ctx, w);
    let step = |t: Text| {
        w.update(|s| (s.done, s.step, s.live) = (s.done + 1, Some(t), None));
        !w.cancelled()
    };
    // The longest round needs 2,048 tokens of reading.
    let Some((e, info, load)) = open(ctx, w, &Options { context: o.context.max(4096), ..o.clone() })? else {
        return Ok(None);
    };
    let mut run = Run { load, ..Run::of(ctx, Kind::Speed, &e.launch, &info) };
    let mut eyes = Eyes::new(ctx, &e);
    let r = (|| -> Res<Option<()>> {
        let port = e.launch.port;
        let mut ask = |prompt: Value, n: u32| request(port, prompt, n, w, &mut || eyes.token(w));
        macro_rules! ask {
            ($prompt:expr, $n:expr) => {
                match ask($prompt, $n)? {
                    Some(r) => r,
                    None => return Ok(None),
                }
            };
        }
        if !step(msg::ai_step_warming()) {
            return Ok(None);
        }
        // The first question also pays for the opening of the card and of the file.
        ask!(json!(STORY), 16);
        let words = |n: u32| json!(tokens(n, u64::from(info.model.vocab.max(64))));
        let (mut firsts, mut speeds) = (vec![], vec![]);
        for i in 1..=3 {
            if !step(msg::ai_step_reading(num(512.0, 0), i, 3)) {
                return Ok(None);
            }
            let r = ask!(words(512), 1);
            firsts.push(r.first);
            speeds.push(r.reading);
        }
        (run.speed.ttft, run.speed.pp512) = (median(firsts), median(speeds));
        w.update(|s| s.run = Some(run.clone()));
        if full && e.launch.context >= 2048 + 64 {
            let mut speeds = vec![];
            for i in 1..=2 {
                if !step(msg::ai_step_reading(num(2048.0, 0), i, 2)) {
                    return Ok(None);
                }
                speeds.push(ask!(words(2048), 1).reading);
            }
            run.speed.pp2048 = Some(speeds.iter().sum::<f64>() / speeds.len() as f64);
        }
        let (mut gaps, mut speeds) = (vec![], vec![]);
        for i in 1..=2 {
            if !step(msg::ai_step_writing(num(128.0, 0), i, 2)) {
                return Ok(None);
            }
            let r = ask!(json!(STORY), 128);
            speeds.push(r.writing);
            gaps.extend(r.gaps);
        }
        let writing = speeds.iter().sum::<f64>() / speeds.len() as f64;
        run.speed.tg128 = Some(writing);
        w.update(|s| s.run = Some(run.clone()));
        if full {
            if !step(msg::ai_step_writing(num(512.0, 0), 1, 1)) {
                return Ok(None);
            }
            let r = ask!(json!(STORY), 512);
            run.speed.tg512 = Some(r.writing);
            gaps.extend(r.gaps);
        }
        gaps.sort_by(f64::total_cmp);
        run.speed.tpot = (!gaps.is_empty()).then(|| gaps.iter().sum::<f64>() / gaps.len() as f64);
        (run.speed.p95, run.speed.p99) = (percentile(&gaps, 95.0), percentile(&gaps, 99.0));
        if rest.average().is_some() {
            if !step(msg::ai_step_energy()) {
                return Ok(None);
            }
            // About 9 seconds: the sensors take one or two to show the load.
            let n = ((writing * 9.0) as u32).clamp(24, e.launch.context - 64);
            let (began, mut busy) = (Instant::now(), Draw::default());
            let c = ctx.clone();
            let r = request(port, json!(STORY), n, w, &mut || {
                eyes.token(w);
                if began.elapsed() > Duration::from_secs(2) {
                    busy.add(&c.hub.latest());
                }
            })?;
            match r {
                Some(r) => run.energy = energy(&rest, &busy, r.writing),
                None => return Ok(None),
            }
        }
        Ok(Some(()))
    })();
    e.stop();
    let done = r.map_err(|x| reason(x, &e))?;
    (run.vram, run.ram) = (eyes.vram, eyes.ram);
    w.update(|s| s.done += 1);
    Ok(done.map(|()| run))
}

/// The same model with longer and longer conversations, each in a server of the right size.
fn context(ctx: &Arc<Ctx>, w: Job, o: &Options, largest: u32) -> Res<()> {
    let path = o.model.clone().unwrap_or_default();
    let trained = calc::file_info(&path)?.model.context;
    let sizes: Vec<u32> =
        SIZES.into_iter().filter(|s| *s <= largest.max(SIZES[0]) && (trained == 0 || *s <= trained)).collect();
    w.update(|s| s.total = sizes.len() as u32);
    let mut run: Option<Run> = None;
    let mut failure = None;
    for (i, size) in sizes.iter().enumerate() {
        w.update(|s| s.done = i as u32);
        if w.cancelled() {
            return Ok(());
        }
        if let Some(p) = run.as_ref().and_then(|r| r.curve.last()) {
            if f64::from(*size) / p.reading.max(0.01) > PATIENCE {
                w.update(|s| s.notes.push(msg::ai_note_slow(num(f64::from(*size), 0))));
                break;
            }
        }
        let r = longer(ctx, w, &Options { context: *size, ..o.clone() });
        match r {
            Ok(None) => return Ok(()),
            Ok(Some((mut one, p))) => {
                let mut all = run.take().map_or(vec![], |r| r.curve);
                all.push(p);
                one.curve = all;
                w.update(|s| s.run = Some(one.clone()));
                run = Some(one);
            }
            Err(e) => {
                w.update(|s| s.notes.push(msg::ai_note_size(num(f64::from(*size), 0), &e.message)));
                failure = Some(e);
                break;
            }
        }
    }
    match (run, failure) {
        (Some(run), _) => {
            let run = runs::add(ctx, run)?;
            w.update(|s| (s.saved, s.run, s.done) = (vec![run.id.clone()], Some(run), s.total));
            Ok(())
        }
        (None, Some(e)) => Err(e),
        (None, None) => Ok(()),
    }
}

/// Fills almost the whole conversation and writes 128 tokens at the end of it.
fn longer(ctx: &Arc<Ctx>, w: Job, o: &Options) -> Res<Option<(Run, Point)>> {
    let Some((e, info, load)) = open(ctx, w, o)? else { return Ok(None) };
    w.update(|s| (s.step, s.live) = (Some(msg::ai_step_context(num(f64::from(o.context), 0))), None));
    let mut eyes = Eyes::new(ctx, &e);
    let context = e.launch.context;
    let prompt = json!(tokens(context.saturating_sub(128 + 32), u64::from(info.model.vocab.max(64))));
    let r = request(e.launch.port, prompt, 128, w, &mut || eyes.token(w));
    e.stop();
    let Some(r) = r.map_err(|x| reason(x, &e))? else { return Ok(None) };
    let p = Point {
        context,
        reading: r.reading,
        writing: r.writing,
        vram: eyes.vram,
        shared: eyes.shared,
        layers: e.launch.gpu_layers,
    };
    let run = Run { load, vram: eyes.vram, ram: eyes.ram, ..Run::of(ctx, Kind::Context, &e.launch, &info) };
    Ok(Some((run, p)))
}

/// Writes without a pause and follows the temperatures.
fn sustained(ctx: &Arc<Ctx>, w: Job, o: &Options, minutes: u32) -> Res<()> {
    let Some((e, info, load)) = open(ctx, w, &Options { context: o.context.max(2048), ..o.clone() })? else {
        return Ok(());
    };
    let total = minutes * 60;
    w.update(|s| (s.total, s.done, s.step) = (total, 0, Some(msg::ai_step_sustained())));
    let mut run = Run { load, ..Run::of(ctx, Kind::Sustained, &e.launch, &info) };
    let mut eyes = Eyes::new(ctx, &e);
    let on_card = e.launch.gpu_layers > 0;
    let guard = settings::read(ctx).guard;
    let (began, mut log) = (Instant::now(), Log::default());
    let mut hot = None;
    let mut last = (Instant::now(), 0u32);
    let r = loop {
        if w.cancelled() || hot.is_some() || began.elapsed().as_secs() >= u64::from(total) {
            break Ok(());
        }
        let n = 1024.min(e.launch.context - 64);
        let stop_now = std::cell::Cell::new(false);
        let r = steady(e.launch.port, n, w, &stop_now, &mut || {
            last.1 += 1;
            eyes.token(w);
            let passed = last.0.elapsed().as_secs_f64();
            if passed < 1.0 {
                return;
            }
            let speed = f64::from(last.1) / passed;
            last = (Instant::now(), 0);
            let s = eyes.snapshot();
            let t = began.elapsed().as_secs_f64();
            log.add(t, speed, &s, on_card);
            hot = hot.take().or_else(|| too_hot(&s, &guard, on_card));
            w.update(|x| {
                x.done = (t as u32).min(total);
                run.heat = Some(log.heat(t, false));
                x.run = Some(run.clone());
            });
            stop_now.set(hot.is_some() || t >= f64::from(total));
        });
        if let Err(x) = r {
            break Err(reason(x, &e));
        }
    };
    let t = began.elapsed().as_secs_f64();
    e.stop();
    r?;
    if w.cancelled() && t < 60.0 {
        return Ok(());
    }
    // What was measured until the interruption still counts.
    (run.vram, run.ram, run.heat) = (eyes.vram, eyes.ram, Some(log.heat(t, hot.is_some())));
    let run = runs::add(ctx, run)?;
    w.update(|s| {
        s.notes.extend(hot);
        (s.saved, s.run) = (vec![run.id.clone()], Some(run));
    });
    Ok(())
}

/// One long answer that also stops when the time is up.
fn steady(port: u16, n: u32, w: Job, stop: &std::cell::Cell<bool>, each: &mut dyn FnMut()) -> Res<()> {
    let body = json!({
        "prompt": STORY, "n_predict": n, "ignore_eos": true, "cache_prompt": false, "stream": true, "temperature": 0.8,
    })
    .to_string();
    let cancelled = || w.cancelled() || stop.get();
    let call = Call { cancelled: &cancelled, ..Call::post(port, "/completion", &body, Duration::from_secs(300)) };
    let r = call.send().and_then(|a| {
        a.lines(&mut |l| {
            if l.starts_with("data:") {
                each();
            }
            !cancelled()
        })
    });
    if cancelled() {
        return Ok(());
    }
    r
}

/// A temperature above the limit that the person set for the server also stops the test.
fn too_hot(s: &Snapshot, g: &settings::Guard, on_card: bool) -> Option<Text> {
    let over = |t: Option<f64>, limit: f64| t.filter(|t| *t >= limit);
    let gpu = super::card(s).filter(|_| on_card).and_then(|c| over(c.temp.get(), g.gpu));
    if let Some(t) = gpu {
        return Some(msg::ai_note_hot_gpu(temp(t), temp(g.gpu)));
    }
    over(s.cpu.temp.get(), g.cpu).map(|t| msg::ai_note_hot_cpu(temp(t), temp(g.cpu)))
}

#[derive(Default)]
struct Log {
    samples: Vec<Sample>,
    /// Readings with a known reason for the clock, and how many had each one.
    known: u32,
    thermal: u32,
    power: u32,
}

impl Log {
    fn add(&mut self, t: f64, speed: f64, s: &Snapshot, on_card: bool) {
        let g = super::card(s);
        let of = |f: fn(&crate::core::providers::gpu::GpuLive) -> Option<f64>| g.and_then(f);
        self.samples.push(Sample {
            t,
            speed,
            gpu: of(|g| g.temp.get()),
            hotspot: of(|g| g.hotspot.get()),
            memory: of(|g| g.mem_temp.get()),
            cpu: s.cpu.temp.get(),
            mhz: if on_card { of(|g| g.core_mhz.get()) } else { s.cpu.clock_avg_mhz.get() },
            watts: s.power.measured_w.get(),
        });
        let (limits, known) = match g.filter(|_| on_card) {
            Some(g) => (&g.limits, g.limits_known),
            None => (&s.cpu.limits, s.cpu.limits_known),
        };
        if known {
            self.known += 1;
            self.thermal += u32::from(limits.contains(&Limit::Thermal));
            self.power += u32::from(limits.contains(&Limit::Power));
        }
    }

    /// `stopped` = the test ended before its time, at the limit of the person.
    fn heat(&self, seconds: f64, stopped: bool) -> Heat {
        let average = |v: &[Sample]| v.iter().map(|s| s.speed).sum::<f64>() / v.len().max(1) as f64;
        let n = self.samples.len();
        // Leaves out the first seconds, when the clocks are still rising, and compares half a minute of each end.
        let body = &self.samples[3.min(n)..];
        let part = (body.len() / 3).clamp(1, 30).min(body.len());
        let (first, last) = (average(&body[..part]), average(&body[body.len() - part..]));
        let share = |n: u32| (self.known > 0).then(|| f64::from(n) / f64::from(self.known) * 100.0);
        let thermal = share(self.thermal);
        let lost = if first > 0.0 { (first - last) / first * 100.0 } else { 0.0 };
        let verdict = match (thermal.unwrap_or(0.0), lost) {
            _ if stopped => Verdict::Stopped,
            (t, l) if t >= 5.0 || l >= 15.0 => Verdict::Throttled,
            (t, l) if t > 0.0 || l >= 5.0 => Verdict::Warm,
            _ => Verdict::Good,
        };
        Heat { seconds, first, last, thermal, power: share(self.power), verdict, samples: thin(&self.samples, 240) }
    }
}

/// At most `most` points, each the average of its neighbors.
fn thin(all: &[Sample], most: usize) -> Vec<Sample> {
    let size = all.len().div_ceil(most).max(1);
    all.chunks(size)
        .map(|c| {
            let avg = |f: fn(&Sample) -> Option<f64>| {
                let v: Vec<f64> = c.iter().filter_map(f).collect();
                (!v.is_empty()).then(|| (v.iter().sum::<f64>() / v.len() as f64 * 10.0).round() / 10.0)
            };
            Sample {
                t: c[0].t.round(),
                speed: avg(|s| Some(s.speed)).unwrap_or(0.0),
                gpu: avg(|s| s.gpu),
                hotspot: avg(|s| s.hotspot),
                memory: avg(|s| s.memory),
                cpu: avg(|s| s.cpu),
                mhz: avg(|s| s.mhz),
                watts: avg(|s| s.watts),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::local::sample::server;
    use crate::core::providers::gpu::GpuLive;
    use crate::core::SensorValue;

    #[test]
    fn the_rest_waits_for_the_card_to_slow_down() {
        // RTX 3060 of a laptop, right after another test: half a minute later it draws a fifth of this.
        let mut readings = [46.5, 44.0, 42.4, 37.0, 31.2, 28.0, 25.7, 19.0, 13.6, 12.0, 11.2].into_iter();
        let (mut d, mut waited) = (Draw { values: vec![51.1], ..Default::default() }, 0);
        while !d.is_calm() {
            d.values.push(readings.next().unwrap_or(11.1));
            waited += 1;
        }
        d.newest();
        let rest = d.average().unwrap();
        assert!((11.0..12.0).contains(&rest), "{rest} after {waited}");
        // A PC that was already at rest doesn't wait: two seconds against the two before them.
        let mut calm = Draw { values: vec![20.1, 19.8, 20.3, 19.9, 20.0, 20.2, 19.9], ..Default::default() };
        assert!(!calm.is_calm());
        calm.values.push(20.0);
        assert!(calm.is_calm());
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
    }

    #[test]
    fn measures_one_request() {
        static J: LazyLock<Worker<State>> = LazyLock::new(Default::default);
        let (port, asked) = server(
            vec![
                "HTTP/1.1 200 OK\r\n\r\n",
                "data: {\"index\":0,\"content\":\"a\",\"tokens\":[5],\"stop\":false}\n\n",
                "data: {\"index\":0,\"content\":\"b\",\"tokens\":[5],\"stop\":false}\n\n",
                "data: {\"index\":0,\"content\":\"ã\",\"tokens\":[6,7],\"stop\":false}\n\n",
                "data: {\"index\":0,\"content\":\"\",\"stop\":true,\"timings\":{\"prompt_per_second\":496.0,\"predicted_per_second\":78.8,\"prompt_ms\":10.0}}\n\n",
            ],
            60,
        );
        let mut count = 0;
        let r = request(port, json!([1, 2, 3]), 4, &J, &mut || count += 1).unwrap().unwrap();
        assert_eq!((r.reading, r.writing, count, r.gaps.len()), (496.0, 78.8, 3, 3));
        assert!(r.first >= 50.0 && r.gaps[0] > r.gaps[1], "{r:?}");
        assert_eq!(r.gaps[1], r.gaps[2], "two tokens share the time of one piece");
        let asked = asked.join().unwrap();
        assert!(asked.contains("\"prompt\":[1,2,3]") && asked.contains("\"ignore_eos\":true"), "{asked}");
    }

    #[test]
    fn percentiles_are_real_values_of_the_list() {
        let v: Vec<f64> = (1..=100).map(f64::from).collect();
        assert_eq!(
            (percentile(&v, 95.0), percentile(&v, 99.0), percentile(&v, 50.0)),
            (Some(95.0), Some(99.0), Some(50.0))
        );
        assert_eq!((percentile(&[7.0], 99.0), percentile(&[], 99.0)), (Some(7.0), None));
        assert_eq!(median(vec![9.0, 1.0, 5.0]), Some(5.0));
    }

    #[test]
    fn the_energy_is_what_goes_above_the_rest() {
        let draw = |w: f64, source: &'static str| Draw {
            ts: 1,
            source: Some(source),
            values: vec![w; 4],
            ..Default::default()
        };
        let e = energy(&draw(40.0, "components"), &draw(130.0, "components"), 50.0).unwrap();
        assert!((e.per_watt - 50.0 / 130.0).abs() < 1e-9);
        // 90 W for 20,000 seconds are 0.5 kWh.
        assert!((e.kwh_million.unwrap() - 0.5).abs() < 1e-9, "{e:?}");
        assert_eq!(energy(&draw(40.0, "components"), &draw(130.0, "battery"), 50.0), None);
        assert_eq!(energy(&draw(40.0, "components"), &draw(39.0, "components"), 50.0).unwrap().kwh_million, None);
        assert_eq!(energy(&Draw::default(), &draw(130.0, "components"), 50.0), None);
    }

    #[test]
    fn a_part_without_a_reading_stays_written_in_the_result() {
        let snapshot = |ts: u64, watts: f64, missing: Vec<&'static str>| {
            let mut s = Snapshot { ts, ..Default::default() };
            (s.power.measured_w, s.power.source, s.power.missing) = (SensorValue::of(watts), "components", missing);
            s
        };
        let (mut rest, mut busy) = (Draw::default(), Draw::default());
        for i in 1..=4 {
            rest.add(&snapshot(i, 20.0, vec![]));
            // Windows stopped giving the watts of the processor in the middle.
            busy.add(&snapshot(i, 90.0, if i > 2 { vec!["CPU"] } else { vec![] }));
        }
        assert_eq!(energy(&rest, &busy, 50.0).unwrap().missing, Missing { cpu: true, gpu: false });
        assert_eq!(energy(&rest, &rest, 50.0).unwrap().missing, Missing::default());
    }

    fn second(temp: f64, limits: Vec<Limit>) -> Snapshot {
        let g = GpuLive { temp: SensorValue::Available(temp), limits, limits_known: true, ..GpuLive::for_test() };
        Snapshot { gpus: vec![g], ..Default::default() }
    }

    #[test]
    fn notices_when_the_heat_takes_the_speed() {
        let mut cool = Log::default();
        (0..120).for_each(|i| cool.add(f64::from(i), 40.0, &second(70.0, vec![Limit::Power]), true));
        let h = cool.heat(120.0, false);
        assert_eq!((h.verdict, h.thermal, h.power, h.first), (Verdict::Good, Some(0.0), Some(100.0), 40.0));
        let mut hot = Log::default();
        for i in 0..600 {
            let slow = i > 200;
            let limits = if slow { vec![Limit::Thermal] } else { vec![] };
            hot.add(f64::from(i), if slow { 30.0 } else { 40.0 }, &second(86.0, limits), true);
        }
        let h = hot.heat(600.0, false);
        assert_eq!((h.verdict, h.first, h.last), (Verdict::Throttled, 40.0, 30.0));
        assert!(h.samples.len() <= 240 && h.samples[0].gpu == Some(86.0));
        assert_eq!(Log::default().heat(0.0, false).verdict, Verdict::Good);
        assert_eq!(cool.heat(12.0, true).verdict, Verdict::Stopped, "too hot for a long session, even at full speed");
    }

    #[test]
    fn the_limit_of_the_person_also_stops_the_test() {
        let g = settings::Guard::default();
        assert!(too_hot(&second(80.0, vec![]), &g, true).is_none());
        assert!(too_hot(&second(90.0, vec![]), &g, true).is_some());
        assert!(too_hot(&second(90.0, vec![]), &g, false).is_none(), "the card isn't working in this test");
    }
}
