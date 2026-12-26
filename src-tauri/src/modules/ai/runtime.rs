//! The program that runs the language models for alkaline: the one that the person chose, or the best that this PC already
//! has. Every screen that asks something of a model goes through here, so nobody has to install one more engine.

use super::ports::{self, Endpoint, Kind, Loaded, Model};
use super::programs::{self, Program};
use super::{server, settings, talk};
use crate::core::config::{AiConfig, AiProgram};
use crate::core::local::{self, Key as Password, Place};
use crate::core::{apps, elevation, ip, secret, win, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Id {
    Ollama,
    Lmstudio,
    Koboldcpp,
    Jan,
    Gpt4all,
    Vllm,
    Textgen,
    Lemonade,
    /// Any other server that speaks like OpenAI's, at the address that the person typed.
    Custom,
    /// The llama-server that alkaline opens and closes.
    Llama,
}

/// In the order of the automatic choice. llama.cpp comes last: whoever has another program doesn't need it.
pub const ALL: [Id; 10] = [
    Id::Ollama,
    Id::Lmstudio,
    Id::Koboldcpp,
    Id::Jan,
    Id::Gpt4all,
    Id::Vllm,
    Id::Textgen,
    Id::Lemonade,
    Id::Custom,
    Id::Llama,
];

impl Id {
    /// Its name in the settings.
    pub fn key(self) -> &'static str {
        match self {
            Id::Ollama => "ollama",
            Id::Lmstudio => "lmstudio",
            Id::Koboldcpp => "koboldcpp",
            Id::Jan => "jan",
            Id::Gpt4all => "gpt4all",
            Id::Vllm => "vllm",
            Id::Textgen => "textgen",
            Id::Lemonade => "lemonade",
            Id::Custom => "custom",
            Id::Llama => "llama",
        }
    }

    pub fn of(key: &str) -> Option<Self> {
        ALL.into_iter().find(|id| id.key() == key)
    }

    pub fn name(self) -> Text {
        match self {
            Id::Ollama => Text::plain("Ollama"),
            Id::Lmstudio => Text::plain("LM Studio"),
            Id::Koboldcpp => Text::plain("KoboldCpp"),
            Id::Jan => Text::plain("Jan"),
            Id::Gpt4all => Text::plain("GPT4All"),
            Id::Vllm => Text::plain("vLLM"),
            Id::Textgen => Text::plain("TextGen"),
            Id::Lemonade => Text::plain("Lemonade"),
            Id::Custom => msg::ai_kind_openai(),
            Id::Llama => Text::plain("llama.cpp"),
        }
    }

    /// The port that it uses when nobody changes it. `None` = there's no usual one.
    fn port(self) -> Option<u16> {
        Some(match self {
            Id::Ollama => 11434,
            Id::Lmstudio => 1234,
            Id::Koboldcpp => 5001,
            Id::Jan => 1337,
            Id::Gpt4all => 4891,
            Id::Vllm => 8000,
            Id::Textgen => 5000,
            Id::Lemonade => 13305,
            Id::Llama => settings::PORT,
            Id::Custom => return None,
        })
    }

    /// How to talk to it. `None` = it depends on who answers at the address.
    fn kind(self) -> Option<Kind> {
        Some(match self {
            Id::Ollama => Kind::Ollama,
            Id::Lmstudio => Kind::Lmstudio,
            Id::Koboldcpp => Kind::Koboldcpp,
            // Its server doesn't say its name.
            Id::Jan => Kind::Openai,
            Id::Gpt4all => Kind::Gpt4all,
            Id::Vllm => Kind::Vllm,
            Id::Textgen => Kind::Textgen,
            Id::Lemonade => Kind::Lemonade,
            Id::Llama => Kind::Llama,
            Id::Custom => return None,
        })
    }

    /// Its entry in the list of programs of this PC.
    pub fn program(self) -> Option<programs::Id> {
        Some(match self {
            Id::Ollama => programs::Id::Ollama,
            Id::Lmstudio => programs::Id::Lmstudio,
            Id::Koboldcpp => programs::Id::Koboldcpp,
            Id::Jan => programs::Id::Jan,
            Id::Gpt4all => programs::Id::Gpt4all,
            Id::Textgen => programs::Id::Textgen,
            Id::Lemonade => programs::Id::Lemonade,
            Id::Llama => programs::Id::Llama,
            Id::Vllm | Id::Custom => return None,
        })
    }

    /// What the person does when opening the program isn't enough.
    fn turn_on(self) -> Text {
        match self {
            Id::Ollama => msg::ai_turn_on_ollama(),
            Id::Lmstudio => msg::ai_turn_on_lmstudio(),
            Id::Koboldcpp => msg::ai_turn_on_koboldcpp(),
            Id::Jan => msg::ai_turn_on_jan(),
            Id::Gpt4all => msg::ai_turn_on_gpt4all(),
            Id::Textgen => msg::ai_turn_on_textgen(),
            Id::Vllm | Id::Lemonade | Id::Custom | Id::Llama => msg::ai_turn_on_other(self.name()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Off,
    On,
    /// It answers, but asks for a key.
    Locked,
    /// Something else answers at its address.
    Stranger,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: Id,
    pub name: Text,
    pub state: State,
    /// alkaline found it on this PC, or the person typed where it is.
    pub installed: bool,
    /// It's open, even if its server is off.
    pub running: bool,
    /// Where it answers now, and the usual place. `null` = nobody knows yet.
    pub address: Option<String>,
    pub usual: Option<String>,
    /// The person typed this address.
    pub typed: bool,
    /// Another PC of the network.
    pub remote: bool,
    /// Address for the programs that speak like OpenAI's.
    pub url: Option<String>,
    pub version: Option<String>,
    pub models: Vec<Model>,
    pub loaded: Vec<Loaded>,
    /// The one of the next question: the last one that was used, or the one that is open.
    pub model: Option<String>,
    pub has_key: bool,
    /// alkaline can open it, and can take a model out of the memory.
    pub starts: bool,
    pub frees: bool,
    /// What is missing for it to answer. `null` = nothing.
    pub help: Option<Text>,
    pub page: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    /// `null` = automatic.
    pub chosen: Option<Id>,
    /// The one in use. `null` = this PC has none.
    pub active: Option<Id>,
    pub rows: Vec<Row>,
}

// ---------------------------------------------------------------- where each one is

/// How long a place that was found is trusted before looking again.
const RECENT: Duration = Duration::from_secs(20);

/// A port, and who answers there.
type Spot = (u16, Kind);
/// Ports found for the programs that weren't in their usual one. `None` = nobody answered.
static FOUND: Mutex<Vec<(Id, Instant, Option<Spot>)>> = Mutex::new(vec![]);
/// Who answers at the address of the person.
static WHO: Mutex<Vec<(String, Kind)>> = Mutex::new(vec![]);
/// The last automatic choice.
static LAST: Mutex<Option<Id>> = Mutex::new(None);

fn conf(ai: &AiConfig, id: Id) -> AiProgram {
    ai.programs.get(id.key()).cloned().unwrap_or_default()
}

fn password(c: &AiProgram) -> Option<Password> {
    Password::new(&secret::reveal(&c.key)?)
}

/// Looks for the port once in a while, and remembers it.
fn found(id: Id, look: impl FnOnce() -> Option<Spot>) -> Option<Spot> {
    if let Some(f) = FOUND.lock().iter().find(|f| f.0 == id && f.1.elapsed() < RECENT) {
        return f.2;
    }
    let at = look();
    let mut all = FOUND.lock();
    all.retain(|f| f.0 != id);
    all.push((id, Instant::now(), at));
    at
}

/// What is known about this PC, read once for all the rows.
struct Here {
    ai: AiConfig,
    programs: Vec<Program>,
    open: Vec<ip::Listener>,
    /// Ports where alkaline itself answers.
    ours: Vec<u16>,
    /// Ports worth a look for a server that nobody named.
    others: Vec<u16>,
    has_gpu: bool,
}

impl Here {
    fn new(ctx: &Ctx) -> Self {
        let s = settings::read(ctx);
        Self {
            ai: ctx.config().ai.clone(),
            programs: programs::recent(ctx),
            open: ip::listeners(),
            ours: vec![s.server.port, s.share.port],
            others: ports::all(ctx),
            has_gpu: super::has_gpu(ctx),
        }
    }

    fn listens(&self, port: u16) -> bool {
        self.open.iter().any(|l| l.port == port)
    }

    fn program(&self, id: Id) -> Option<&Program> {
        self.programs.iter().find(|p| Some(p.id) == id.program())
    }

    /// Where the program answers: the address of the person, the usual port, or the port where it was found.
    fn place(&self, id: Id) -> Option<Place> {
        let c = conf(&self.ai, id);
        let key = password(&c);
        if !c.address.is_empty() {
            return Place::parse(&c.address, id.port().unwrap_or(80)).ok().map(|p| Place { key, ..p });
        }
        let Some(usual) = id.port() else {
            return self.nameless().map(|(port, _)| Place { key, ..port.into() });
        };
        // Its settings may have another port. Its process tells which.
        let port = if self.listens(usual) { None } else { self.elsewhere(id) };
        Some(Place { key, ..port.unwrap_or(usual).into() })
    }

    fn elsewhere(&self, id: Id) -> Option<u16> {
        let (kind, p) = (id.kind()?, self.program(id).filter(|p| p.running && !p.ports.is_empty())?);
        let look = || p.ports.iter().map(|x| x.port).find(|x| ports::read(&(*x).into(), kind).is_some());
        found(id, || look().map(|port| (port, kind))).map(|f| f.0)
    }

    /// A server that runs models and that isn't any of the others, such as a llama-server that the person opened.
    fn nameless(&self) -> Option<Spot> {
        let usual = |port: u16| ALL.iter().any(|id| id.port() == Some(port) && *id != Id::Vllm);
        let named = |port: u16| self.programs.iter().any(|p| p.id != programs::Id::Llama && p.has(port));
        let free = |port: &&u16| self.listens(**port) && !self.ours.contains(port) && !usual(**port) && !named(**port);
        found(Id::Custom, || {
            self.others.iter().filter(free).find_map(|port| {
                let e = ports::identify(&(*port).into());
                (e.chats && e.kind != Kind::Vllm).then_some((*port, e.kind))
            })
        })
    }
}

/// Who answers at the address of the person. It's only asked the first time.
fn who(at: &Place) -> Option<Kind> {
    let url = at.url();
    if let Some(w) = WHO.lock().iter().find(|w| w.0 == url) {
        return Some(w.1);
    }
    let kind = ports::identify(at).kind;
    (kind != Kind::Other).then(|| {
        let mut all = WHO.lock();
        all.retain(|w| w.0 != url);
        all.push((url, kind));
        kind
    })
}

fn kind_of(id: Id, at: &Place) -> Option<Kind> {
    id.kind().or_else(|| who(at))
}

// ---------------------------------------------------------------- state

/// What answers at a place, when it should be this program.
fn look(id: Id, at: &Place) -> Result<Endpoint, State> {
    let e = kind_of(id, at).and_then(|kind| ports::read(at, kind)).filter(|e| e.chats);
    e.ok_or_else(|| match local::get(at, &at.page("/models"), Duration::from_secs(2)) {
        Ok((401 | 403, _)) => State::Locked,
        Ok(_) => State::Stranger,
        Err(_) => State::Off,
    })
}

/// The last model that was used, if it still exists. Or the one that is open, which answers at once. Or the first.
fn model_of(saved: &str, models: &[Model], loaded: &[Loaded]) -> Option<String> {
    let has = |n: &str| models.iter().any(|m| m.name == n);
    let open = loaded.iter().map(|l| l.name.as_str()).find(|n| has(n));
    (Some(saved).filter(|n| has(n)).or(open).or(models.first().map(|m| m.name.as_str()))).map(str::to_string)
}

impl Row {
    /// Nothing is known about it yet.
    pub fn blank(id: Id) -> Self {
        Self {
            id,
            name: id.name(),
            state: State::Off,
            installed: false,
            running: false,
            address: None,
            usual: None,
            typed: false,
            remote: false,
            url: None,
            version: None,
            models: vec![],
            loaded: vec![],
            model: None,
            has_key: false,
            starts: false,
            frees: false,
            help: None,
            page: None,
        }
    }
}

fn row(ctx: &Arc<Ctx>, h: &Here, id: Id) -> Row {
    let r = seen(ctx, h, id);
    Row { help: help(&r), ..r }
}

fn help(r: &Row) -> Option<Text> {
    let (name, at) = (r.name.clone(), || r.address.clone().unwrap_or_default());
    match r.state {
        // The managed server opens with the first message.
        _ if r.id == Id::Llama => (!r.installed).then(msg::ai_runtime_no_llama),
        State::On => (r.models.is_empty() && r.model.is_none()).then(|| msg::ai_runtime_empty(name)),
        State::Locked => Some(msg::ai_runtime_locked(name)),
        State::Stranger => Some(msg::ai_runtime_stranger(at(), name)),
        State::Off if r.address.is_none() => Some(msg::ai_runtime_no_address()),
        State::Off if r.typed => Some(msg::ai_runtime_silent(at())),
        State::Off if !r.installed => Some(msg::ai_runtime_absent(name)),
        State::Off if r.starts && serves_at_once(r.id) => Some(msg::ai_runtime_turns_on(name)),
        State::Off => Some(r.id.turn_on()),
    }
}

fn seen(ctx: &Arc<Ctx>, h: &Here, id: Id) -> Row {
    let (c, program) = (conf(&h.ai, id), h.program(id));
    let at = h.place(id);
    let typed = !c.address.is_empty();
    let mut r = Row {
        installed: typed || program.is_some_and(|p| p.installed),
        running: program.is_some_and(|p| p.running),
        address: at.as_ref().map(Place::address),
        usual: id.port().map(|p| Place::from(p).address()),
        typed,
        remote: at.as_ref().is_some_and(|p| !p.is_here()),
        url: at.as_ref().map(Place::url),
        has_key: !c.key.is_empty(),
        starts: program.is_some_and(|p| starts(id, p)),
        page: program.map(|p| p.page),
        ..Row::blank(id)
    };
    if id == Id::Llama {
        return managed(ctx, r);
    }
    let Some(at) = at.filter(|p| !p.is_here() || h.listens(p.port)) else { return r };
    match look(id, &at) {
        Err(state) => r.state = state,
        Ok(e) => {
            r.model = model_of(&c.model, &e.models, &e.loaded);
            r.frees = !ports::letting_go(e.kind, &e.loaded).is_empty();
            (r.state, r.installed) = (State::On, true);
            (r.version, r.models) = (e.version, e.models);
            r.loaded = e.loaded.into_iter().map(|l| l.in_a_pc(r.remote || h.has_gpu)).collect();
        }
    }
    r
}

/// The server of alkaline doesn't need a question: alkaline knows how it is.
fn managed(ctx: &Ctx, r: Row) -> Row {
    let o = settings::read(ctx).server;
    let model = o.model.as_deref().map(super::models::name_of);
    let on = server::ready();
    let at = Place::from(on.as_ref().map_or(o.port, |l| l.port));
    let open = on.as_ref().map(|l| Loaded {
        name: l.name.clone(),
        vram: server::vram(),
        context: Some(l.context.into()),
        ..Loaded::default()
    });
    Row {
        frees: open.is_some(),
        loaded: open.into_iter().collect(),
        state: if on.is_some() { State::On } else { State::Off },
        address: Some(at.address()),
        url: Some(at.url()),
        usual: Some(Place::from(settings::PORT).address()),
        version: on.as_ref().map(|l| l.tag.clone()),
        model: on.map(|l| l.name).or(model),
        ..r
    }
}

/// How good each one is for the automatic choice. `None` = it isn't here.
fn rank(r: &Row) -> Option<u8> {
    Some(match r.state {
        State::On if r.id == Id::Llama || !r.models.is_empty() => 0,
        State::Off if r.installed && r.id != Id::Llama => 1,
        State::Off if r.installed && r.model.is_some() => 2,
        // It's open, but without a model or without its key.
        State::On | State::Locked => 3,
        State::Off if r.installed => 4,
        _ => return None,
    })
}

/// The one of the person, whatever its state. Or the best one here, without changing in the middle of the work while the
/// last one still answers.
fn choose(chosen: Option<Id>, rows: &[Row], last: Option<Id>) -> Option<Id> {
    let same = || rows.iter().find(|r| Some(r.id) == last && rank(r) == Some(0));
    let best = || rows.iter().filter(|r| rank(r).is_some()).min_by_key(|r| rank(r));
    chosen.or_else(|| same().or_else(best).map(|r| r.id))
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let h = Here::new(ctx);
    let rows: Vec<Row> = std::thread::scope(|s| {
        let asked: Vec<_> = ALL.iter().map(|id| (*id, s.spawn(|| row(ctx, &h, *id)))).collect();
        asked.into_iter().filter_map(|(_, t)| t.join().ok()).collect()
    });
    let chosen = Id::of(&h.ai.runtime);
    let active = choose(chosen, &rows, *LAST.lock());
    if chosen.is_none() {
        *LAST.lock() = active;
    }
    Ok(Status { chosen, active, rows })
}

/// The one in use now, for who isn't a screen.
pub fn active(ctx: &Arc<Ctx>) -> Res<Option<Row>> {
    let s = status(ctx, ())?;
    Ok(s.rows.into_iter().find(|r| Some(r.id) == s.active))
}

/// Who can answer right now, with the model of the next question. For the devices of the house, that ask at any time: it
/// starts with the one in use and only looks at the others when alkaline is the one that chooses.
pub fn ready(ctx: &Arc<Ctx>) -> Option<(talk::Server, Vec<Model>)> {
    let h = Here::new(ctx);
    let chosen = Id::of(&h.ai.runtime);
    let first = chosen.or(*LAST.lock()).map(|id| row(ctx, &h, id)).filter(|r| rank(r) == Some(0));
    let r = match (first, chosen) {
        (Some(r), _) => r,
        (None, Some(_)) => return None,
        (None, None) => active(ctx).ok()?.filter(|r| rank(r) == Some(0))?,
    };
    Some((resolve(ctx, &Target { runtime: r.id, model: r.model }).ok()?, r.models))
}

pub fn programs(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Program>> {
    Ok(programs::list(ctx))
}

// ---------------------------------------------------------------- questions

/// Who a screen wants to talk to.
#[derive(Clone, Debug, Deserialize)]
pub struct Target {
    pub runtime: Id,
    #[serde(default)]
    pub model: Option<String>,
}

/// How to reach it, with its key. For the server of alkaline, only while it's on.
pub fn resolve(ctx: &Arc<Ctx>, t: &Target) -> Res<talk::Server> {
    let model = t.model.clone().filter(|m| !m.trim().is_empty());
    let off = || ApiError::new(msg::ai_runtime_off(t.runtime.name()));
    if t.runtime == Id::Llama {
        let l = server::ready().ok_or_else(off)?;
        return Ok(talk::Server::own(l.port, &l.name));
    }
    let at = Here::new(ctx).place(t.runtime).ok_or_else(|| ApiError::invalid(msg::ai_runtime_no_address()))?;
    let kind = kind_of(t.runtime, &at).ok_or_else(off)?;
    Ok(talk::Server { at, kind, model, once: false })
}

/// The next question, in any screen, starts with this model.
pub fn remember(ctx: &Ctx, t: &Target) {
    let Some(model) = t.model.clone().filter(|m| t.runtime != Id::Llama && !m.is_empty()) else { return };
    if conf(&ctx.config().ai, t.runtime).model != model {
        // Losing it only costs one more choice.
        let _ = ctx.update_config(|c| c.ai.programs.entry(t.runtime.key().into()).or_default().model = model);
    }
}

// ---------------------------------------------------------------- choices

#[derive(Debug, Deserialize)]
pub struct Choice {
    /// `null` = automatic.
    pub id: Option<Id>,
}

pub fn set(ctx: &Arc<Ctx>, a: Choice) -> Res<Status> {
    ctx.update_config(|c| c.ai.runtime = a.id.map_or(String::new(), |id| id.key().into()))?;
    *LAST.lock() = None;
    status(ctx, ())
}

/// Only what changed. An empty text goes back to how it was before the person touched it.
#[derive(Debug, Deserialize)]
pub struct Setup {
    pub id: Id,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

impl Setup {
    /// What it would be with these changes. Nothing is saved.
    fn over(&self, mut now: AiProgram) -> Res<AiProgram> {
        if let Some(a) = &self.address {
            let usual = self.id.port();
            let same = |p: &Place| usual.is_some_and(|u| *p == Place::from(u));
            now.address = match a.trim() {
                "" => String::new(),
                t if same(&Place::parse(t, usual.unwrap_or(80))?) => String::new(),
                t => t.to_string(),
            };
        }
        if let Some(k) = &self.key {
            let bad = !k.trim().is_empty() && Password::new(k).is_none();
            if bad {
                return Err(ApiError::invalid(msg::ai_runtime_bad_key()));
            }
            now.key = secret::protect(k.trim())?;
        }
        if let Some(m) = &self.model {
            now.model = m.clone();
        }
        Ok(now)
    }
}

pub fn save(ctx: &Arc<Ctx>, a: Setup) -> Res<Status> {
    if a.id == Id::Llama {
        // Its port and its model are in its own settings.
        return status(ctx, ());
    }
    let new = a.over(conf(&ctx.config().ai, a.id))?;
    ctx.update_config(|c| {
        c.ai.programs.insert(a.id.key().into(), new);
        c.ai.programs.retain(|_, p| *p != AiProgram::default());
    })?;
    FOUND.lock().retain(|f| f.0 != a.id);
    WHO.lock().clear();
    status(ctx, ())
}

/// The answer to "does it work?", before or after saving.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Test {
    pub ok: bool,
    pub address: Option<String>,
    /// Milliseconds of a question and its answer.
    pub latency: Option<f64>,
    pub version: Option<String>,
    pub models: usize,
    /// Why it doesn't work.
    pub problem: Option<Text>,
}

pub fn test(ctx: &Arc<Ctx>, a: Setup) -> Res<Test> {
    let mut h = Here::new(ctx);
    let new = a.over(conf(&h.ai, a.id))?;
    h.ai.programs.insert(a.id.key().into(), new);
    WHO.lock().clear();
    let Some(at) = h.place(a.id) else {
        return Ok(Test { problem: Some(msg::ai_runtime_no_address()), ..Test::default() });
    };
    let address = Some(at.address());
    let fails = |problem: Text| Ok(Test { problem: Some(problem), address: address.clone(), ..Test::default() });
    // The reason of a place that doesn't answer is in the words of the client.
    if let Err(e) = local::get(&at, "/", Duration::from_secs(3)) {
        return fails(e.message);
    }
    match look(a.id, &at) {
        Ok(e) => Ok(Test {
            ok: true,
            latency: ports::latency(&at, e.kind),
            version: e.version,
            models: e.models.len(),
            address,
            problem: None,
        }),
        Err(State::Locked) => fails(msg::ai_runtime_locked(a.id.name())),
        Err(_) if a.id == Id::Custom => {
            fails(msg::ai_runtime_not_chat(at.address(), ports::title(ports::identify(&at).kind)))
        }
        Err(_) => fails(msg::ai_runtime_stranger(at.address(), a.id.name())),
    }
}

// ---------------------------------------------------------------- opening and freeing

/// Longest wait for a program that was just opened.
const PATIENCE: Duration = Duration::from_secs(25);

fn starts(id: Id, p: &Program) -> bool {
    let exe = |p: &str| p.to_lowercase().ends_with(".exe");
    id != Id::Llama && p.installed && p.path.as_deref().is_some_and(exe)
}

/// Its server comes on by itself when alkaline opens it. The others wait for a click inside them.
fn serves_at_once(id: Id) -> bool {
    id == Id::Ollama || id == Id::Lmstudio && lms().is_some()
}

/// The command line of LM Studio, that also turns its server on.
fn lms() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
    [r".lmstudio\bin\lms.exe", r".cache\lm-studio\bin\lms.exe"].iter().map(|p| home.join(p)).find(|p| p.is_file())
}

fn open(id: Id, exe: &str) -> Res<()> {
    // As Administrator, only Explorer opens a program with the normal rights of the person, and without choices.
    if elevation::is_elevated() {
        return apps::open_as_user(&match id {
            Id::Ollama => ollama_app(exe).unwrap_or_else(|| exe.into()),
            _ => exe.into(),
        });
    }
    match id {
        // The program of the tray, without its window.
        Id::Ollama => match ollama_app(exe) {
            Some(app) => win::shell_run(&app, "hidden"),
            None => serve(exe),
        },
        Id::Lmstudio => match lms() {
            Some(lms) => win::run_hidden(&lms.to_string_lossy(), &["server", "start"], PATIENCE).map(|_| ()),
            None => win::shell_open(exe),
        },
        _ => win::shell_open(exe),
    }
}

fn ollama_app(exe: &str) -> Option<String> {
    let app = Path::new(exe).with_file_name("ollama app.exe");
    app.is_file().then(|| app.to_string_lossy().into_owned())
}

/// Only the server, without the program of the tray (the ZIP of Ollama).
fn serve(exe: &str) -> Res<()> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const NO_WINDOW: u32 = 0x0800_0000;
    let none = Stdio::null;
    Command::new(exe).arg("serve").stdin(none()).stdout(none()).stderr(none()).creation_flags(NO_WINDOW).spawn()?;
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct Which {
    pub id: Id,
    /// Only this model. `null` = everything that it has open.
    #[serde(default)]
    pub model: Option<String>,
}

/// Opens the program and waits until it answers. The ones that need a click inside them come back still off.
pub fn start(ctx: &Arc<Ctx>, a: Which) -> Res<Status> {
    let missing = || ApiError::invalid(msg::ai_runtime_missing(a.id.name()));
    let all = programs::list(ctx);
    let p = all.iter().find(|p| Some(p.id) == a.id.program() && starts(a.id, p)).ok_or_else(missing)?;
    open(a.id, p.path.as_deref().unwrap_or_default())?;
    // The server of these two comes on by itself. The others wait for the person.
    let wait = if matches!(a.id, Id::Ollama | Id::Lmstudio) { PATIENCE } else { PATIENCE / 3 };
    let until = Instant::now() + wait;
    loop {
        programs::changed();
        FOUND.lock().retain(|f| f.0 != a.id);
        let h = Here::new(ctx);
        let on = h.place(a.id).filter(|p| h.listens(p.port)).is_some_and(|p| look(a.id, &p).is_ok());
        if on || Instant::now() > until {
            return status(ctx, ());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Takes a model out of the memory. The next question opens it again.
pub fn unload(ctx: &Arc<Ctx>, a: Which) -> Res<Status> {
    if a.id == Id::Llama {
        server::close();
        return status(ctx, ());
    }
    let to = resolve(ctx, &Target { runtime: a.id, model: None })?;
    let loaded = ports::read(&to.at, to.kind).map(|e| e.loaded).unwrap_or_default();
    let mine: Vec<Loaded> = loaded.into_iter().filter(|l| a.model.as_ref().is_none_or(|m| l.name == *m)).collect();
    ports::let_go(&to.at, to.kind, &mine)?;
    // Ollama answers before the memory is really free.
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        let still = ports::read(&to.at, to.kind).map(|e| e.loaded).unwrap_or_default();
        if !still.iter().any(|l| mine.iter().any(|m| m.name == l.name)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    status(ctx, ())
}

#[cfg(test)]
mod tests {
    use super::super::ports::sample::server;
    use super::*;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::providers::gpu::Adapter;
    use serde_json::json;

    fn here(id: Id) -> Row {
        Row { installed: true, ..Row::blank(id) }
    }

    fn on(id: Id) -> Row {
        Row { state: State::On, models: vec![model("a:4b")], ..here(id) }
    }

    fn gone(id: Id) -> Row {
        Row { installed: false, ..here(id) }
    }

    fn model(name: &str) -> Model {
        Model { name: name.into(), ..Model::default() }
    }

    #[test]
    fn whoever_has_ollama_never_needs_llama_cpp() {
        let auto = |rows: &[Row]| choose(None, rows, None);
        // Installed and closed, with llama.cpp ready to use next to it.
        let llama = Row { model: Some("x.gguf".into()), ..here(Id::Llama) };
        assert_eq!(auto(&[here(Id::Ollama), llama.clone()]), Some(Id::Ollama));
        assert_eq!(auto(&[gone(Id::Ollama), here(Id::Lmstudio), llama.clone()]), Some(Id::Lmstudio));
        // The one that answers now wins over the one that is closed.
        assert_eq!(auto(&[here(Id::Ollama), on(Id::Lmstudio), llama.clone()]), Some(Id::Lmstudio));
        // Ollama was just installed and has nothing to answer with, and llama.cpp has a model.
        let empty = Row { models: vec![], ..on(Id::Ollama) };
        assert_eq!(auto(&[empty.clone(), llama]), Some(Id::Llama));
        assert_eq!(auto(&[empty, here(Id::Llama)]), Some(Id::Ollama));
        // Nothing at all: nobody is pushed.
        assert_eq!(auto(&[gone(Id::Ollama), gone(Id::Llama)]), None);
    }

    #[test]
    fn the_choice_of_the_person_wins_and_the_automatic_one_stays_still() {
        let both = [on(Id::Ollama), on(Id::Lmstudio)];
        assert_eq!(choose(Some(Id::Koboldcpp), &both, None), Some(Id::Koboldcpp));
        // Ollama opened in the middle of a conversation with LM Studio.
        assert_eq!(choose(None, &both, Some(Id::Lmstudio)), Some(Id::Lmstudio));
        // LM Studio closed: now it changes.
        assert_eq!(choose(None, &[on(Id::Ollama), here(Id::Lmstudio)], Some(Id::Lmstudio)), Some(Id::Ollama));
        let locked = Row { state: State::Locked, ..here(Id::Jan) };
        assert_eq!(choose(None, &[locked], None), Some(Id::Jan));
        let stranger = Row { state: State::Stranger, installed: false, ..here(Id::Vllm) };
        assert_eq!(choose(None, &[stranger], None), None);
    }

    #[test]
    fn says_what_is_missing_and_nothing_else() {
        let says = |r: Row| help(&r).map(|t| t.to_string()).unwrap_or_default();
        assert_eq!(help(&on(Id::Ollama)), None);
        assert_eq!(help(&here(Id::Llama)), None, "it opens with the first message");
        assert!(says(gone(Id::Llama)).contains("llama.cpp"));
        assert!(says(Row { models: vec![], ..on(Id::Ollama) }).contains("Ollama"));
        assert!(says(here(Id::Custom)).contains("address"));
        let usual = Row { address: Some("127.0.0.1:1234".into()), ..here(Id::Lmstudio) };
        assert!(says(usual.clone()).contains("Developer"));
        // Nobody turns on a program that isn't here.
        let absent = says(Row { installed: false, ..usual.clone() });
        assert!(absent.contains("LM Studio") && !absent.contains("Developer"), "{absent}");
        assert!(says(Row { typed: true, ..usual }).contains("127.0.0.1:1234"));
    }

    /// The button that turns it on is beside the advice.
    #[test]
    fn nobody_is_sent_to_the_start_menu_for_what_alkaline_does() {
        let off =
            |id, starts| help(&Row { installed: true, starts, address: Some("127.0.0.1:1".into()), ..Row::blank(id) });
        assert_eq!(off(Id::Ollama, true), Some(msg::ai_runtime_turns_on("Ollama")));
        assert_eq!(off(Id::Ollama, false), Some(msg::ai_turn_on_ollama()), "alkaline doesn't know where it is");
        assert_eq!(off(Id::Jan, true), Some(msg::ai_turn_on_jan()), "its server waits for a click inside it");
    }

    #[test]
    fn starts_with_the_model_of_the_last_question_while_it_exists() {
        let (models, open) = ([model("a"), model("b"), model("c")], [Loaded { name: "b".into(), ..Loaded::default() }]);
        assert_eq!(model_of("c", &models, &open).as_deref(), Some("c"));
        assert_eq!(model_of("deleted", &models, &open).as_deref(), Some("b"), "the open one answers at once");
        assert_eq!(model_of("", &models, &[]).as_deref(), Some("a"));
        assert_eq!(model_of("a", &[], &open), None);
    }

    #[test]
    fn every_program_has_a_name_a_key_and_a_way_to_turn_it_on() {
        for id in ALL {
            assert_eq!(Id::of(id.key()), Some(id));
            assert_eq!(json!(id), json!(id.key()), "the screen and the settings use the same name");
            assert!(!id.name().to_string().is_empty() && !id.turn_on().to_string().is_empty());
        }
        assert_eq!((Id::of(""), Id::of("nonsense")), (None, None));
    }

    const TAGS: &str =
        r#"{"models":[{"name":"qwen3.5:9b","size":6594474711},{"name":"llama3.1:8b","size":4920753328}]}"#;
    const PS: &str =
        r#"{"models":[{"name":"llama3.1:8b","size":6000000000,"size_vram":5100000000,"context_length":4096}]}"#;

    #[test]
    fn nothing_is_on_the_card_of_a_pc_without_one() {
        let ctx = Ctx::new(Paths::at(temp_dir("ai-runtime-no-card")));
        let ollama = server(&[("/api/ps", PS), ("/api/version", r#"{"version":"0.40.26"}"#), ("/api/tags", TAGS)]);
        let setup = json!({ "id": "ollama", "address": format!("localhost:{ollama}") });
        save(&ctx, serde_json::from_value(setup).unwrap()).unwrap();
        let on_card = |cards: Vec<Adapter>| {
            ctx.hub.gpus.lock().adapters = Arc::new(cards);
            let l = row(&ctx, &Here::new(&ctx), Id::Ollama).loaded.swap_remove(0);
            (l.size, l.vram)
        };
        assert_eq!(on_card(vec![Adapter::for_test()]), (Some(6e9), Some(5.1e9)));
        assert_eq!(on_card(vec![]), (Some(6e9), Some(0.0)));
    }

    #[test]
    fn changes_the_program_and_keeps_what_each_one_needs() {
        let ctx = Ctx::new(Paths::at(temp_dir("ai-runtime")));
        ctx.hub.gpus.lock().adapters = Arc::new(vec![Adapter::for_test()]);
        let ollama = server(&[("/api/ps", PS), ("/api/version", r#"{"version":"0.21.3"}"#), ("/api/tags", TAGS)]);
        let other = server(&[("/v1/models", r#"{"data":[{"id":"mine"}]}"#)]);
        let setup = |v: serde_json::Value| serde_json::from_value::<Setup>(v).unwrap();
        save(&ctx, setup(json!({ "id": "ollama", "address": format!("localhost:{ollama}") }))).unwrap();
        save(&ctx, setup(json!({ "id": "custom", "address": other.to_string(), "key": "secret-1" }))).unwrap();
        let s = set(&ctx, Choice { id: Some(Id::Ollama) }).unwrap();
        assert_eq!((s.chosen, s.active, s.rows.len()), (Some(Id::Ollama), Some(Id::Ollama), ALL.len()));
        let r = s.rows.iter().find(|r| r.id == Id::Ollama).unwrap();
        assert_eq!((r.state, r.version.as_deref(), r.typed, r.remote), (State::On, Some("0.21.3"), true, false));
        assert_eq!((r.models.len(), r.loaded[0].vram, r.model.as_deref()), (2, Some(5.1e9), Some("llama3.1:8b")));
        assert!(r.frees);

        // The other one, and back: nothing is lost on the way.
        let s = set(&ctx, Choice { id: Some(Id::Custom) }).unwrap();
        let r = s.rows.iter().find(|r| r.id == Id::Custom).unwrap();
        assert_eq!(
            (s.active, r.state, r.has_key, r.models[0].name.as_str()),
            (Some(Id::Custom), State::On, true, "mine")
        );
        let to = resolve(&ctx, &Target { runtime: Id::Custom, model: Some("mine".into()) }).unwrap();
        assert_eq!((to.kind, to.at.port, to.at.key), (Kind::Openai, other, Password::new("secret-1")));
        remember(&ctx, &Target { runtime: Id::Ollama, model: Some("qwen3.5:9b".into()) });
        let r = set(&ctx, Choice { id: Some(Id::Ollama) }).unwrap().rows.swap_remove(0);
        assert_eq!(r.model.as_deref(), Some("qwen3.5:9b"));

        // The key never leaves the backend, and isn't readable in the file.
        let file = std::fs::read_to_string(ctx.paths.settings.join("config.json")).unwrap();
        let screen = serde_json::to_string(&status(&ctx, ()).unwrap()).unwrap();
        assert!(!file.contains("secret-1") && !screen.contains("secret-1"), "{file}");
        save(&ctx, setup(json!({ "id": "custom", "address": "", "key": "" }))).unwrap();
        assert!(!ctx.config().ai.programs.contains_key("custom"));
    }

    #[test]
    fn says_why_a_place_does_not_work() {
        let ctx = Ctx::new(Paths::at(temp_dir("ai-runtime-test")));
        let ask = |v: serde_json::Value| test(&ctx, serde_json::from_value(v).unwrap()).unwrap();
        let ollama = server(&[("/api/ps", PS), ("/api/version", r#"{"version":"0.21.3"}"#), ("/api/tags", TAGS)]);
        let t = ask(json!({ "id": "ollama", "address": ollama.to_string() }));
        assert_eq!((t.ok, t.models, t.version.as_deref(), &t.problem), (true, 2, Some("0.21.3"), &None));
        assert!(t.latency.is_some());
        assert!(ctx.config().ai.programs.is_empty(), "a test saves nothing");

        // Ollama isn't LM Studio.
        let t = ask(json!({ "id": "lmstudio", "address": ollama.to_string() }));
        assert!(!t.ok && t.problem.unwrap().is(crate::i18n::Key::ai_runtime_stranger));
        let comfy = server(&[("/system_stats", r#"{"system":{"comfyui_version":"0.9.1"}}"#), ("/", "ok")]);
        let t = ask(json!({ "id": "custom", "address": comfy.to_string() }));
        assert!(t.problem.unwrap().has("ComfyUI"));
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let t = ask(json!({ "id": "jan", "address": closed.to_string() }));
        assert!(t.problem.unwrap().is(crate::i18n::Key::local_closed));
        assert!(ask(json!({ "id": "custom" })).problem.unwrap().is(crate::i18n::Key::ai_runtime_no_address));
        assert!(test(&ctx, serde_json::from_value(json!({ "id": "jan", "key": "two words" })).unwrap()).is_err());
        assert!(test(&ctx, serde_json::from_value(json!({ "id": "jan", "address": "a b" })).unwrap()).is_err());
    }

    #[test]
    fn the_usual_address_is_not_a_choice() {
        let ctx = Ctx::new(Paths::at(temp_dir("ai-runtime-usual")));
        let a = Setup { id: Id::Ollama, address: Some("http://localhost:11434/".into()), key: None, model: None };
        save(&ctx, a).unwrap();
        assert!(ctx.config().ai.programs.is_empty());
    }

    #[test]
    fn frees_only_the_model_that_was_asked() {
        let l = |name: &str| Loaded { name: name.into(), ..Loaded::default() };
        let asked = ports::letting_go(Kind::Ollama, &[l("a"), l("b")][..1]);
        assert_eq!(asked, [("/api/generate", r#"{"keep_alive":0,"model":"a"}"#.to_string())]);
    }
}
