//! The managed server: a `llama-server` that the person turns on and off here, and that any program on this PC can use.
//!
//! While it's on, a thread follows what it's doing: speed, conversation size, energy, temperature and video memory. With
//! the server off, nothing here runs.

use super::engine::{self, Engine, Launch};
use super::mode;
use super::runs::Missing;
use super::savings;
use super::settings::{self, Guard, Totals};
use super::vram::Meter;
use crate::core::fmt::temp;
use crate::core::heavy::Heavy;
use crate::core::telemetry::{AiLive, Snapshot};
use crate::core::{local, win, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(1);
/// With nobody using it or looking at it.
const QUIET: Duration = Duration::from_secs(5);
/// A model opened by a message, and not by the button, leaves the memory after this long without a request.
const IDLE: Duration = Duration::from_secs(600);
/// The same with the main window closed, a game for example.
const ALONE: Duration = Duration::from_secs(20);
/// How often the totals go to the disk.
const SAVE: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    #[default]
    Off,
    Loading,
    Ready,
    Failed,
}

/// What it's doing at this moment.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Live {
    pub active: bool,
    pub waiting: u32,
    /// Tokens of the conversation in memory.
    pub used: u32,
    /// Tokens per second of the answer being written or, at rest, of the last one.
    pub speed: Option<f64>,
    /// Bytes of the server on the card, and in the RAM that the card uses.
    pub vram: Option<f64>,
    pub shared: Option<f64>,
    pub ram: Option<f64>,
}

/// Since the server was turned on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Session {
    pub prompt: u64,
    pub tokens: u64,
    pub seconds: f64,
    /// Energy above the PC at rest, in watt-hours.
    pub wh: f64,
    /// Tokens written while the energy was being measured.
    pub measured: u64,
    pub missing: Missing,
}

impl Session {
    pub fn add_to(self, t: &mut Totals) {
        if t.since == 0 && self != Self::default() {
            t.since = win::now_ms();
        }
        t.prompt += self.prompt;
        t.tokens += self.tokens;
        t.seconds += self.seconds;
        t.wh += self.wh;
        t.measured += self.measured;
        t.missing = t.missing.or(self.missing);
    }
}

/// A temperature above the limit of the person.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Hot {
    pub gpu: bool,
    pub temp: f64,
    pub limit: f64,
}

#[derive(Default)]
struct State {
    phase: Phase,
    /// Opened by a message, and not by the button: it closes by itself.
    guest: bool,
    error: Option<Text>,
    engine: Option<Arc<Engine>>,
    launch: Option<Launch>,
    since: u64,
    load_seconds: Option<f64>,
    live: Live,
    session: Session,
    hot: Option<Hot>,
    /// Bytes that didn't fit on the card and went to the RAM.
    spill: Option<f64>,
    /// Part of `session` already in the totals of the disk.
    counted: Session,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);
/// Changes when the server is turned on or off. The thread of an old one notices and ends.
static TURN: AtomicU64 = AtomicU64::new(0);
static THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
/// One start or stop at a time.
static ORDER: Mutex<()> = Mutex::new(());
/// Last time a screen asked.
static SEEN: Mutex<Option<Instant>> = Mutex::new(None);
/// The main window was closed, and no screen has asked since.
static CLOSED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub phase: Phase,
    pub guest: bool,
    pub error: Option<Text>,
    pub launch: Option<Launch>,
    /// The choices changed after it opened: it takes another start to use them.
    pub stale: bool,
    pub since: u64,
    pub load_seconds: Option<f64>,
    pub live: Live,
    pub session: Session,
    pub hot: Option<Hot>,
    pub spill: Option<f64>,
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    *SEEN.lock() = Some(Instant::now());
    CLOSED.store(false, Ordering::Relaxed);
    let (options, quiet) = (settings::read(ctx).server, mode::is_quiet(ctx));
    let s = STATE.lock();
    Ok(Status {
        phase: s.phase,
        guest: s.guest,
        error: s.error.clone(),
        launch: s.launch.clone(),
        stale: s.launch.as_ref().is_some_and(|l| l.is_stale(&options, quiet)),
        since: s.since,
        load_seconds: s.load_seconds,
        live: s.live.clone(),
        session: s.session,
        hot: s.hot,
        spill: s.spill,
    })
}

#[derive(Debug, Deserialize)]
pub struct After {
    pub after: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Lines {
    pub next: u64,
    pub lines: Vec<String>,
}

pub fn log(_: &Arc<Ctx>, a: After) -> Res<Lines> {
    let engine = STATE.lock().engine.clone();
    let (next, lines) = engine.map(|e| e.log(a.after)).unwrap_or_default();
    Ok(Lines { next, lines })
}

#[derive(Debug, Deserialize)]
pub struct Open {
    /// A message of the chat needs the model. `false` = the person turned the server on.
    pub message: bool,
}

/// Turns it on with the saved options. If it was already on, it closes and opens again.
pub fn start(ctx: &Arc<Ctx>, a: Option<Open>) -> Res<Status> {
    if let Some(test) = Heavy::current() {
        return Err(ApiError::new(msg::heavy_busy(test)));
    }
    // The chat may change the model of a server that the person turned on. It still doesn't close by itself.
    let guest = a.is_some_and(|a| a.message) && (!is_on() || STATE.lock().guest);
    // The memory of the old one has to be free before the plan.
    close();
    let launch = engine::prepare(ctx, &settings::read(ctx).server)?;
    open(ctx, launch, guest)?;
    status(ctx, ())
}

/// The person wants the model there, whoever opened it.
pub fn keep(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    STATE.lock().guest = false;
    status(ctx, ())
}

/// Nobody is looking anymore. A model opened by a message doesn't wait for long.
pub fn window_closed() {
    CLOSED.store(true, Ordering::Relaxed);
}

pub fn stop(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    close();
    status(ctx, ())
}

fn open(ctx: &Arc<Ctx>, launch: Launch, guest: bool) -> Res<()> {
    let _one = ORDER.lock();
    let idle = watts(&ctx.hub.latest());
    let engine = Arc::new(Engine::start(launch.clone())?);
    let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    *STATE.lock() = State {
        phase: Phase::Loading,
        guest,
        engine: Some(engine.clone()),
        launch: Some(launch),
        since: win::now_ms(),
        ..Default::default()
    };
    let ctx = ctx.clone();
    let thread =
        std::thread::Builder::new().name("ai-server".into()).spawn(move || follow(&ctx, &engine, turn, idle))?;
    *THREAD.lock() = Some(thread);
    Ok(())
}

/// Turns it off and waits for the memory to be free.
pub fn close() {
    let _one = ORDER.lock();
    TURN.fetch_add(1, Ordering::SeqCst);
    let thread = THREAD.lock().take();
    if let Some(t) = thread {
        // It may be resting until its next look.
        t.thread().unpark();
        let _ = t.join();
    }
    let mut s = STATE.lock();
    // After a failure, the reason and the log stay for the person to read.
    if s.phase != Phase::Failed {
        *s = State::default();
    }
}

pub fn is_on() -> bool {
    matches!(STATE.lock().phase, Phase::Loading | Phase::Ready)
}

/// Bytes of the open model on the card, when there's a card.
pub fn vram() -> Option<f64> {
    STATE.lock().live.vram
}

/// Port and model of the server, when it can answer.
pub fn ready() -> Option<Launch> {
    let s = STATE.lock();
    s.launch.clone().filter(|_| s.phase == Phase::Ready)
}

/// Is it using this file?
pub fn uses(path: &Path) -> bool {
    let s = STATE.lock();
    matches!(s.phase, Phase::Loading | Phase::Ready) && s.launch.as_ref().is_some_and(|l| l.model == path)
}

/// Turned off for a test that needs the whole card. It comes back when this value ends.
pub struct Paused(Option<(Arc<Ctx>, Launch, bool)>);

pub fn pause(ctx: &Arc<Ctx>) -> Paused {
    let (launch, guest) = {
        let s = STATE.lock();
        (s.launch.clone().filter(|_| matches!(s.phase, Phase::Loading | Phase::Ready)), s.guest)
    };
    if launch.is_some() {
        close();
    }
    Paused(launch.map(|l| (ctx.clone(), l, guest)))
}

impl Drop for Paused {
    fn drop(&mut self) {
        if let Some((ctx, launch, guest)) = self.0.take() {
            if let Err(e) = open(&ctx, launch, guest) {
                fail(e.message);
            }
        }
    }
}

// ---------------------------------------------------------------- following it

fn follow(ctx: &Arc<Ctx>, engine: &Engine, turn: u64, idle: Option<(f64, &'static str)>) {
    let mine = || TURN.load(Ordering::SeqCst) == turn;
    let began = Instant::now();
    match engine.wait_ready(&|| !mine()) {
        Ok(true) => {}
        Ok(false) => return engine.stop(),
        Err(e) => {
            engine.stop();
            return fail(e.message);
        }
    }
    {
        let mut s = STATE.lock();
        (s.phase, s.load_seconds) = (Phase::Ready, Some(began.elapsed().as_secs_f64()));
    }
    // The limits of temperature need a reading per second, even if the person chose a slow pace.
    let _steady = ctx.hub.steady();
    let mut w = Watch::new(engine, idle);
    let mut busy = Instant::now();
    let error = loop {
        if !mine() {
            break None;
        }
        if !engine.is_running() {
            std::thread::sleep(Duration::from_millis(200));
            break Some(engine.failure());
        }
        if w.tick(ctx, engine) {
            busy = Instant::now();
        }
        if is_over(STATE.lock().guest, CLOSED.load(Ordering::Relaxed), busy.elapsed()) {
            break None;
        }
        if let Some(h) = w.hot.filter(|_| settings::read(ctx).guard.stop) {
            let (now, limit) = (temp(h.temp), temp(h.limit));
            break Some(if h.gpu { msg::ai_stopped_gpu(now, limit) } else { msg::ai_stopped_cpu(now, limit) });
        }
        if w.saved.elapsed() > SAVE {
            w.save(ctx);
        }
        let seen = SEEN.lock().is_some_and(|t| t.elapsed() < QUIET);
        let rest = if seen || busy.elapsed() < Duration::from_secs(10) { EVERY } else { QUIET };
        let until = Instant::now() + rest;
        while mine() && Instant::now() < until {
            std::thread::park_timeout(until - Instant::now());
        }
    };
    // What was written since the last reading still counts.
    if engine.is_running() {
        w.tick(ctx, engine);
    }
    engine.stop();
    w.save(ctx);
    *ctx.hub.ai.write() = None;
    match error {
        Some(e) => fail(e),
        // It closed by itself. Whoever turns it off cleans up on its own.
        None if mine() => *STATE.lock() = State::default(),
        None => {}
    }
}

fn fail(error: Text) {
    let mut s = STATE.lock();
    (s.phase, s.error) = (Phase::Failed, Some(error));
    s.live = Live { speed: s.live.speed, ..Default::default() };
}

/// Measured draw of the PC and where it came from. Two sources can't be compared with each other.
fn watts(s: &Snapshot) -> Option<(f64, &'static str)> {
    s.power.measured_w.get().map(|w| (w, s.power.source))
}

/// Energy spent above what the PC already used at rest.
#[derive(Default)]
struct Energy {
    rest: Option<(f64, &'static str)>,
}

impl Energy {
    /// Watt-hours of this interval. `None` = without a sensor, or without knowing the draw at rest.
    fn add(&mut self, busy: bool, now: Option<(f64, &'static str)>, hours: f64) -> Option<f64> {
        let (w, source) = now?;
        let rest = self.rest.filter(|r| r.1 == source);
        if !busy {
            // Follows slowly: a program that opens now and then doesn't change the base at once.
            self.rest = Some((rest.map_or(w, |r| r.0 + (w - r.0) * 0.2), source));
            return None;
        }
        rest.map(|r| (w - r.0).max(0.0) * hours)
    }
}

/// Counters of llama-server since it opened.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Metrics {
    prompt: f64,
    prompt_seconds: f64,
    tokens: f64,
    seconds: f64,
    waiting: f64,
}

fn metrics(text: &str) -> Metrics {
    let of = |name: &str| {
        let line = text.lines().find_map(|l| l.strip_prefix("llamacpp:")?.strip_prefix(name)?.strip_prefix(' '));
        line.and_then(|v| v.trim().parse().ok()).unwrap_or(0.0)
    };
    Metrics {
        prompt: of("prompt_tokens_total"),
        prompt_seconds: of("prompt_seconds_total"),
        tokens: of("tokens_predicted_total"),
        seconds: of("tokens_predicted_seconds_total"),
        waiting: of("requests_deferred"),
    }
}

/// Is it answering, how many tokens the conversation has and how many of them it wrote in this answer.
fn slot(v: &Value) -> (bool, u32, u32) {
    let all = v.as_array().map(Vec::as_slice).unwrap_or_default();
    let busy = all.iter().find(|s| s["is_processing"] == true);
    let Some(s) = busy.or(all.first()) else { return (false, 0, 0) };
    let written = s["next_token"][0]["n_decoded"].as_u64().unwrap_or(0) as u32;
    let read = s["n_prompt_tokens"].as_u64().unwrap_or(0) as u32;
    (busy.is_some(), read + written, written)
}

/// Three readings in a row: one alone may be a spike of the sensor.
#[derive(Default)]
struct Fever {
    gpu: u32,
    cpu: u32,
}

impl Fever {
    fn check(&mut self, gpu: Option<f64>, cpu: Option<f64>, g: &Guard) -> Option<Hot> {
        let count = |n: &mut u32, t: Option<f64>, limit: f64| {
            *n = if g.on && t.is_some_and(|t| t >= limit) { *n + 1 } else { 0 };
            *n >= 3
        };
        let (hot_gpu, hot_cpu) = (count(&mut self.gpu, gpu, g.gpu), count(&mut self.cpu, cpu, g.cpu));
        match (hot_gpu, hot_cpu) {
            (true, _) => gpu.map(|temp| Hot { gpu: true, temp, limit: g.gpu }),
            (_, true) => cpu.map(|temp| Hot { gpu: false, temp, limit: g.cpu }),
            _ => None,
        }
    }
}

/// The card is full and the driver put part of the model in RAM without telling anyone. A few hundred MB there are normal.
pub fn spilled(shared: Option<f64>, used: Option<f64>, total: Option<f64>) -> Option<f64> {
    let (shared, used, total) = (shared?, used?, total?);
    (shared > 512.0 * 1048576.0 && total > 0.0 && used / total > 0.92).then_some(shared)
}

struct Watch {
    began: Instant,
    last: Metrics,
    /// Tokens of the answer in the previous reading, to measure the speed of the current one.
    written: Option<(u32, Instant)>,
    energy: Energy,
    fever: Fever,
    hot: Option<Hot>,
    meter: Option<Meter>,
    saved: Instant,
}

impl Watch {
    fn new(engine: &Engine, rest: Option<(f64, &'static str)>) -> Self {
        Self {
            began: Instant::now(),
            last: Metrics::default(),
            written: None,
            energy: Energy { rest },
            fever: Fever::default(),
            hot: None,
            meter: (engine.launch.gpu_layers > 0).then(|| Meter::of(engine.pid())).flatten(),
            saved: Instant::now(),
        }
    }

    /// Returns whether it answered someone since the last time.
    fn tick(&mut self, ctx: &Arc<Ctx>, engine: &Engine) -> bool {
        let hours = savings::hours(self.began.elapsed());
        self.began = Instant::now();
        let port = engine.launch.port;
        let get = |path: &str| local::get(port, path, Duration::from_millis(1500)).ok().filter(|r| r.0 == 200);
        let (busy, used, written) =
            get("/slots").and_then(|(_, t)| serde_json::from_str(&t).ok()).map_or((false, 0, 0), |v| slot(&v));
        let now = get("/metrics").map_or(self.last, |(_, t)| metrics(&t));
        let snap = ctx.hub.latest();
        let worked = busy || now != self.last;
        let wh = hours.and_then(|hours| self.energy.add(worked, watts(&snap), hours));
        let new = (now.tokens - self.last.tokens).max(0.0);
        let seconds = (now.seconds - self.last.seconds).max(0.0);
        // The one being written now or, when an answer ends, its average.
        let going = self
            .written
            .filter(|(n, _)| busy && written > *n)
            .map(|(n, t)| (written - n) as f64 / t.elapsed().as_secs_f64());
        let speed = going.or((new > 0.0 && seconds > 0.0).then(|| new / seconds));
        self.written = busy.then(|| (written, Instant::now()));
        let (vram, shared) =
            self.meter.as_mut().and_then(Meter::read).map_or((None, None), |(d, s)| (Some(d), Some(s)));
        let g = super::card(&snap).filter(|_| engine.launch.gpu_layers > 0);
        let spill = g.and_then(|g| spilled(shared, g.vram_used.get(), g.vram_total.get()));
        self.hot = self.fever.check(g.and_then(|g| g.temp.get()), snap.cpu.temp.get(), &settings::read(ctx).guard);

        let mut s = STATE.lock();
        s.session.prompt += (now.prompt - self.last.prompt).max(0.0) as u64;
        s.session.tokens += new as u64;
        s.session.seconds += seconds + (now.prompt_seconds - self.last.prompt_seconds).max(0.0);
        if let Some(wh) = wh {
            s.session.wh += wh;
            s.session.measured += new as u64;
            s.session.missing = s.session.missing.or(Missing::of(&snap.power));
        }
        self.last = now;
        s.live = Live {
            active: busy,
            waiting: now.waiting as u32,
            used: if used > 0 { used } else { s.live.used },
            speed: speed.or(s.live.speed),
            vram,
            shared,
            ram: win::working_set(engine.pid()).map(|b| b as f64),
        };
        (s.hot, s.spill) = (self.hot, spill);
        let live = AiLive {
            model: engine.launch.name.clone(),
            active: busy,
            speed: s.live.speed,
            vram,
            used: s.live.used,
            context: engine.launch.context,
            hot: self.hot.is_some(),
            spilled: spill.is_some(),
        };
        drop(s);
        *ctx.hub.ai.write() = Some(live);
        worked
    }

    fn save(&mut self, ctx: &Ctx) {
        self.saved = Instant::now();
        if unsaved() == Session::default() {
            return;
        }
        if settings::update(ctx, |s| unsaved().add_to(&mut s.totals)).is_ok() {
            settle();
        }
    }
}

/// Everything until now is already in the totals.
pub fn settle() {
    let mut s = STATE.lock();
    s.counted = s.session;
}

/// What the server has done since the last time that the totals were saved.
pub fn unsaved() -> Session {
    let s = STATE.lock();
    let (now, before) = (s.session, s.counted);
    Session {
        prompt: now.prompt - before.prompt,
        tokens: now.tokens - before.tokens,
        seconds: now.seconds - before.seconds,
        wh: now.wh - before.wh,
        measured: now.measured - before.measured,
        missing: if now.measured > before.measured { now.missing } else { Missing::default() },
    }
}

/// Is it time to close the model that a message opened? `idle` = since the last request.
fn is_over(guest: bool, closed: bool, idle: Duration) -> bool {
    guest && idle >= if closed { ALONE } else { IDLE }
}

#[cfg(test)]
pub mod sample {
    use super::*;

    /// The state of the server for one test at a time. It's given back clean.
    pub struct Alone {
        _one: parking_lot::MutexGuard<'static, ()>,
    }

    pub fn alone() -> Alone {
        static ONE: Mutex<()> = Mutex::new(());
        Alone { _one: ONE.lock() }
    }

    impl Drop for Alone {
        fn drop(&mut self) {
            *STATE.lock() = State::default();
        }
    }

    pub fn has_open(model: &Path) {
        let mut s = STATE.lock();
        (s.phase, s.launch) = (Phase::Ready, Some(Launch { model: model.into(), ..engine::sample::launch() }));
    }

    /// As if the server had written this many tokens since it was turned on.
    pub fn wrote(tokens: u64) {
        STATE.lock().session.tokens = tokens;
    }

    pub fn without_the_card() {
        let mut s = STATE.lock();
        (s.session.measured, s.session.missing.gpu) = (s.session.measured + 1, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_counters_of_llama_server() {
        // Real answers of llama.cpp 1.2.
        let text = "# HELP llamacpp:prompt_tokens_total Number of prompt tokens processed\n# TYPE llamacpp:prompt_tokens_total counter\nllamacpp:prompt_tokens_total 10\nllamacpp:prompt_seconds_total 0.026919\nllamacpp:tokens_predicted_total 4\nllamacpp:tokens_predicted_seconds_total 0.031502\nllamacpp:requests_deferred 2\n";
        let m = metrics(text);
        assert_eq!((m.prompt, m.tokens, m.waiting), (10.0, 4.0, 2.0));
        assert!((m.seconds - 0.031502).abs() < 1e-9 && (m.prompt_seconds - 0.026919).abs() < 1e-9);
        assert_eq!(metrics("nothing"), Metrics::default());
        let v = serde_json::json!([{ "id": 0, "n_ctx": 4096, "is_processing": true, "n_prompt_tokens": 13, "next_token": [{ "n_decoded": 7 }] }]);
        assert_eq!(slot(&v), (true, 20, 7));
        assert_eq!(slot(&Value::Null), (false, 0, 0));
    }

    #[test]
    fn energy_only_counts_what_goes_above_the_rest() {
        let mut e = Energy::default();
        assert_eq!(e.add(true, Some((100.0, "components")), 1.0), None, "the draw at rest isn't known yet");
        assert_eq!(e.add(false, Some((40.0, "components")), 1.0), None);
        assert_eq!(e.add(true, Some((100.0, "components")), 0.5), Some(30.0));
        assert_eq!(e.add(true, Some((30.0, "components")), 0.5), Some(0.0));
        // On battery the measurement is of the whole PC: the previous base doesn't apply.
        assert_eq!(e.add(true, Some((90.0, "battery")), 0.5), None);
        assert_eq!(e.add(true, None, 0.5), None);
    }

    #[test]
    fn a_model_opened_by_a_message_leaves_the_memory_by_itself() {
        let min = |n: u64| Duration::from_secs(n * 60);
        assert!(!is_over(true, false, min(9)) && is_over(true, false, min(10)));
        // With the window closed, a game may need the memory of the card.
        assert!(!is_over(true, true, Duration::from_secs(10)) && is_over(true, true, min(1)));
        // The one that the person turned on stays until the person turns it off.
        assert!(!is_over(false, true, min(600)));
    }

    /// A benchmark borrows the memory of the server, and another program may take its port in the meantime.
    #[test]
    fn a_server_that_does_not_come_back_says_why() {
        let _server = sample::alone();
        let ctx = Ctx::new(crate::core::paths::Paths::at(crate::core::paths::temp_dir("ai-server-back")));
        let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let launch = Launch { port: taken.local_addr().unwrap().port(), ..engine::sample::launch() };
        drop(Paused(Some((ctx, launch, false))));
        let s = STATE.lock();
        assert_eq!((s.phase, s.error.is_some()), (Phase::Failed, true));
    }

    #[test]
    fn warns_only_after_three_hot_readings() {
        let g = Guard { on: true, gpu: 85.0, cpu: 95.0, stop: false };
        let mut f = Fever::default();
        assert_eq!(f.check(Some(90.0), None, &g), None);
        assert_eq!(f.check(Some(90.0), None, &g), None);
        assert_eq!(f.check(Some(90.0), None, &g), Some(Hot { gpu: true, temp: 90.0, limit: 85.0 }));
        assert_eq!(f.check(Some(80.0), None, &g), None);
        assert_eq!(f.check(Some(90.0), Some(96.0), &g), None);
        f.check(None, Some(96.0), &g);
        assert_eq!(f.check(None, Some(97.0), &g), Some(Hot { gpu: false, temp: 97.0, limit: 95.0 }));
        assert_eq!(f.check(None, Some(99.0), &Guard { on: false, ..g }), None);
    }

    #[test]
    fn a_full_card_with_memory_in_ram_is_a_spill() {
        let gb = 1073741824.0;
        assert_eq!(spilled(Some(2.0 * gb), Some(5.9 * gb), Some(6.0 * gb)), Some(2.0 * gb));
        assert_eq!(spilled(Some(0.3 * gb), Some(5.9 * gb), Some(6.0 * gb)), None);
        assert_eq!(spilled(Some(2.0 * gb), Some(3.0 * gb), Some(6.0 * gb)), None);
        assert_eq!(spilled(None, Some(5.9 * gb), Some(6.0 * gb)), None);
    }
}
