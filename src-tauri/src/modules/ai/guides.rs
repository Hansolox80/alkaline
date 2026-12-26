//! Guides that look at this PC before answering: which model to choose, and what to check when something goes wrong.

use super::catalog::{self, Card, Entry, Task, MODELS};
use super::engine::Launch;
use super::gguf::{Info, Integrity};
use super::hardware::{self, Drive, Hardware};
use super::server::{self, Phase};
use super::settings::{self, Options, Sampling};
use super::{accel, calc, env, files, models, ports, runs, runtime as engines, vram};
use crate::core::llm::{self, Cache, Fit, Plan, Room, Setup};
use crate::core::providers::Limit;
use crate::core::runtime::{self, Backend};
use crate::core::{fmt, ip, Ctx, Res};
use crate::i18n::{msg, Key, Text};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

// ---------------------------------------------------------------- which model to choose

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Speed,
    Balance,
    Quality,
}

impl Priority {
    /// Tokens per second that make sense for each choice. People read about 5 per second.
    fn enough(self) -> f64 {
        match self {
            Self::Speed => 40.0,
            Self::Balance => 15.0,
            Self::Quality => 6.0,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Wish {
    pub task: Task,
    pub priority: Priority,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub model: Card,
    pub quant: String,
    pub bytes: f64,
    pub plan: Plan,
    /// Commands that download the model and open it.
    pub ollama: String,
    pub llama: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Picked {
    pub list: Vec<Suggestion>,
    /// None reaches the speed of the choice on this PC: these are the fastest ones.
    pub slow: bool,
    /// The speed that the choice asks for, in tokens per second.
    pub enough: f64,
    /// Nothing for this task fits on this PC: memory that the smallest one needs.
    pub needs: Option<u64>,
}

fn middle(p: &Plan) -> f64 {
    p.tokens.map_or(0.0, |(low, high)| (low + high) / 2.0)
}

/// Part of the RAM that a model can take without asking the person to close everything.
const COMFORT: f64 = 0.6;
/// What the specialty of a model is worth in the order of the catalog.
const SPECIALTY: u8 = 6;

/// The best three for a task: the most capable ones that reach the speed of the choice.
fn choose(w: &Wish, gpu: Option<Room>, ram: Room) -> (Vec<(&'static Entry, calc::Cell)>, bool) {
    let senses = matches!(w.task, Task::Vision | Task::Audio);
    let mut fast: Vec<(&'static Entry, calc::Cell)> = vec![];
    let mut rest = vec![];
    for e in MODELS.iter().filter(|e| e.is(w.task)) {
        let cells: Vec<_> = e.cells(senses, gpu, ram).into_iter().filter(|c| c.plan.fit != Fit::No).collect();
        let light = |p: &Plan| w.priority == Priority::Quality || p.ram as f64 <= ram.bytes * COMFORT;
        let mut good = cells.iter().filter(|c| middle(&c.plan) >= w.priority.enough() && light(&c.plan));
        // The smaller file is faster, the larger one more faithful.
        let good = match w.priority {
            Priority::Quality => good.next_back(),
            _ => good.min_by(|a, b| a.bytes.total_cmp(&b.bytes)),
        };
        match (good, cells.first()) {
            (Some(c), _) => fast.push((e, c.clone())),
            (None, Some(c)) => rest.push((e, c.clone())),
            _ => {}
        }
    }
    let slow = fast.is_empty();
    if slow {
        rest.sort_by(|a, b| middle(&b.1.plan).total_cmp(&middle(&a.1.plan)));
        fast = rest;
    } else {
        let place = |e: &Entry| e.rank + if e.tasks[0] == w.task { SPECIALTY } else { 0 };
        fast.sort_by_key(|x| std::cmp::Reverse(place(x.0)));
    }
    fast.truncate(3);
    (fast, slow)
}

/// Downloads the file from the page of the model and opens it with the numbers of this PC.
fn command(e: &Entry, quant: &str, p: &Plan, threads: u32) -> String {
    let moe = if p.cpu_moe > 0 { format!(" -ncmoe {}", p.cpu_moe) } else { String::new() };
    let context = Setup::default().context;
    format!("llama-server -hf {}:{quant} -c {context} -ngl {}{moe} -t {threads} -fa on", e.repo, p.on_gpu)
}

pub fn pick(ctx: &Arc<Ctx>, w: Wish) -> Res<Picked> {
    let h = hardware::read(ctx);
    let (list, slow) = choose(&w, h.room, h.ram_room());
    let of = |(e, c): (&'static Entry, calc::Cell)| Suggestion {
        model: catalog::card(e, h.room, h.ram_room()),
        ollama: format!("ollama run hf.co/{}:{}", e.repo, c.quant),
        llama: command(e, &c.quant, &c.plan, h.cpu.best),
        quant: c.quant,
        bytes: c.bytes,
        plan: c.plan,
    };
    let needs = list.is_empty().then(|| smallest(w.task)).flatten();
    Ok(Picked { list: list.into_iter().map(of).collect(), slow, enough: w.priority.enough(), needs })
}

/// Memory of the smallest model that does a task.
fn smallest(task: Task) -> Option<u64> {
    let need =
        |e: &Entry| e.files.first().map(|(_, b)| e.model.need(*b as f64 + e.extra as f64, &Setup::default()).total);
    MODELS.iter().filter(|e| e.is(task)).filter_map(need).min()
}

// ---------------------------------------------------------------- when something goes wrong

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Problem {
    /// Out of memory.
    Memory,
    /// Two or three words per second.
    Slow,
    /// Answers without sense or full of marks.
    Garbled,
    /// The model never finishes loading.
    Stuck,
}

#[derive(Debug, Deserialize)]
pub struct Which {
    pub problem: Problem,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Ok,
    Bad,
    /// It can't be known now, and the text says why.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Step {
    pub state: State,
    pub title: Key,
    pub text: Text,
    /// The screen where it's solved.
    pub tab: Option<&'static str>,
}

/// The active engine, when it isn't the server of alkaline.
struct Theirs {
    row: engines::Row,
    /// The model that answers, when it's in the memory now.
    open: Option<ports::Loaded>,
}

impl Theirs {
    fn of(row: engines::Row) -> Option<Self> {
        let open = row.loaded.iter().find(|l| Some(&l.name) == row.model.as_ref()).cloned();
        (row.id != engines::Id::Llama).then_some(Self { row, open })
    }

    fn is_ollama(&self) -> bool {
        self.row.id == engines::Id::Ollama
    }

    /// The options that Ollama uses to open a model: the ones of the Playground, its own settings and what it chooses by
    /// itself, from the memory of all the cards together. The other programs don't tell theirs.
    fn options(&self, s: &Sampling, memory: f64, set: impl Fn(&str) -> Option<String>) -> Options {
        let gib = 1024f64.powi(3);
        let by_itself = match memory / gib {
            m if m >= 47.0 => 262_144,
            m if m >= 23.0 => 32_768,
            _ => 4096,
        };
        let number = |name: &str| set(name)?.trim().parse().ok().filter(|n| *n > 0);
        let open = self.open.as_ref().and_then(|l| l.context).and_then(|c| u32::try_from(c).ok());
        Options {
            context: open.or(s.context).or_else(|| number("OLLAMA_CONTEXT_LENGTH")).unwrap_or(by_itself),
            cache: match set("OLLAMA_KV_CACHE_TYPE").as_deref() {
                Some("q8_0") => Cache::Q8,
                Some("q4_0") => Cache::Q4,
                _ => Cache::F16,
            },
            flash: set("OLLAMA_FLASH_ATTENTION").as_deref() != Some("0"),
            gpu_layers: s.gpu_layers,
            threads: s.threads,
            ..Options::default()
        }
    }
}

/// What was read from the PC, from the server and from the file.
struct Facts {
    theirs: Option<Theirs>,
    h: Hardware,
    phase: Phase,
    error: Option<Text>,
    launch: Option<Launch>,
    live: server::Live,
    spill: Option<f64>,
    options: Options,
    sampling: Sampling,
    model: Option<Loaded>,
    /// Builds of llama.cpp that are ready to use, and the best one for this PC.
    builds: Vec<(Backend, String)>,
    best: Backend,
    /// How fast this PC opens models.
    pace: calc::Pace,
    port_busy: bool,
    /// Bytes of the card with the programs that run models. They aren't a problem.
    mine: f64,
    on_battery: Option<bool>,
    /// Why the card is slowing down at this moment.
    limits: Vec<Limit>,
}

struct Loaded {
    name: String,
    info: Arc<Info>,
    integrity: Integrity,
    drive: Option<Drive>,
}

fn facts(ctx: &Arc<Ctx>) -> Facts {
    let s = settings::read(ctx);
    let theirs = engines::active(ctx).ok().flatten().and_then(Theirs::of);
    let now = server::status(ctx, ()).ok().filter(|_| theirs.is_none());
    let launch = now.as_ref().and_then(|n| n.launch.clone());
    // The model in use counts more than the one chosen for next time.
    let path = match &theirs {
        Some(e) if e.is_ollama() && !e.row.remote => e.row.model.as_deref().and_then(models::weights_of),
        Some(_) => None,
        None => launch.as_ref().map(|l| l.model.clone()).or(s.server.model.clone()),
    };
    let model = path.and_then(|p| {
        let info = calc::file_info(&p).ok()?;
        let name = models::name_of(&p);
        let parts = files::inspect(ctx, files::OnePath { path: p.clone() }).map(|i| i.parts).unwrap_or_default();
        let bad = parts.iter().map(|x| x.integrity).find(|i| !matches!(i, Integrity::Ok | Integrity::Unknown));
        Some(Loaded { name, info, integrity: bad.unwrap_or(Integrity::Ok), drive: hardware::drive_of(ctx, &p) })
    });
    let snap = ctx.hub.latest();
    let phase = now.as_ref().map_or(Phase::Off, |n| n.phase);
    let h = hardware::read(ctx);
    let told: f64 = theirs.iter().flat_map(|e| &e.row.loaded).filter_map(|l| l.vram).sum();
    let measured = vram::status(ctx, ()).map_or(0.0, |v| vram::of_engines(&v));
    let options = match &theirs {
        Some(e) => e.options(&s.sampling, h.gpus.iter().map(|g| g.total).sum(), env::value),
        None => s.server,
    };
    Facts {
        pace: calc::Pace::of(&runs::read(ctx), h.drive.as_ref()),
        mine: measured.max(told),
        theirs,
        h,
        error: now.as_ref().and_then(|n| n.error.clone()),
        launch,
        live: now.as_ref().map(|n| n.live.clone()).unwrap_or_default(),
        spill: now.and_then(|n| n.spill),
        model,
        builds: runtime::builds(&ctx.paths).into_iter().map(|b| (b.backend, b.tag)).collect(),
        best: accel::build(),
        port_busy: matches!(phase, Phase::Off | Phase::Failed) && ip::is_listening(options.port),
        on_battery: snap.on_ac.map(|ac| !ac),
        limits: snap.gpu().filter(|g| !g.integrated).map(|g| g.limits.clone()).unwrap_or_default(),
        options,
        sampling: s.sampling,
        phase,
    }
}

pub fn trouble(ctx: &Arc<Ctx>, w: Which) -> Res<Vec<Step>> {
    let f = facts(ctx);
    Ok(match w.problem {
        Problem::Memory => memory(&f),
        Problem::Slow => slow(&f),
        Problem::Garbled => garbled(&f),
        Problem::Stuck => stuck(&f),
    })
}

fn ok(title: Key, text: Text) -> Step {
    Step { state: State::Ok, title, text, tab: None }
}

fn bad(title: Key, text: Text, tab: &'static str) -> Step {
    Step { state: State::Bad, title, text, tab: Some(tab) }
}

fn unknown(title: Key, text: Text, tab: Option<&'static str>) -> Step {
    Step { state: State::Unknown, title, text, tab }
}

fn size(v: f64) -> fmt::Size {
    fmt::size(v.max(0.0) as u64)
}

impl Facts {
    /// The model is in the memory now.
    fn is_on(&self) -> bool {
        self.theirs.as_ref().map_or(self.phase == Phase::Ready, |e| e.open.is_some())
    }

    /// Where the options of the opening of a model are.
    fn options_tab(&self) -> &'static str {
        if self.theirs.is_some() {
            "ai.playground"
        } else {
            "ai.engines"
        }
    }

    /// The card that holds the models, if there is one.
    fn card(&self) -> Option<&hardware::Gpu> {
        self.h.gpus.iter().filter(|g| g.holds_models()).max_by(|a, b| a.total.total_cmp(&b.total))
    }

    fn setup(&self) -> Setup {
        let o = &self.options;
        let cache = if o.flash { o.cache } else { Cache::F16 };
        Setup { context: o.context, cache, flash: o.flash, ..Default::default() }
    }

    /// How the model is divided with the memory that is free now.
    fn plan(&self, m: &Loaded) -> llm::Plan {
        llm::plan(&m.info.model, m.info.bytes as f64, &self.setup(), self.h.room_now, self.h.ram_room_now())
    }

    fn no_model(&self, title: Key) -> Step {
        match &self.theirs {
            Some(e) if e.is_ollama() && e.row.models.is_empty() => {
                unknown(title, msg::ai_runtime_empty(&e.row.name), Some("ai.models"))
            }
            // In WSL, in Docker, in another PC, or a model of its cloud.
            Some(e) if e.is_ollama() => {
                let name = e.row.model.clone().unwrap_or_else(|| e.row.name.to_string());
                unknown(title, msg::ai_fix_files_elsewhere(name), None)
            }
            Some(_) => unknown(title, msg::ai_fix_no_file(), Some("ai.engines")),
            None => unknown(title, msg::ai_fix_choose_model(), Some("ai.engines")),
        }
    }

    /// What answers in the place of the server of alkaline, and if it answers.
    fn engine(&self) -> Step {
        let title = Key::ai_fix_engine_title;
        match (&self.theirs, self.builds.first()) {
            (Some(Theirs { row, .. }), _) => match &row.help {
                Some(help) => bad(title, help.clone(), "ai.engines"),
                None => ok(title, msg::ai_fix_engine_ok(&row.name, row.address.as_deref().unwrap_or_default())),
            },
            (None, Some((b, tag))) => ok(title, msg::ai_fix_runtime_ok(b.label(), tag)),
            (None, None) => bad(title, msg::ai_fix_engine_none(), "ai.engines"),
        }
    }

    /// Where the model of another program is. `None` = the server of alkaline says more than this.
    fn on_card(&self) -> Option<Step> {
        let title = Key::ai_fix_card_title;
        let Theirs { row, open } = self.theirs.as_ref()?;
        let name = row.model.clone().unwrap_or_else(|| row.name.to_string());
        let Some(l) = open else { return Some(unknown(title, msg::ai_fix_model_closed(name), Some("ai.playground"))) };
        Some(match l.vram.zip(l.size).filter(|(_, all)| *all > 0.0).map(|(card, all)| card / all) {
            // Ollama counts a little differently in each of the two numbers.
            Some(part) if part > 0.99 => ok(title, msg::ai_fix_card_ok()),
            Some(part) if part > 0.0 => bad(title, msg::ai_fix_card_part(fmt::num(part * 100.0, 0)), "ai.readiness"),
            Some(_) => bad(title, msg::ai_fix_card_ram(), "ai.readiness"),
            None => unknown(title, msg::ai_fix_card_untold(&row.name), Some("ai.engines")),
        })
    }
}

fn memory(f: &Facts) -> Vec<Step> {
    let mut steps = vec![];
    if let Some(g) = f.card() {
        let title = Key::ai_fix_apps_title;
        steps.push(match g.free.filter(|_| !g.asleep) {
            // The model that is open now also takes memory, and it isn't a problem.
            Some(free) => {
                let used = (g.total - free - f.live.vram.unwrap_or(0.0).max(f.mine)).max(0.0);
                let (used_text, total) = (size(used), size(g.total));
                if used > g.total * 0.15 {
                    bad(title, msg::ai_fix_apps_bad(used_text, total), "ai.engines")
                } else {
                    ok(title, msg::ai_fix_apps_ok(used_text, total))
                }
            }
            None => unknown(title, msg::ai_fix_apps_unknown(), None),
        });
    }
    let title = Key::ai_fix_size_title;
    let s = f.setup();
    let Some(m) = &f.model else {
        steps.push(f.no_model(title));
        return steps;
    };
    let (model, bytes) = (&m.info.model, m.info.bytes as f64);
    if f.is_on() {
        steps.push(ok(title, msg::ai_fix_size_open(&m.name)));
    } else {
        let need = size(model.need(bytes, &s).card as f64);
        let plan = f.plan(m);
        steps.push(match f.h.room_now.map(|r| size(r.bytes)) {
            Some(card) => match plan.fit {
                Fit::Gpu => ok(title, msg::ai_fix_size_ok(&m.name, need, card)),
                Fit::Split | Fit::Ram => ok(title, msg::ai_fix_size_split(&m.name, need, card)),
                Fit::No => bad(title, msg::ai_fix_size_bad(&m.name, need, card), "ai.readiness"),
            },
            None => {
                let (need, free) = (size(plan.ram as f64), size(f.h.ram_room_now().bytes));
                match plan.fit {
                    Fit::No => bad(title, msg::ai_fix_size_ram_bad(&m.name, need, free), "ai.readiness"),
                    _ => ok(title, msg::ai_fix_size_ram_ok(&m.name, need, free)),
                }
            }
        });
        let title = Key::ai_fix_layers_title;
        steps.push(match f.options.gpu_layers {
            Some(n) if n > plan.on_gpu => bad(title, msg::ai_fix_layers_bad(n, plan.on_gpu), f.options_tab()),
            Some(n) => ok(title, msg::ai_fix_layers_fixed(n)),
            None => {
                let name = f.theirs.as_ref().map_or_else(|| Text::plain("alkaline"), |e| e.row.name.clone());
                ok(title, msg::ai_fix_layers_auto(name))
            }
        });
    }
    let cache = model.cache(&s);
    let tokens = fmt::num(s.context as f64, 0);
    let title = Key::ai_fix_context_title;
    let eighth = model.cache(&Setup { cache: Cache::Q8, ..s });
    steps.push(if cache < 1.5e9 {
        ok(title, msg::ai_fix_context_ok(tokens, size(cache)))
    } else if s.cache == Cache::F16 {
        bad(title, msg::ai_fix_context_bad(tokens, size(cache), size(eighth)), "ai.engines")
    } else {
        bad(title, msg::ai_fix_context_long(tokens, size(cache)), "ai.engines")
    });
    let title = Key::ai_fix_flash_title;
    steps.push(if f.options.flash {
        ok(title, msg::ai_fix_flash_ok())
    } else {
        let more = model.work(&s) - model.work(&Setup { flash: true, ..s });
        bad(title, msg::ai_fix_flash_bad(size(more)), "ai.engines")
    });
    steps
}

fn slow(f: &Facts) -> Vec<Step> {
    let title = Key::ai_fix_card_title;
    let mut steps = vec![];
    let card = f.card();
    match (&f.launch, card) {
        (_, None) => steps.push(bad(title, msg::ai_fix_card_none(), "ai.guides")),
        _ if f.theirs.is_some() => steps.extend(f.on_card()),
        (Some(l), Some(_)) if f.is_on() => steps.push(if l.backend == Backend::Cpu {
            bad(title, msg::ai_fix_card_cpu(f.best.label()), "settings.components")
        } else if l.gpu_layers == 0 {
            bad(title, msg::ai_fix_card_idle(), "ai.engines")
        } else if l.gpu_layers < l.layers || l.cpu_moe > 0 {
            bad(title, msg::ai_fix_card_split(l.gpu_layers, l.layers), "ai.readiness")
        } else {
            ok(title, msg::ai_fix_card_ok())
        }),
        _ => steps.push(unknown(title, msg::ai_fix_server_off(), Some("ai.engines"))),
    }
    // The memory of the other programs isn't watched from the beginning.
    if card.is_some() && f.theirs.is_none() {
        let title = Key::ai_fix_spill_title;
        steps.push(match f.spill {
            _ if !f.is_on() => unknown(title, msg::ai_fix_server_off(), Some("ai.engines")),
            Some(b) => bad(title, msg::ai_fix_spill_bad(size(b)), "ai.optimize"),
            None => ok(title, msg::ai_fix_spill_ok()),
        });
    }
    let fast = f.h.cpu.best;
    // On automatic, alkaline uses the fast cores, and nobody knows how many the other programs use.
    let own = f.theirs.is_none().then_some(fast);
    if let Some(used) = f.launch.as_ref().map(|l| l.threads).or(f.options.threads).or(own) {
        let title = Key::ai_fix_threads_title;
        steps.push(if used > fast {
            let tab = if f.theirs.is_some() { "ai.playground" } else { "ai.optimize" };
            bad(title, msg::ai_fix_threads_bad(used, fast), tab)
        } else {
            ok(title, msg::ai_fix_threads_ok(used, fast))
        });
    }
    if let (true, Some(battery)) = (f.h.portable, f.on_battery) {
        let title = Key::ai_fix_power_title;
        let step = if battery {
            Step { tab: None, ..bad(title, msg::ai_fix_power_bad(), "") }
        } else {
            ok(title, msg::ai_fix_power_ok())
        };
        steps.push(step);
    }
    if card.is_some() {
        let title = Key::ai_fix_limits_title;
        // Every card at full load stays at its power limit: only heat and the regulator are a problem.
        let hot = f.limits.iter().find(|l| matches!(l, Limit::Thermal | Limit::Vrm | Limit::Reliability));
        steps.push(match hot {
            Some(l) => bad(title, msg::ai_fix_limits_bad(l.name()), "hw.throttling"),
            None => ok(title, msg::ai_fix_limits_ok()),
        });
    }
    if let (Some(m), Some(l), Some(speed)) = (&f.model, &f.launch, f.live.speed) {
        let s = Setup { context: l.context, cache: l.cache, flash: l.flash, ..Default::default() };
        let plan = llm::plan(&m.info.model, m.info.bytes as f64, &s, f.h.room, f.h.ram_room());
        if let Some((low, high)) = plan.tokens {
            let title = Key::ai_fix_speed_title;
            let (now, low_text, high_text) = (fmt::num(speed, 1), fmt::num(low, 0), fmt::num(high, 0));
            steps.push(if speed < low * 0.6 {
                bad(title, msg::ai_fix_speed_bad(now, low_text, high_text), "ai.bench")
            } else {
                ok(title, msg::ai_fix_speed_ok(now, low_text, high_text))
            });
        }
    }
    steps
}

fn garbled(f: &Facts) -> Vec<Step> {
    let title = Key::ai_fix_template_title;
    let mut steps = vec![];
    if let Some(m) = &f.model {
        // Ollama keeps the rules apart, in the recipe of the model.
        if f.theirs.is_none() {
            steps.push(match m.info.chat_template {
                Some(_) => ok(title, msg::ai_fix_template_ok()),
                None => bad(title, msg::ai_fix_template_bad(), "ai.models"),
            });
        }
        let title = Key::ai_fix_base_title;
        steps.push(if is_base(&m.name) {
            bad(title, msg::ai_fix_base_bad(), "ai.guides")
        } else {
            ok(title, msg::ai_fix_base_ok())
        });
        let title = Key::ai_fix_bits_title;
        let bits = fmt::num(m.info.bits, 1);
        steps.push(if m.info.bits < 3.0 {
            bad(title, msg::ai_fix_bits_bad(bits), "ai.readiness")
        } else {
            ok(title, msg::ai_fix_bits_ok(bits))
        });
        steps.push(whole(m));
    } else {
        steps.push(f.no_model(title));
    }
    let s = &f.sampling;
    let title = Key::ai_fix_sampling_title;
    let wild = s.temperature > 1.2 || s.repeat_penalty > 1.25 || (s.min_p <= 0.0 && s.top_p >= 1.0 && s.top_k == 0);
    let (temperature, penalty) = (fmt::num(s.temperature, 2), fmt::num(s.repeat_penalty, 2));
    steps.push(if wild {
        bad(title, msg::ai_fix_sampling_bad(temperature, penalty), "ai.playground")
    } else {
        ok(title, msg::ai_fix_sampling_ok(temperature, penalty))
    });
    if let Some(l) = f.launch.as_ref().filter(|l| f.is_on() && l.context > 0) {
        let title = Key::ai_fix_full_title;
        let part = f.live.used as f64 / l.context as f64 * 100.0;
        steps.push(if part > 90.0 {
            bad(title, msg::ai_fix_full_bad(fmt::num(part, 0)), "ai.engines")
        } else {
            ok(title, msg::ai_fix_full_ok(fmt::num(part, 0)))
        });
    }
    steps
}

/// Base models only continue a text. The name is the only clue that the files give.
fn is_base(name: &str) -> bool {
    let words: Vec<String> = name.to_lowercase().split(|c: char| !c.is_alphanumeric()).map(String::from).collect();
    let has = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    has(&["base", "pretrained", "pt"]) && !has(&["instruct", "it", "chat"])
}

fn whole(m: &Loaded) -> Step {
    let title = Key::ai_fix_file_title;
    match m.integrity {
        Integrity::Truncated { missing } => bad(title, msg::ai_fix_file_cut(size(missing as f64)), "ai.models"),
        Integrity::Scrambled => bad(title, msg::ai_fix_file_bad(), "ai.models"),
        _ => ok(title, msg::ai_fix_file_ok()),
    }
}

/// Time until the model answers when its file still has to come from the drive.
fn first_load(f: &Facts, m: &Loaded) -> Step {
    let title = Key::ai_fix_drive_title;
    let Some(d) = &m.drive else { return unknown(title, msg::ai_fix_drive_where(), None) };
    let bytes = m.info.bytes as f64;
    let slow = d.seconds(bytes).is_some_and(|s| s > 60.0);
    match calc::opening(bytes, d, f.plan(m).fit == Fit::Gpu, f.pace).0.map(|s| s.ceil() as u64) {
        Some(seconds) if slow => bad(title, msg::ai_fix_drive_bad(&d.letter, seconds), "ai.models"),
        Some(seconds) => ok(title, msg::ai_fix_drive_ok(&d.letter, seconds)),
        None if d.media == "hdd" => bad(title, msg::ai_fix_drive_hdd(&d.letter), "ai.models"),
        None => unknown(title, msg::ai_fix_drive_unknown(&d.letter), Some("ai.readiness")),
    }
}

fn stuck(f: &Facts) -> Vec<Step> {
    let mut steps = vec![];
    if let Some(e) = &f.error {
        steps.push(bad(Key::ai_fix_error_title, e.clone(), "ai.engines"));
    }
    steps.push(f.engine());
    match &f.model {
        Some(m) => {
            steps.push(whole(m));
            steps.push(first_load(f, m));
            if !f.is_on() {
                let title = Key::ai_fix_ram_title;
                let plan = f.plan(m);
                let (need, free) = (size(plan.ram as f64), size(f.h.ram.free));
                steps.push(if plan.fit == Fit::No {
                    bad(title, msg::ai_fix_ram_bad(need, free), "ai.readiness")
                } else if plan.fit == Fit::Gpu {
                    ok(title, msg::ai_fix_ram_none(free))
                } else {
                    ok(title, msg::ai_fix_ram_ok(need, free))
                });
            }
        }
        None => steps.push(f.no_model(Key::ai_fix_file_title)),
    }
    if f.theirs.is_some() {
        return steps;
    }
    let title = Key::ai_fix_port_title;
    let port = f.launch.as_ref().map_or(f.options.port, |l| l.port);
    steps.push(if f.port_busy {
        bad(title, msg::ai_fix_port_bad(port), "ai.engines")
    } else {
        ok(title, msg::ai_fix_port_ok(port))
    });
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::llm::GB;
    use crate::core::paths::temp_dir;
    use crate::i18n::{with, Lang, TempUnit};
    use crate::modules::ai::engine::sample;
    use crate::modules::ai::gguf;
    use std::sync::LazyLock;

    const RAM: Room = Room { bytes: 12.0 * GB, gbps: 41.0 };

    fn names(task: Task, priority: Priority, vram: f64, ram: Room) -> (Vec<&'static str>, bool) {
        let gpu = (vram > 0.0).then_some(Room { bytes: vram * GB, gbps: 336.0 });
        let (list, slow) = choose(&Wish { task, priority }, gpu, ram);
        assert!(!list.is_empty() && list.len() <= 3);
        assert!(list.iter().all(|(e, c)| e.is(task) && c.plan.fit != Fit::No));
        (list.iter().map(|x| x.0.id).collect(), slow)
    }

    #[test]
    fn quality_gives_up_speed_and_speed_gives_up_quality() {
        for task in [Task::Chat, Task::Code, Task::Reasoning, Task::Vision, Task::Translation] {
            let best = |p| {
                let gpu = Some(Room { bytes: 11.5 * GB, gbps: 500.0 });
                let (list, slow) = choose(&Wish { task, priority: p }, gpu, Room { bytes: 28.0 * GB, gbps: 60.0 });
                (list[0].0.rank, middle(&list[0].1.plan), slow)
            };
            let (speed, balance, quality) = (best(Priority::Speed), best(Priority::Balance), best(Priority::Quality));
            assert!(quality.0 >= balance.0, "{task:?}: {quality:?} {balance:?}");
            assert!(speed.2 || speed.1 >= 40.0, "{task:?}: {speed:?}");
            assert!(balance.2 || balance.1 >= 15.0, "{task:?}: {balance:?}");
        }
    }

    #[test]
    fn always_has_an_answer_and_admits_when_it_is_slow() {
        // Without a card and with slow RAM, nothing for code reaches 40 tokens per second.
        let (list, slow) = names(Task::Code, Priority::Speed, 0.0, Room { gbps: 15.0, ..RAM });
        assert!(slow, "{list:?}");
        // A model for code doesn't fit in 1 GB, and the answer says how much it takes.
        let tiny = Room { bytes: 1.0 * GB, gbps: 15.0 };
        assert!(choose(&Wish { task: Task::Code, priority: Priority::Speed }, None, tiny).0.is_empty());
        assert!(smallest(Task::Code).unwrap() > 1_000_000_000);
        let (_, slow) = names(Task::Chat, Priority::Speed, 5.9, RAM);
        assert!(!slow);
    }

    #[test]
    fn the_command_downloads_the_right_file() {
        let e = catalog::find("qwen3.5-4b").unwrap();
        let p = llm::plan(&e.model, 2.8e9, &Setup::default(), Some(Room { bytes: 6.0 * GB, gbps: 336.0 }), RAM);
        let c = command(e, "Q4_K_M", &p, 8);
        assert!(c.starts_with(&format!("llama-server -hf {}:Q4_K_M -c 8192 -ngl {} ", e.repo, p.on_gpu)), "{c}");
        assert!(c.ends_with("-t 8 -fa on"));
    }

    /// Read only once: the tests run at the same time.
    static INFO: LazyLock<Info> = LazyLock::new(|| {
        let file = temp_dir("ai-guides").join("model.gguf");
        std::fs::write(&file, gguf::sample::small()).unwrap();
        gguf::info(&gguf::open_all(&file).unwrap()).unwrap()
    });

    fn model() -> Loaded {
        let mut info = INFO.clone();
        (info.model, info.bytes, info.bits) = (llm::typical(8.0), 4_900_000_000, 4.9);
        info.chat_template = Some(100);
        Loaded { name: "Model-8B-Instruct-Q4_K_M".into(), info: Arc::new(info), integrity: Integrity::Ok, drive: None }
    }

    fn calm() -> Facts {
        Facts {
            theirs: None,
            h: hardware::sample::laptop(),
            phase: Phase::Off,
            error: None,
            launch: None,
            live: Default::default(),
            spill: None,
            options: Default::default(),
            sampling: Default::default(),
            model: Some(model()),
            builds: vec![(Backend::Cuda13, "b13368".into())],
            best: Backend::Cuda13,
            pace: Default::default(),
            port_busy: false,
            mine: 0.0,
            on_battery: Some(false),
            limits: vec![],
        }
    }

    /// Ollama as the active engine, with this much of a model of 6 GB on the card, or with nothing in the memory.
    fn ollama(on_card: Option<f64>) -> Facts {
        let name = "llama3.1:8b".to_string();
        let open = on_card.map(|v| ports::Loaded {
            name: name.clone(),
            copy: None,
            size: Some(6.0 * GB),
            vram: Some(v * 6.0 * GB),
            context: Some(8192),
        });
        let row = engines::Row {
            state: engines::State::On,
            address: Some("127.0.0.1:11434".into()),
            model: Some(name.clone()),
            ..engines::Row::blank(engines::Id::Ollama)
        };
        Facts { theirs: Some(Theirs { row, open }), builds: vec![], model: Some(Loaded { name, ..model() }), ..calm() }
    }

    fn all(f: &Facts) -> Vec<Step> {
        [memory, slow, garbled, stuck].iter().flat_map(|steps| steps(f)).collect()
    }

    #[test]
    fn whoever_uses_ollama_is_not_asked_for_llama_cpp() {
        let off = |mut f: Facts| {
            let row = &mut f.theirs.as_mut().unwrap().row;
            (row.state, row.help) = (engines::State::Off, Some(msg::ai_turn_on_ollama()));
            f
        };
        let unknown = Facts { model: None, ..ollama(None) };
        for f in [ollama(Some(1.0)), ollama(Some(0.5)), ollama(Some(0.0)), ollama(None), off(ollama(None)), unknown] {
            for s in all(&f) {
                let says = |l| with(l, TempUnit::C, || format!("{}: {}", s.title, s.text));
                for t in [says(Lang::En), says(Lang::PtBr)] {
                    assert!(!t.contains("llama.cpp") && !t.contains("llama-server"), "{t}");
                }
                assert_ne!(s.tab, Some("settings.components"), "{s:?}");
            }
        }
    }

    #[test]
    fn an_ollama_that_keeps_its_files_elsewhere_is_told_as_it_is() {
        // In WSL, in Docker or in another PC, the model answers and its file isn't in this Windows.
        let mut f = Facts { model: None, ..ollama(Some(1.0)) };
        f.theirs.as_mut().unwrap().row.models = vec![ports::Model { name: "llama3.1:8b".into(), ..Default::default() }];
        assert!(read(&memory(&f), Key::ai_fix_size_title)[0].contains("WSL"), "{:?}", memory(&f));
    }

    #[test]
    fn finds_what_slows_ollama_down() {
        let card = |f: &Facts| state(&slow(f), Key::ai_fix_card_title);
        assert_eq!(card(&ollama(Some(1.0))), State::Ok);
        assert_eq!((card(&ollama(Some(0.6))), card(&ollama(Some(0.0)))), (State::Bad, State::Bad));
        assert_eq!(card(&ollama(None)), State::Unknown);
        // Its threads only count when the person chose them.
        let mut f = ollama(Some(1.0));
        assert!(slow(&f).iter().all(|s| s.title != Key::ai_fix_threads_title));
        f.options.threads = Some(64);
        assert_eq!(state(&slow(&f), Key::ai_fix_threads_title), State::Bad);
    }

    #[test]
    fn an_engine_that_is_off_is_what_is_stuck() {
        let mut f = ollama(None);
        assert_eq!(state(&stuck(&f), Key::ai_fix_engine_title), State::Ok);
        let row = &mut f.theirs.as_mut().unwrap().row;
        (row.state, row.help) = (engines::State::Off, Some(msg::ai_turn_on_ollama()));
        let s = stuck(&f);
        assert_eq!(state(&s, Key::ai_fix_engine_title), State::Bad);
        assert!(read(&s, Key::ai_fix_engine_title)[0].contains("Open Ollama"), "{s:?}");
    }

    #[test]
    fn knows_how_ollama_opens_a_model() {
        let e = ollama(None).theirs.unwrap();
        let s = Sampling::default();
        let nothing = |_: &str| None;
        let o = e.options(&s, 6.0 * GB, nothing);
        assert_eq!((o.context, o.cache, o.flash, o.threads), (4096, Cache::F16, true, None));
        assert_eq!(
            (e.options(&s, 25.0 * GB, nothing).context, e.options(&s, 60.0 * GB, nothing).context),
            (32_768, 262_144)
        );
        let set = |name: &str| match name {
            "OLLAMA_CONTEXT_LENGTH" => Some("16384".to_string()),
            "OLLAMA_KV_CACHE_TYPE" => Some("q8_0".to_string()),
            _ => Some("0".to_string()),
        };
        let o = e.options(&s, 6.0 * GB, set);
        assert_eq!((o.context, o.cache, o.flash), (16_384, Cache::Q8, false));
        // What the person chose in the Playground wins, and what is open now wins over everything.
        let chosen = Sampling { context: Some(2048), gpu_layers: Some(10), ..s };
        let o = e.options(&chosen, 6.0 * GB, set);
        assert_eq!((o.context, o.gpu_layers), (2048, Some(10)));
        assert_eq!(ollama(Some(1.0)).theirs.unwrap().options(&chosen, 6.0 * GB, set).context, 8192);
    }

    #[test]
    fn a_pc_without_any_engine_hears_about_all_the_free_ones() {
        let f = Facts { builds: vec![], ..calm() };
        let s = stuck(&f);
        assert_eq!(state(&s, Key::ai_fix_engine_title), State::Bad);
        assert!(
            read(&s, Key::ai_fix_engine_title).iter().all(|t| t.contains("Ollama") && t.contains("LM Studio")),
            "{s:?}"
        );
    }

    fn state(steps: &[Step], title: Key) -> State {
        steps.iter().find(|s| s.title == title).unwrap_or_else(|| panic!("without {title}")).state
    }

    #[test]
    fn finds_what_fills_the_memory() {
        let mut f = calm();
        assert_eq!(state(&memory(&f), Key::ai_fix_flash_title), State::Ok);
        f.h.gpus[0].free = Some(3.0 * GB);
        f.options = Options { context: 131_072, flash: false, gpu_layers: Some(99), ..Default::default() };
        let s = memory(&f);
        for title in
            [Key::ai_fix_apps_title, Key::ai_fix_layers_title, Key::ai_fix_context_title, Key::ai_fix_flash_title]
        {
            assert_eq!(state(&s, title), State::Bad, "{title}");
        }
        f.model = None;
        assert_eq!(state(&memory(&f), Key::ai_fix_size_title), State::Unknown);
    }

    /// What each step says, in the two languages.
    fn read(steps: &[Step], title: Key) -> [String; 2] {
        let text = &steps.iter().find(|s| s.title == title).unwrap().text;
        [Lang::En, Lang::PtBr].map(|l| with(l, TempUnit::C, || text.to_string()))
    }

    #[test]
    fn the_numbers_read_well() {
        let f = calm();
        let [en, pt] = read(&memory(&f), Key::ai_fix_context_title);
        assert!(en.contains("8,192 tokens") && pt.contains("8.192 tokens"), "{en} {pt}");
        // The model stays whole on the card and its drive wasn't recognized.
        let s = stuck(&f);
        assert!(read(&s, Key::ai_fix_ram_title).iter().all(|t| !t.contains("0 B")), "{s:?}");
        assert!(read(&s, Key::ai_fix_drive_title).iter().all(|t| !t.contains('?')), "{s:?}");
    }

    /// Without a card with its own memory, everything runs from the RAM: there's no card to blame.
    #[test]
    fn a_pc_without_a_card_reads_about_its_ram() {
        let mut f = calm();
        f.h.gpus.clear();
        (f.h.room, f.h.room_now) = (None, None);
        for t in read(&memory(&f), Key::ai_fix_size_title) {
            assert!(t.contains("RAM") && !t.contains("0 B") && !t.contains("card") && !t.contains("placa"), "{t}");
        }
        f.model.as_mut().unwrap().info = {
            let mut i = INFO.clone();
            (i.model, i.bytes) = (llm::typical(400.0), 240_000_000_000);
            Arc::new(i)
        };
        let s = memory(&f);
        assert_eq!(state(&s, Key::ai_fix_size_title), State::Bad);
        assert!(read(&s, Key::ai_fix_size_title).iter().all(|t| !t.contains("0 B")), "{s:?}");
    }

    /// The drive is only a part of the wait: the engine starts and takes the model to the card.
    #[test]
    fn the_first_load_is_not_only_the_drive() {
        let mut f = calm();
        let speed = |mb: f64| Some(hardware::Speed { value: mb, source: hardware::Source::Measured });
        let mut with = |mb: f64| {
            let drive = f.h.drive.clone().map(|d| Drive { speed: speed(mb), ..d });
            f.model.as_mut().unwrap().drive = drive;
            let s = stuck(&f);
            (state(&s, Key::ai_fix_drive_title), read(&s, Key::ai_fix_drive_title))
        };
        // 4.9 GB with a part in the RAM: 2.7 s to read, and more than twice that until it answers.
        let (state, [en, pt]) = with(1800.0);
        assert_eq!(state, State::Ok);
        assert!(en.contains("about 9 seconds") && pt.contains("cerca de 9 segundos"), "{en} {pt}");
        assert!(!en.contains("next") && !pt.contains("próximas"), "only when the RAM can keep the file: {en} {pt}");
        // On a hard drive, the drive is what takes long.
        assert_eq!(with(70.0).0, State::Bad);
    }

    #[test]
    fn finds_what_slows_the_server_down() {
        let mut f = calm();
        // Nothing about the server can be said while it's off.
        assert_eq!(state(&slow(&f), Key::ai_fix_card_title), State::Unknown);
        let l = sample::launch();
        f.phase = Phase::Ready;
        f.launch = Some(Launch { gpu_layers: l.layers, threads: 8, ..l.clone() });
        assert!(slow(&f).iter().all(|s| s.state == State::Ok), "{:?}", slow(&f));
        f.launch = Some(Launch { backend: Backend::Cpu, gpu_layers: 0, threads: 16, ..l });
        (f.spill, f.on_battery, f.limits) = (Some(2.0 * GB), Some(true), vec![Limit::Power, Limit::Thermal]);
        let s = slow(&f);
        assert!(s.iter().all(|s| s.state == State::Bad), "{s:?}");
        // The power limit alone is normal at full load.
        f.limits = vec![Limit::Power];
        assert_eq!(state(&slow(&f), Key::ai_fix_limits_title), State::Ok);
        f.h.gpus.clear();
        assert_eq!(state(&slow(&f), Key::ai_fix_card_title), State::Bad);
    }

    #[test]
    fn finds_why_the_answers_make_no_sense() {
        let mut f = calm();
        assert!(garbled(&f).iter().all(|s| s.state == State::Ok));
        let m = f.model.as_mut().unwrap();
        let mut info = (*m.info).clone();
        (info.chat_template, info.bits) = (None, 2.2);
        (m.info, m.name, m.integrity) = (Arc::new(info), "Model-8B-Base".into(), Integrity::Scrambled);
        f.sampling.temperature = 1.8;
        assert!(garbled(&f).iter().all(|s| s.state == State::Bad), "{:?}", garbled(&f));
        assert!(is_base("gemma-4-12b-pt") && !is_base("gemma-4-12b-it") && !is_base("Database-8B-Instruct"));
    }

    #[test]
    fn finds_why_it_never_finishes_loading() {
        let mut f = calm();
        let s = stuck(&f);
        assert_eq!((state(&s, Key::ai_fix_engine_title), state(&s, Key::ai_fix_port_title)), (State::Ok, State::Ok));
        let m = f.model.as_mut().unwrap();
        m.integrity = Integrity::Truncated { missing: 1 << 30 };
        m.drive = Some(Drive { letter: "D:".into(), model: "X".into(), bus: "SATA".into(), media: "hdd", speed: None });
        (f.builds, f.port_busy, f.error) = (vec![], true, Some(msg::ai_fail_memory()));
        f.h.ram.free = 0.5 * GB;
        f.h.room_now = None;
        assert!(stuck(&f).iter().all(|s| s.state == State::Bad), "{:?}", stuck(&f));
    }
}
