//! Benchmarks with a real model, in the program that the person uses or in a llama-server that exists only during the test:
//! reading and writing speed, energy, long conversations, and minutes without a pause.

use super::rounds::{self, Ask, Program, Round, Subject, Watch};
use super::runs::{self, Energy, Heat, Kind, Missing, Point, Run, Sample, Verdict};
use super::settings::{self, Options};
use super::{calc, runtime, server};
use crate::core::config::Config;
use crate::core::fmt::{num, temp};
use crate::core::heavy::Heavy;
use crate::core::providers::Limit;
use crate::core::runtime::Backend;
use crate::core::telemetry::Snapshot;
use crate::core::worker::{Status, Worker};
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// Sizes of the test of long conversations.
const SIZES: [u32; 5] = [2048, 4096, 8192, 16384, 32768];
/// A slow PC would take many minutes to read one of the sizes. It stops before that one.
const PATIENCE: f64 = 300.0;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Args {
    pub kind: Kind,
    /// Program that runs the model, and which one. `None` or llama.cpp = `options`, in a server of the test.
    #[serde(default)]
    pub runtime: Option<runtime::Id>,
    #[serde(default)]
    pub model: Option<String>,
    /// How to open the file. `None` = as in the managed server.
    #[serde(default)]
    pub options: Option<Options>,
    /// Also the longer rounds.
    #[serde(default)]
    pub full: bool,
    /// One result for each of these builds of llama.cpp.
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

/// Who runs the model of the test.
#[derive(Clone)]
enum Source {
    Own(Box<Options>),
    Program(Program),
}

impl Source {
    fn of(ctx: &Arc<Ctx>, a: &Args) -> Res<Self> {
        let s = settings::read(ctx);
        let Some(id) = a.runtime.filter(|id| *id != runtime::Id::Llama) else {
            let o = a.options.clone().unwrap_or(s.server);
            return if o.model.is_none() {
                Err(ApiError::invalid(msg::ai_no_model()))
            } else {
                Ok(Self::Own(o.into()))
            };
        };
        let which = runtime::Target { runtime: id, model: a.model.clone() };
        let to = runtime::resolve(ctx, &which)?;
        let p = Program { id, to, gpu_layers: s.sampling.gpu_layers, threads: s.sampling.threads };
        if let Some(why) = p.unfit(a.kind) {
            return Err(ApiError::invalid(why));
        }
        runtime::remember(ctx, &which);
        Ok(Self::Program(p))
    }

    /// Opens the model with room for a conversation of this size. `None` = canceled.
    fn open(&self, ctx: &Arc<Ctx>, w: Job, kind: Kind, size: u32) -> Res<Option<Subject>> {
        w.update(|s| (s.step, s.live) = (Some(msg::ai_step_loading()), None));
        let quit = || w.cancelled();
        match self {
            Self::Own(o) => Subject::own(ctx, kind, &Options { context: size, ..(**o).clone() }, &quit),
            Self::Program(p) => Subject::program(ctx, kind, p, size, &quit),
        }
    }

    /// Size of the conversations of the person, or this one if it's larger.
    fn at_least(&self, ctx: &Ctx, size: u32) -> u32 {
        let usual = match self {
            Self::Own(o) => o.context,
            Self::Program(_) => settings::read(ctx).sampling.context.unwrap_or(0),
        };
        usual.max(size)
    }

    /// Largest conversation that the model accepts. Zero = nobody said.
    fn trained(&self) -> Res<u32> {
        match self {
            Self::Own(o) => Ok(calc::file_info(&o.model.clone().unwrap_or_default())?.model.context),
            Self::Program(p) => Ok(p.trained()),
        }
    }
}

pub fn start(ctx: &Arc<Ctx>, a: Args) -> Res<Status<State>> {
    let source = Source::of(ctx, &a)?;
    let heavy = Heavy::begin(msg::ai_bench())?;
    let c = ctx.clone();
    let first = State { kind: a.kind, step: Some(msg::ai_step_rest()), total: 1, ..Default::default() };
    W.start("ai-bench", first, move |w| {
        let _heavy = heavy;
        let _paused = server::pause(&c);
        let _fast = c.hub.fast();
        let r = match a.kind {
            Kind::Speed => every_backend(&c, w, &source, &a),
            Kind::Context => context(&c, w, &source, a.largest.unwrap_or(16384)),
            Kind::Sustained => sustained(&c, w, &source, a.minutes.unwrap_or(5).clamp(1, 60)),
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

// ---------------------------------------------------------------- the numbers

/// Average of what was really measured. A program that says nothing gives zero.
fn mean(v: &[f64]) -> Option<f64> {
    let good: Vec<f64> = v.iter().copied().filter(|x| *x > 0.0).collect();
    (!good.is_empty()).then(|| good.iter().sum::<f64>() / good.len() as f64)
}

/// The value that p% of the list doesn't exceed.
fn percentile(sorted: &[f64], p: f64) -> Option<f64> {
    let i = (p / 100.0 * sorted.len() as f64).ceil() as usize;
    sorted.get(i.clamp(1, sorted.len().max(1)) - 1).copied()
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    v.retain(|x| *x > 0.0);
    v.sort_by(f64::total_cmp);
    percentile(&v, 50.0)
}

// ---------------------------------------------------------------- readings during the test

/// Memory and speed while the model works.
struct Eyes {
    watch: Watch,
    looked: Option<Instant>,
    vram: Option<f64>,
    shared: Option<f64>,
    ram: Option<f64>,
    count: u32,
}

impl Eyes {
    fn new(watch: Watch) -> Self {
        Self { watch, looked: None, vram: None, shared: None, ram: None, count: 0 }
    }

    /// At each piece of the answer: counts the tokens and, twice a second, looks at the memory.
    fn tokens(&mut self, n: u32, w: Job) {
        self.count += n;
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
        if let Some((on_card, shared)) = self.watch.card() {
            (self.vram, self.shared) = (most(self.vram, Some(on_card)), most(self.shared, Some(shared)));
        }
        self.ram = most(self.ram, self.watch.ram());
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

fn energy(rest: &Draw, busy: &Draw, speed: f64, cfg: &Config) -> Option<Energy> {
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
        kwh_million: (extra > 0.0).then(|| cfg.at_wall(extra) / speed / 3.6),
    })
}

// ---------------------------------------------------------------- the tests

/// Who is being measured, and what was seen of it.
struct Test {
    x: Subject,
    eyes: Eyes,
    on_card: bool,
    w: Job,
}

impl Test {
    fn new(mut x: Subject, w: Job) -> Self {
        let mut watch = x.watch();
        let on_card = x.on_card(&mut watch);
        if !on_card {
            x.run.gpu = None;
        }
        Self { x, eyes: Eyes::new(watch), on_card, w }
    }

    /// `None` = canceled.
    fn ask(&mut self, ask: Ask) -> Res<Option<Round>> {
        self.watched(ask, &|| false, &mut |_| ())
    }

    /// The same, for whoever also follows each piece of the answer and can stop it.
    fn watched(&mut self, ask: Ask, stop: &dyn Fn() -> bool, each: &mut dyn FnMut(u32)) -> Res<Option<Round>> {
        let (w, eyes) = (self.w, &mut self.eyes);
        let quit = || w.cancelled() || stop();
        let r = self.x.round(ask, &quit, &mut |n| {
            eyes.tokens(n, w);
            each(n);
        });
        r.map_err(|e| self.x.reason(e))
    }

    /// Longest answer that fits in the conversation.
    fn room(&self) -> u32 {
        // Without knowing the size, an answer that fits in any conversation.
        if self.x.context > 0 {
            self.x.context.saturating_sub(64)
        } else {
            1024
        }
    }

    /// The result, with the memory that was seen.
    fn result(&self) -> Run {
        let r = &self.x.run;
        Run { vram: self.eyes.vram.or(r.vram), ram: self.eyes.ram, ..r.clone() }
    }
}

fn every_backend(ctx: &Arc<Ctx>, w: Job, source: &Source, a: &Args) -> Res<()> {
    let list: Vec<(Option<Backend>, Source)> = match source {
        Source::Own(o) if !a.backends.is_empty() => {
            let with = |b: &Backend| Source::Own(Options { backend: Some(*b), ..(**o).clone() }.into());
            a.backends.iter().map(|b| (Some(*b), with(b))).collect()
        }
        _ => vec![(None, source.clone())],
    };
    let each = if a.full { 11 } else { 8 };
    w.update(|s| s.total = each * list.len() as u32);
    let mut failure = None;
    for (i, (backend, source)) in list.iter().enumerate() {
        if w.cancelled() {
            return Ok(());
        }
        w.update(|s| (s.done, s.step) = (each * i as u32, Some(msg::ai_step_rest())));
        match speed(ctx, w, source, a.full) {
            Ok(Some(run)) => {
                let run = runs::add(ctx, run)?;
                w.update(|s| {
                    s.done = each * (i as u32 + 1);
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

/// `None` = canceled.
fn speed(ctx: &Arc<Ctx>, w: Job, source: &Source, full: bool) -> Res<Option<Run>> {
    let rest = at_rest(ctx, w);
    // The longest round needs 2,048 tokens of reading.
    let Some(x) = source.open(ctx, w, Kind::Speed, source.at_least(ctx, 4096))? else { return Ok(None) };
    let mut t = Test::new(x, w);
    let done = rounds_of_speed(ctx, &mut t, &rest, full)?;
    Ok(done.map(|()| t.result()))
}

fn rounds_of_speed(ctx: &Arc<Ctx>, t: &mut Test, rest: &Draw, full: bool) -> Res<Option<()>> {
    let w = t.w;
    let step = |text: Text| w.update(|s| (s.done, s.step, s.live) = (s.done + 1, Some(text), None));
    macro_rules! ask {
        ($step:expr, $ask:expr) => {{
            step($step);
            match t.ask($ask)? {
                Some(r) => r,
                None => return Ok(None),
            }
        }};
    }
    // The first question also pays for the opening of the card and of the file.
    ask!(msg::ai_step_warming(), Ask::Write(16));
    let (mut firsts, mut speeds) = (vec![], vec![]);
    for i in 1..=3 {
        let r = ask!(msg::ai_step_reading(num(512.0, 0), i, 3), Ask::Read(512));
        firsts.push(r.first);
        speeds.push(r.reading);
    }
    (t.x.run.speed.ttft, t.x.run.speed.pp512) = (median(firsts), median(speeds));
    w.update(|s| s.run = Some(t.x.run.clone()));
    if full && t.x.context >= 2048 + 64 {
        let mut speeds = vec![];
        for i in 1..=2 {
            speeds.push(ask!(msg::ai_step_reading(num(2048.0, 0), i, 2), Ask::Read(2048)).reading);
        }
        t.x.run.speed.pp2048 = mean(&speeds);
    }
    let (mut gaps, mut speeds) = (vec![], vec![]);
    for i in 1..=2 {
        let r = ask!(msg::ai_step_writing(num(128.0, 0), i, 2), Ask::Write(128));
        speeds.push(r.writing);
        gaps.extend(r.gaps);
    }
    let writing = mean(&speeds);
    t.x.run.speed.tg128 = writing;
    w.update(|s| s.run = Some(t.x.run.clone()));
    if full {
        let r = ask!(msg::ai_step_writing(num(512.0, 0), 1, 1), Ask::Write(512));
        t.x.run.speed.tg512 = mean(&[r.writing]);
        gaps.extend(r.gaps);
    }
    gaps.sort_by(f64::total_cmp);
    let speed = &mut t.x.run.speed;
    speed.tpot = (!gaps.is_empty()).then(|| gaps.iter().sum::<f64>() / gaps.len() as f64);
    (speed.p95, speed.p99) = (percentile(&gaps, 95.0), percentile(&gaps, 99.0));
    let Some(writing) = writing.filter(|_| rest.average().is_some() && t.x.is_here()) else { return Ok(Some(())) };
    step(msg::ai_step_energy());
    // About 9 seconds: the sensors take one or two to show the load. Some models end the story before that.
    let (began, mut busy) = (Instant::now(), Draw::default());
    let (mut wrote, mut seconds) = (0.0, 0.0);
    while began.elapsed() < Duration::from_secs(8) {
        let left = 9.0 - began.elapsed().as_secs_f64();
        let n = ((writing * left) as u32).min(t.room()).max(24);
        let r = t.watched(Ask::Write(n), &|| false, &mut |_| {
            if began.elapsed() > Duration::from_secs(2) {
                busy.add(&ctx.hub.latest());
            }
        })?;
        let Some(r) = r else { return Ok(None) };
        if r.writing <= 0.0 {
            break;
        }
        (wrote, seconds) = (wrote + f64::from(r.wrote), seconds + f64::from(r.wrote) / r.writing);
    }
    if seconds > 0.0 {
        t.x.run.energy = energy(rest, &busy, wrote / seconds, &ctx.config());
    }
    Ok(Some(()))
}

/// The conversations of the test. `trained` = largest one that the model accepts, or zero when nobody said.
fn sizes(trained: u32, largest: u32) -> Res<Vec<u32>> {
    let fits = |s: &u32| *s <= largest.max(SIZES[0]) && (trained == 0 || *s <= trained);
    let all: Vec<u32> = SIZES.into_iter().filter(fits).collect();
    if all.is_empty() {
        let n = |v: u32| num(f64::from(v), 0);
        return Err(ApiError::invalid(msg::ai_bench_short(n(trained), n(SIZES[0]))));
    }
    Ok(all)
}

/// The same model with longer and longer conversations.
fn context(ctx: &Arc<Ctx>, w: Job, source: &Source, largest: u32) -> Res<()> {
    let sizes = sizes(source.trained()?, largest)?;
    w.update(|s| s.total = sizes.len() as u32);
    let (mut run, mut kept): (Option<Run>, Option<Subject>) = (None, None);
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
        match longer(ctx, w, source, &mut kept, *size) {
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

/// Fills almost the whole conversation and writes at the end of it. llama.cpp gets a new server for each size, and the other
/// programs stay in `kept`.
fn longer(ctx: &Arc<Ctx>, w: Job, source: &Source, kept: &mut Option<Subject>, size: u32) -> Res<Option<(Run, Point)>> {
    let mut x = match kept.take() {
        Some(mut x) => {
            if !x.resize(size, &|| w.cancelled())? {
                return Ok(None);
            }
            x
        }
        None => match source.open(ctx, w, Kind::Context, size)? {
            Some(x) => x,
            None => return Ok(None),
        },
    };
    if x.context > 0 && x.context < size {
        return Err(ApiError::new(msg::ai_bench_small(num(f64::from(x.context), 0))));
    }
    w.update(|s| (s.step, s.live) = (Some(msg::ai_step_context(num(f64::from(size), 0))), None));
    x.run.context = size;
    let mut t = Test::new(x, w);
    // The format of a conversation and the words of the story also take some room.
    let spare = if t.x.lasts() { 128 + size / 50 } else { 32 };
    let Some(r) = t.ask(Ask::Fill(size.saturating_sub(rounds::AFTER + spare)))? else { return Ok(None) };
    let run = t.result();
    let p = Point {
        context: size,
        reading: r.reading,
        writing: r.writing,
        vram: run.vram,
        shared: t.eyes.shared,
        layers: run.gpu_layers,
        on_card: run.on_card,
    };
    if t.x.lasts() {
        *kept = Some(t.x);
    }
    Ok(Some((run, p)))
}

/// Writes without a pause and follows the temperatures.
fn sustained(ctx: &Arc<Ctx>, w: Job, source: &Source, minutes: u32) -> Res<()> {
    let Some(x) = source.open(ctx, w, Kind::Sustained, source.at_least(ctx, 2048))? else { return Ok(()) };
    let mut t = Test::new(x, w);
    let total = minutes * 60;
    w.update(|s| (s.total, s.done, s.step) = (total, 0, Some(msg::ai_step_sustained())));
    let mut run = t.x.run.clone();
    let (on_card, n) = (t.on_card, t.room().min(1024));
    let guard = settings::read(ctx).guard;
    let (began, mut log) = (Instant::now(), Log::default());
    let mut hot = None;
    let mut last = (Instant::now(), 0u32);
    let stop = std::cell::Cell::new(false);
    while !w.cancelled() && !stop.get() {
        t.watched(Ask::Write(n), &|| stop.get(), &mut |count| {
            last.1 += count;
            let passed = last.0.elapsed().as_secs_f64();
            if passed < 1.0 {
                return;
            }
            let speed = f64::from(last.1) / passed;
            last = (Instant::now(), 0);
            let s = ctx.hub.latest();
            let t = began.elapsed().as_secs_f64();
            log.add(t, speed, &s, on_card);
            hot = hot.take().or_else(|| too_hot(&s, &guard, on_card));
            w.update(|x| {
                x.done = (t as u32).min(total);
                run.heat = Some(log.heat(t, false));
                x.run = Some(run.clone());
            });
            stop.set(hot.is_some() || t >= f64::from(total));
        })?;
        if began.elapsed().as_secs() >= u64::from(total) {
            break;
        }
    }
    let seconds = began.elapsed().as_secs_f64();
    if w.cancelled() && seconds < 60.0 {
        return Ok(());
    }
    // What was measured until the interruption still counts.
    let run = runs::add(ctx, Run { heat: Some(log.heat(seconds, hot.is_some())), ..t.result() })?;
    w.update(|s| {
        s.notes.extend(hot);
        (s.saved, s.run) = (vec![run.id.clone()], Some(run));
    });
    Ok(())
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
    use crate::core::paths::{temp_dir, Paths};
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
    fn percentiles_are_real_values_of_the_list() {
        let v: Vec<f64> = (1..=100).map(f64::from).collect();
        assert_eq!(
            (percentile(&v, 95.0), percentile(&v, 99.0), percentile(&v, 50.0)),
            (Some(95.0), Some(99.0), Some(50.0))
        );
        assert_eq!((percentile(&[7.0], 99.0), percentile(&[], 99.0)), (Some(7.0), None));
        assert_eq!(median(vec![9.0, 1.0, 5.0]), Some(5.0));
        // A program that doesn't say something doesn't count as slow.
        assert_eq!((median(vec![0.0, 8.0, 0.0]), median(vec![0.0])), (Some(8.0), None));
        assert_eq!((mean(&[0.0, 30.0, 40.0]), mean(&[0.0]), mean(&[])), (Some(35.0), None, None));
    }

    #[test]
    fn whoever_uses_another_program_does_not_need_a_file() {
        let ctx = Ctx::new(Paths::at(temp_dir("ai-bench-source")));
        let args = |v: serde_json::Value| serde_json::from_value::<Args>(v).unwrap();
        // llama.cpp without a model chosen has nothing to open.
        for a in [serde_json::json!({"kind": "speed"}), serde_json::json!({"kind": "speed", "runtime": "llama"})] {
            assert!(matches!(Source::of(&ctx, &args(a)), Err(e) if e.message.has("model")));
        }
        let port = super::super::ports::sample::server(&[
            ("/api/ps", r#"{"models":[]}"#),
            ("/api/tags", r#"{"models":[{"name":"m:4b","details":{"context_length":8192}}]}"#),
        ]);
        let mine = crate::core::config::AiProgram { address: format!("127.0.0.1:{port}"), ..Default::default() };
        ctx.update_config(|c| _ = c.ai.programs.insert("ollama".into(), mine)).unwrap();
        let a = args(serde_json::json!({"kind": "context", "runtime": "ollama", "model": "m:4b"}));
        let s = Source::of(&ctx, &a).unwrap();
        assert!(matches!(&s, Source::Program(p) if p.to.model.as_deref() == Some("m:4b")));
        assert_eq!((s.trained().unwrap(), s.at_least(&ctx, 4096)), (8192, 4096));
        assert_eq!(ctx.config().ai.programs["ollama"].model, "m:4b", "the next time starts with the same one");
    }

    #[test]
    fn a_model_of_short_conversations_says_why_there_is_no_test() {
        let sizes = |trained, largest| sizes(trained, largest).unwrap_or_default();
        assert_eq!(sizes(0, 8192), [2048, 4096, 8192], "nobody said how much it accepts");
        assert_eq!(sizes(4096, 32768), [2048, 4096]);
        assert_eq!(sizes(32768, 1), [2048]);
        // GPT-2 was trained with 1,024 tokens: before, the test ended at once, without a result and without a word.
        let e = super::sizes(1024, 16384).unwrap_err();
        assert!(e.message.to_string().contains("1,024") && e.message.to_string().contains("2,048"), "{}", e.message);
    }

    #[test]
    fn the_energy_is_what_goes_above_the_rest() {
        let draw = |w: f64, source: &'static str| Draw {
            ts: 1,
            source: Some(source),
            values: vec![w; 4],
            ..Default::default()
        };
        let perfect = Config { psu_efficiency: 100.0, ..Default::default() };
        let energy = |rest: &Draw, busy: &Draw| energy(rest, busy, 50.0, &perfect);
        let e = energy(&draw(40.0, "components"), &draw(130.0, "components")).unwrap();
        assert!((e.per_watt - 50.0 / 130.0).abs() < 1e-9);
        // 90 W for 20,000 seconds are 0.5 kWh.
        assert!((e.kwh_million.unwrap() - 0.5).abs() < 1e-9, "{e:?}");
        assert_eq!(energy(&draw(40.0, "components"), &draw(130.0, "battery")), None);
        assert_eq!(energy(&draw(40.0, "components"), &draw(39.0, "components")).unwrap().kwh_million, None);
        assert_eq!(energy(&Draw::default(), &draw(130.0, "components")), None);
    }

    /// The bill is of what leaves the wall, as on the energy card, and the meters are after the power supply.
    #[test]
    fn the_cost_of_a_million_tokens_counts_what_the_power_supply_loses() {
        let draw = |w: f64| Draw { ts: 1, source: Some("components"), values: vec![w; 4], ..Default::default() };
        let supply = Config { psu_efficiency: 80.0, ..Default::default() };
        let e = energy(&draw(40.0), &draw(130.0), 50.0, &supply).unwrap();
        assert!((e.kwh_million.unwrap() - 0.625).abs() < 1e-9, "{e:?}");
        assert_eq!((e.watts, e.rest), (130.0, 40.0), "what was measured stays as measured");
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
        let energy = |busy: &Draw| energy(&rest, busy, 50.0, &Config::default()).unwrap();
        assert_eq!(energy(&busy).missing, Missing { cpu: true, gpu: false });
        assert_eq!(energy(&rest).missing, Missing::default());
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
