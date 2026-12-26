//! The conversation with a local model, and the arena: the same question to two models, one after the other. The texts stay
//! in the memory of the app and are never written to the disk.

use super::engine::{self, Engine};
use super::runtime::{self, Target};
use super::settings::{self, Options, Sampling};
use super::talk::{self, Message, Piece, Server, Stats, Who};
use super::vram::Meter;
use super::{calc, ports, savings, server};
use crate::core::heavy::Heavy;
use crate::core::worker::{Status, Worker};
use crate::core::{win, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// The answer being written.
#[derive(Clone, Default)]
struct Answer {
    text: String,
    thinking: String,
    reading: Option<(u32, u32)>,
    stats: Stats,
    context: Option<u64>,
    error: Option<Text>,
}

static CHAT: LazyLock<Worker<Answer>> = LazyLock::new(Default::default);

#[derive(Debug, Deserialize)]
pub struct Ask {
    pub to: Target,
    pub messages: Vec<Message>,
    /// `None` = the saved ones.
    pub sampling: Option<Sampling>,
}

/// What the screen already has, in the numbers of the previous reply.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Have {
    pub text: usize,
    pub thinking: usize,
}

/// Only what is new since `Have`.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Reply {
    pub text: String,
    pub thinking: String,
    pub have: (usize, usize),
    /// Tokens of the question already read, out of the total.
    pub reading: Option<(u32, u32)>,
    pub stats: Stats,
    /// How many tokens fit in the conversation.
    pub context: Option<u64>,
    /// Bytes in use on the card, by every program.
    pub vram: Option<f64>,
    pub error: Option<Text>,
    pub running: bool,
}

/// The instructions of the person go first.
pub fn with_system(s: &Sampling, mut messages: Vec<Message>) -> Vec<Message> {
    let has = messages.first().is_some_and(|m| m.role == Who::System);
    if !has && !s.system.trim().is_empty() {
        messages.insert(0, Message { role: Who::System, content: s.system.trim().into() });
    }
    messages
}

pub fn ask(ctx: &Arc<Ctx>, a: Ask) -> Res<Reply> {
    if let Some(test) = Heavy::current() {
        return Err(ApiError::new(msg::heavy_busy(test)));
    }
    if a.messages.iter().all(|m| m.content.trim().is_empty()) {
        return Err(ApiError::invalid(msg::ai_empty_question()));
    }
    let s = a.sampling.unwrap_or_else(|| settings::read(ctx).sampling);
    let messages = with_system(&s, a.messages);
    let to = runtime::resolve(ctx, &a.to)?;
    runtime::remember(ctx, &a.to);
    let (own, pc) = (a.to.runtime == runtime::Id::Llama, ctx.clone());
    CHAT.start("ai-chat", Answer::default(), move |w| {
        let mut known = false;
        let mut each = |p: Piece, stats: &Stats| {
            if !known && !matches!(p, Piece::Reading(..)) {
                // By now the server has the model in memory and knows how much fits.
                known = true;
                let l = ports::loaded(&to.at, to.kind, to.model.as_deref().unwrap_or_default());
                w.update(|x| x.context = l.and_then(|l| l.context));
            }
            w.update(|x| {
                x.stats = *stats;
                match p {
                    Piece::Reading(done, total) => x.reading = Some((done, total)),
                    Piece::Thinking(t) => x.thinking.push_str(t),
                    Piece::Text(t) => x.text.push_str(t),
                }
            });
        };
        let mut answer = || talk::ask(&to, &messages, &s, &|| w.cancelled(), &mut each);
        let r = if own { answer() } else { counted(&pc, &to, answer) };
        w.update(|x| match r {
            Ok(stats) => x.stats = stats,
            Err(e) => x.error = Some(e.message),
        });
    })?;
    answer(ctx, Have::default())
}

pub fn answer(ctx: &Arc<Ctx>, h: Have) -> Res<Reply> {
    // Read before the text: this way the last piece is never lost.
    let running = CHAT.is_running();
    let vram = super::card(&ctx.hub.latest()).and_then(|g| g.vram_used.get());
    Ok(CHAT.update(|a| Reply {
        text: a.text.get(h.text..).unwrap_or(&a.text).to_string(),
        thinking: a.thinking.get(h.thinking..).unwrap_or(&a.thinking).to_string(),
        have: (a.text.len(), a.thinking.len()),
        reading: a.reading,
        stats: a.stats,
        context: a.context,
        vram,
        error: a.error.clone(),
        running,
    }))
}

pub fn stop(ctx: &Arc<Ctx>, h: Have) -> Res<Reply> {
    CHAT.stop_and_wait(Duration::from_secs(3));
    answer(ctx, h)
}

// ---------------------------------------------------------------- arena

/// A file, that alkaline opens by itself with llama.cpp, or a model of a program that is already on.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Contestant {
    File { file: PathBuf },
    Program(Target),
}

#[derive(Debug, Deserialize)]
pub struct Round {
    pub prompt: String,
    pub sampling: Option<Sampling>,
    pub sides: [Contestant; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    #[default]
    Waiting,
    Loading,
    Writing,
    Done,
    Failed,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Side {
    pub name: String,
    pub quant: Option<String>,
    pub phase: Phase,
    pub text: String,
    pub thinking: String,
    pub stats: Stats,
    /// Seconds loading the model.
    pub load: Option<f64>,
    /// Most bytes on the card. `null` = the server doesn't say.
    pub vram: Option<f64>,
    pub error: Option<Text>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Arena {
    pub prompt: String,
    pub seed: Option<u32>,
    pub sides: Vec<Side>,
}

static ARENA: LazyLock<Worker<Arena>> = LazyLock::new(Default::default);

pub fn arena_start(ctx: &Arc<Ctx>, r: Round) -> Res<Status<Arena>> {
    if r.prompt.trim().is_empty() {
        return Err(ApiError::invalid(msg::ai_empty_question()));
    }
    let heavy = Heavy::begin(msg::ai_arena())?;
    CHAT.stop_and_wait(Duration::from_secs(3));
    let mut s = r.sampling.unwrap_or_else(|| settings::read(ctx).sampling);
    // Luck has to be the same on both sides.
    if s.seed.is_none() {
        let mut b = [0; 4];
        win::random(&mut b)?;
        // Half of the range: some programs read the seed as a signed number.
        s.seed = Some(u32::from_le_bytes(b) >> 1);
    }
    let sides = r.sides.iter().map(|c| Side { name: name(c), quant: quant(c), ..Default::default() }).collect();
    let arena = Arena { prompt: r.prompt.clone(), seed: s.seed, sides };
    let ctx = ctx.clone();
    ARENA.start("ai-arena", arena, move |w| {
        let _heavy = heavy;
        let files = r.sides.iter().any(|c| matches!(c, Contestant::File { .. }));
        let _paused = files.then(|| server::pause(&ctx));
        let messages = with_system(&s, vec![Message { role: Who::User, content: r.prompt.clone() }]);
        for (i, c) in r.sides.iter().enumerate() {
            if w.cancelled() {
                break;
            }
            if let Err(e) = fight(&ctx, w, i, c, &messages, &s) {
                w.update(|a| (a.sides[i].phase, a.sides[i].error) = (Phase::Failed, Some(e.message)));
            }
        }
    })?;
    Ok(ARENA.status())
}

pub fn arena_status(_: &Arc<Ctx>, _: ()) -> Res<Status<Arena>> {
    Ok(ARENA.status())
}

pub fn arena_stop(_: &Arc<Ctx>, _: ()) -> Res<Status<Arena>> {
    ARENA.stop_and_wait(Duration::from_secs(10));
    Ok(ARENA.status())
}

pub fn shutdown() {
    CHAT.stop();
    ARENA.stop_and_wait(Duration::from_secs(10));
}

fn name(c: &Contestant) -> String {
    match c {
        Contestant::File { file } => super::models::name_of(file),
        Contestant::Program(t) => {
            t.model.clone().filter(|m| !m.is_empty()).unwrap_or_else(|| t.runtime.name().to_string())
        }
    }
}

fn quant(c: &Contestant) -> Option<String> {
    let Contestant::File { file } = c else { return None };
    calc::file_info(file).ok()?.quant.clone()
}

/// An answer that the managed server doesn't see: it enters the savings here, unless another PC wrote it.
fn counted(ctx: &Ctx, to: &Server, answer: impl FnOnce() -> Res<Stats>) -> Res<Stats> {
    if !to.at.is_here() {
        return answer();
    }
    let (r, spent) = savings::measured(ctx, answer);
    if let Ok(stats) = &r {
        savings::count(ctx, stats, spent);
    }
    r
}

/// One side of the arena, from opening the model to the last word.
fn fight(ctx: &Arc<Ctx>, w: &'static Worker<Arena>, i: usize, c: &Contestant, m: &[Message], s: &Sampling) -> Res<()> {
    w.update(|a| a.sides[i].phase = Phase::Loading);
    let mut own = None;
    let to = match c {
        Contestant::Program(t) => Server { once: true, ..runtime::resolve(ctx, t)? },
        Contestant::File { file } => {
            let o = Options { port: engine::free_port()?, ..settings::read(ctx).server.with_model(file.clone()) };
            let launch = engine::prepare(ctx, &o)?;
            let began = Instant::now();
            let engine = Engine::start(launch)?;
            if !engine.wait_ready(&|| w.cancelled())? {
                return Ok(());
            }
            w.update(|a| a.sides[i].load = Some(began.elapsed().as_secs_f64()));
            let port = engine.launch.port;
            own = Some(engine);
            Server { at: port.into(), kind: ports::Kind::Llama, model: None, once: true }
        }
    };
    let mut meter = own.as_ref().and_then(|e| Meter::of(e.pid()));
    let has_gpu = !to.at.is_here() || super::has_gpu(ctx);
    let (mut looked, mut asked) = (Instant::now(), false);
    let mut each = |p: Piece, stats: &Stats| {
        if own.is_none() && !asked && !matches!(p, Piece::Reading(..)) {
            asked = true;
            let l = ports::loaded(&to.at, to.kind, to.model.as_deref().unwrap_or_default());
            w.update(|a| a.sides[i].vram = l.and_then(|l| l.in_a_pc(has_gpu).vram));
        }
        if looked.elapsed() > Duration::from_millis(400) {
            looked = Instant::now();
            if let Some((on_card, _)) = meter.as_mut().and_then(Meter::read) {
                w.update(|a| a.sides[i].vram = Some(a.sides[i].vram.unwrap_or(0.0).max(on_card)));
            }
        }
        w.update(|a| {
            let x = &mut a.sides[i];
            (x.phase, x.stats) = (Phase::Writing, *stats);
            match p {
                Piece::Reading(..) => {}
                Piece::Thinking(t) => x.thinking.push_str(t),
                Piece::Text(t) => x.text.push_str(t),
            }
        });
    };
    let r = counted(ctx, &to, || talk::ask(&to, m, s, &|| w.cancelled(), &mut each));
    // The process closed in the middle: its own words explain more than "the connection was lost".
    let r = r.map_err(|e| match own.as_ref().filter(|e| !e.is_running()) {
        Some(engine) => ApiError::new(engine.failure()),
        None => e,
    });
    if let Some(e) = &own {
        e.stop();
    }
    let stats = r?;
    w.update(|a| {
        let x = &mut a.sides[i];
        (x.phase, x.load) = (Phase::Done, x.load.or(stats.load));
        x.stats = stats;
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::local::sample;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::until;
    use serde_json::json;

    /// The program answers in this port.
    fn at(ctx: &Ctx, runtime: &str, port: u16) {
        ctx.update_config(|c| c.ai.programs.entry(runtime.into()).or_default().address = port.to_string()).unwrap();
    }

    #[test]
    fn gives_only_the_new_words_of_the_answer() {
        let _g = crate::core::heavy::TEST.lock();
        let ctx = Ctx::new(Paths::at(temp_dir("ai-chat")));
        let (port, asked) = sample::server(
            vec![
                "HTTP/1.1 200 OK\r\n\r\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"Olá, \"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"você\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
            ],
            50,
        );
        at(&ctx, "jan", port);
        let q: Ask = serde_json::from_value(json!({
            "to": { "runtime": "jan", "model": "m" },
            "messages": [{ "role": "user", "content": "Oi" }],
            "sampling": { "system": "Be brief." },
        }))
        .unwrap();
        ask(&ctx, q).unwrap();
        assert!(until(20, || !CHAT.is_running()));
        let all = answer(&ctx, Have::default()).unwrap();
        assert_eq!((all.text.as_str(), all.error.as_ref()), ("Olá, você", None));
        let more = answer(&ctx, Have { text: "Olá, ".len(), thinking: 0 }).unwrap();
        assert_eq!((more.text.as_str(), more.have), ("você", all.have));
        assert!(answer(&ctx, Have { text: all.have.0, thinking: 0 }).unwrap().text.is_empty());
        let asked = asked.join().unwrap();
        assert!(
            asked.contains(r#"[{"content":"Be brief.","role":"system"},{"content":"Oi","role":"user"}]"#),
            "{asked}"
        );
        // The next question, on any screen, starts with the same model.
        assert_eq!(ctx.config().ai.programs["jan"].model, "m");
        assert_eq!(settings::read(&ctx).totals.tokens, 2, "it enters the savings");
    }

    #[test]
    fn the_arena_asks_both_the_same_with_the_same_luck() {
        let _g = crate::core::heavy::TEST.lock();
        let ctx = Ctx::new(Paths::at(temp_dir("ai-arena")));
        let page = |text: &'static str| {
            vec![
                "HTTP/1.1 200 OK\r\n\r\n",
                text,
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
            ]
        };
        let (a, asked_a) = sample::server(page("data: {\"choices\":[{\"delta\":{\"content\":\"A\"}}]}\n\n"), 0);
        let (b, asked_b) = sample::server(page("data: {\"choices\":[{\"delta\":{\"content\":\"B\"}}]}\n\n"), 0);
        at(&ctx, "jan", a);
        at(&ctx, "lmstudio", b);
        let side = |runtime: &str| json!({ "runtime": runtime, "model": format!("m-{runtime}") });
        let r = serde_json::from_value(json!({ "prompt": "Oi", "sides": [side("jan"), side("lmstudio")] })).unwrap();
        arena_start(&ctx, r).unwrap();
        assert!(until(30, || !ARENA.is_running()));
        let end = ARENA.get();
        assert_eq!(end.sides.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["A", "B"]);
        assert!(end.sides.iter().all(|s| s.phase == Phase::Done && s.error.is_none()));
        assert_eq!(settings::read(&ctx).totals.tokens, 2);
        let seed = format!("\"seed\":{}", end.seed.unwrap());
        assert!(asked_a.join().unwrap().contains(&seed) && asked_b.join().unwrap().contains(&seed));
        assert!(Heavy::current().is_none());
    }
}
