//! Servers of AI programs: who answers in each port, which models they offer, what they have loaded and whether other devices
//! of the network can reach them. The questions go to this PC, or to the address that the person typed.

use super::programs::{self, KNOWN};
use super::settings;
use crate::core::local::{self, Place};
use crate::core::sys::firewall::{self, Access, Look};
use crate::core::{ip, win, ApiError, Ctx, Res};
use crate::i18n::{msg, Key, Text};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Other ports where these programs are often opened.
const EXTRA: [u16; 3] = [8081, 8088, 5000];
const WAIT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Ollama,
    Lmstudio,
    Llama,
    Koboldcpp,
    Comfyui,
    Webui,
    Openwebui,
    Textgen,
    Lemonade,
    Invokeai,
    Sillytavern,
    Gpt4all,
    Vllm,
    /// Answers like the OpenAI API, but doesn't say which program it is.
    Openai,
    Other,
}

impl Kind {
    /// Understands `/v1/chat/completions`.
    pub fn chats(self) -> bool {
        use Kind::*;
        matches!(self, Ollama | Lmstudio | Llama | Koboldcpp | Textgen | Lemonade | Gpt4all | Vllm | Openai)
    }
}

/// A model that a server offers.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// What goes in the question.
    pub name: String,
    /// Bytes of the file.
    pub size: Option<f64>,
    /// As the program writes them: "8.0B", "Q4_K_M".
    pub params: Option<String>,
    pub quant: Option<String>,
    /// Largest conversation that the model accepts.
    pub context: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Loaded {
    pub name: String,
    /// Name of this copy in the memory, in the programs that can open the same model twice.
    #[serde(skip)]
    pub copy: Option<String>,
    /// Bytes in total and on the card, when the server says.
    pub size: Option<f64>,
    pub vram: Option<f64>,
    pub context: Option<u64>,
}

impl Loaded {
    /// Corrects the program with what is known about the PC where it runs. Ollama counts as video memory everything that
    /// isn't in the plain buffers of the processor, and the ones with AMX have another kind: in a PC without any graphics
    /// chip, it says that part of the model is on the card (seen in 0.40.26).
    pub fn in_a_pc(self, has_gpu: bool) -> Self {
        Self { vram: self.vram.map(|v| if has_gpu { v } else { 0.0 }), ..self }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Endpoint {
    pub port: u16,
    pub kind: Kind,
    /// Program that owns the port, and which one it is among the known ones.
    pub process: Option<String>,
    pub program: Option<programs::Id>,
    pub version: Option<String>,
    /// Milliseconds of the first answer.
    pub latency: Option<f64>,
    pub healthy: bool,
    pub loaded: Vec<Loaded>,
    pub models: Vec<Model>,
    pub chats: bool,
    /// Work going on and waiting, in the programs that have a queue.
    pub queue: Option<[usize; 2]>,
    /// `ai.freeMemory` has something to ask of it.
    pub frees: bool,
}

/// All the ports worth looking at.
pub fn all(ctx: &Ctx) -> Vec<u16> {
    let s = settings::read(ctx);
    let mut out: Vec<u16> = KNOWN.iter().flat_map(|k| k.ports).copied().chain(EXTRA).collect();
    out.extend(s.ports);
    out.push(s.server.port);
    out.sort_unstable();
    out.dedup();
    out
}

/// Port where Ollama answers now.
pub fn ollama() -> Option<u16> {
    let is = |pid: u32| win::process_path(pid).is_some_and(|p| p.to_lowercase().ends_with(r"\ollama.exe"));
    server_of(&ip::listeners(), 11434, is, |port| {
        ask(&port.into(), "/api/version").is_some_and(|v| v["version"].is_string())
    })
}

/// The port of the server of a program. Ollama, for one, opens another port, with the same program, for each model that it
/// runs: only the one of its server answers as such.
pub fn server_of(
    open: &[ip::Listener],
    usual: u16,
    is: impl Fn(u32) -> bool,
    answers: impl Fn(u16) -> bool,
) -> Option<u16> {
    let first = open.iter().filter(|l| l.port == usual);
    first.chain(open.iter().filter(|l| l.port != usual && is(l.pid))).map(|l| l.port).find(|p| answers(*p))
}

pub fn ask(at: &Place, path: &str) -> Option<Value> {
    let (status, text) = local::get(at, path, WAIT).ok()?;
    (status == 200).then(|| serde_json::from_str(&text).ok()).flatten()
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

/// Models of the page that every server like OpenAI's has. The ones that Jan only passes on to an online service receive
/// everything that the person writes: those stay out.
fn openai_models(v: &Value) -> Vec<Model> {
    let here = list(v, "data").iter().filter(|m| m["owned_by"] != "remote");
    here.filter_map(|m| Some(Model { name: text(&m["id"])?, context: m["max_model_len"].as_u64(), ..Model::default() }))
        .collect()
}

/// Models that Ollama runs on this PC. It also lists models of its online service: those stay out, for the same reason. And
/// the ones that only turn text into numbers can't answer a question.
fn ollama_list(tags: &Value) -> Vec<Model> {
    let talks = |m: &Value| m["capabilities"].as_array().is_none_or(|c| c.iter().any(|x| x == "completion"));
    list(tags, "models")
        .iter()
        .filter(|m| text(&m["remote_host"]).is_none() && talks(m))
        .filter_map(|m| {
            let (name, d) = (text(&m["name"])?, &m["details"]);
            Some(Model {
                size: m["size"].as_f64().filter(|b| *b > 0.0),
                params: text(&d["parameter_size"]),
                quant: text(&d["quantization_level"]).filter(|q| q != "unknown"),
                context: d["context_length"].as_u64().filter(|n| *n > 0),
                name,
            })
        })
        .filter(|m| !online(&m.name))
        .collect()
}

pub fn ollama_models(at: &Place) -> Vec<String> {
    ollama_list(&ask(at, "/api/tags").unwrap_or_default()).into_iter().map(|m| m.name).collect()
}

/// Same rule as Ollama's: the tag is "cloud" or ends with "-cloud".
fn online(model: &str) -> bool {
    let tag = model.rsplit_once(':').map_or("", |(_, t)| t).trim().to_lowercase();
    tag == "cloud" || (!tag.contains('/') && tag.ends_with("-cloud"))
}

/// What Ollama has in the memory, with the part that is really on the card.
fn ollama_loaded(ps: &Value) -> Vec<Loaded> {
    let one = |m: &Value| {
        Some(Loaded {
            name: text(&m["name"]).or(text(&m["model"]))?,
            copy: None,
            size: m["size"].as_f64(),
            vram: m["size_vram"].as_f64(),
            context: m["context_length"].as_u64().filter(|n| *n > 0),
        })
    };
    list(ps, "models").iter().filter_map(one).collect()
}

/// The list of LM Studio since its version 0.4, with the copies of each model that are open.
fn studio(v: &Value) -> (Vec<Model>, Vec<Loaded>) {
    let (mut models, mut loaded) = (vec![], vec![]);
    for m in list(v, "models").iter().filter(|m| m["type"] == "llm") {
        let Some(name) = text(&m["key"]) else { continue };
        for copy in list(m, "loaded_instances") {
            let context = copy["config"]["context_length"].as_u64();
            loaded.push(Loaded { name: name.clone(), copy: text(&copy["id"]), context, ..Loaded::default() });
        }
        models.push(Model {
            size: m["size_bytes"].as_f64().filter(|b| *b > 0.0),
            params: text(&m["params_string"]),
            quant: text(&m["quantization"]["name"]),
            context: m["max_context_length"].as_u64(),
            name,
        });
    }
    (models, loaded)
}

/// The same in the versions before it.
fn old_studio(v: &Value) -> (Vec<Model>, Vec<Loaded>) {
    let all = || list(v, "data").iter().filter(|m| m["type"] != "embeddings");
    let models = all().filter_map(|m| {
        let (quant, context) = (text(&m["quantization"]), m["max_context_length"].as_u64());
        Some(Model { name: text(&m["id"])?, quant, context, ..Model::default() })
    });
    let loaded = all().filter(|m| m["state"] == "loaded").filter_map(|m| {
        let context = m["loaded_context_length"].as_u64().or(m["max_context_length"].as_u64());
        Some(Loaded { name: text(&m["id"])?, context, ..Loaded::default() })
    });
    (models.collect(), loaded.collect())
}

fn endpoint(at: &Place, kind: Kind) -> Endpoint {
    Endpoint {
        port: at.port,
        kind,
        process: None,
        version: None,
        latency: None,
        healthy: true,
        loaded: vec![],
        models: vec![],
        chats: kind.chats(),
        program: None,
        queue: None,
        frees: false,
    }
}

/// The pages that only this kind of server has, and what they say. `None` = whoever answers there is something else.
pub fn read(at: &Place, kind: Kind) -> Option<Endpoint> {
    let e = endpoint(at, kind);
    let ask = |path: &str| ask(at, path);
    let models = || ask(&at.page("/models")).map(|v| openai_models(&v)).unwrap_or_default();
    let alone = |name: String| vec![Loaded { name, ..Loaded::default() }];
    Some(match kind {
        Kind::Koboldcpp => {
            let v = ask("/api/extra/version").filter(|v| v["result"] == "KoboldCpp")?;
            // Without a model, it says the word "inactive". With a password, the name stays hidden.
            let hidden = |n: &String| n == "inactive" || n == "koboldcpp/protected-model";
            let name = ask("/api/v1/model").and_then(|m| text(&m["result"])).filter(|n| !hidden(n));
            let context = ask("/api/extra/true_max_context_length").and_then(|c| c["value"].as_u64());
            let mut models = models();
            models.retain(|m| m.name != "inactive");
            if let (true, Some(name)) = (models.is_empty(), &name) {
                models.push(Model { name: name.clone(), ..Model::default() });
            }
            let loaded = name.map(|name| Loaded { name, context, ..Loaded::default() });
            Endpoint { version: text(&v["version"]), loaded: loaded.into_iter().collect(), models, ..e }
        }
        Kind::Lemonade => {
            let v = ask("/v1/health").filter(|v| v["all_models_loaded"].is_array())?;
            let loaded = list(&v, "all_models_loaded").iter().map(|m| Loaded {
                name: text(&m["model_name"]).unwrap_or_default(),
                size: m["memory_used_bytes"].as_f64(),
                context: m["max_context_window"].as_u64(),
                ..Loaded::default()
            });
            Endpoint { version: text(&v["version"]), loaded: loaded.collect(), models: models(), ..e }
        }
        Kind::Ollama => {
            let ps = ask("/api/ps").filter(|v| v["models"].is_array())?;
            Endpoint {
                version: ask("/api/version").and_then(|v| text(&v["version"])),
                loaded: ollama_loaded(&ps),
                models: ollama_list(&ask("/api/tags").unwrap_or_default()),
                ..e
            }
        }
        Kind::Llama => {
            let mine = |p: &Value| !p["default_generation_settings"].is_null() || !p["build_info"].is_null();
            let p = ask("/props").filter(mine)?;
            let all = ask("/v1/models").unwrap_or_default();
            let models = openai_models(&all);
            let path = text(&p["model_path"]).filter(|p| p != "none");
            let name = text(&p["model_alias"]).or(path).or(models.first().map(|m| m.name.clone()));
            let loaded = name.map(|name| Loaded {
                name: name.rsplit(['/', '\\']).next().unwrap_or_default().to_string(),
                size: all["data"][0]["meta"]["size"].as_f64(),
                context: p["default_generation_settings"]["n_ctx"].as_u64(),
                ..Loaded::default()
            });
            Endpoint { version: text(&p["build_info"]), loaded: loaded.into_iter().collect(), models, ..e }
        }
        Kind::Comfyui => {
            let v = ask("/system_stats").filter(|v| !v["system"].is_null())?;
            let queue = |q: Value| Some([q["queue_running"].as_array()?.len(), q["queue_pending"].as_array()?.len()]);
            Endpoint { version: text(&v["system"]["comfyui_version"]), queue: ask("/queue").and_then(queue), ..e }
        }
        Kind::Textgen => {
            let v = ask("/v1/internal/model/info").filter(|v| v["model_name"].is_string())?;
            // Without a model, it says the word "None".
            let name = text(&v["model_name"]).filter(|n| n != "None");
            Endpoint { loaded: name.map(alone).unwrap_or_default(), models: models(), ..e }
        }
        Kind::Invokeai => {
            let v = ask("/api/v1/app/version").filter(|v| v["version"].is_string())?;
            Endpoint { version: text(&v["version"]), ..e }
        }
        Kind::Sillytavern => {
            let mine = |v: &Value| v["agent"].as_str().is_some_and(|a| a.starts_with("SillyTavern"));
            Endpoint { version: text(&ask("/version").filter(mine)?["pkgVersion"]), ..e }
        }
        Kind::Lmstudio => {
            let new = || ask("/api/v1/models").filter(|v| v["models"].is_array()).map(|v| studio(&v));
            let old = || ask("/api/v0/models").filter(|v| v["data"].is_array()).map(|v| old_studio(&v));
            let (models, loaded) = new().or_else(old)?;
            Endpoint { loaded, models, ..e }
        }
        Kind::Webui => {
            ask("/sdapi/v1/progress?skip_current_image=true").filter(|v| !v["progress"].is_null())?;
            let name = ask("/sdapi/v1/options").and_then(|v| text(&v["sd_model_checkpoint"]));
            Endpoint { loaded: name.map(alone).unwrap_or_default(), ..e }
        }
        Kind::Openwebui => {
            let mine = |v: &Value| v["name"].as_str().is_some_and(|n| n.contains("Open WebUI"));
            Endpoint { version: text(&ask("/api/config").filter(mine)?["version"]), ..e }
        }
        Kind::Gpt4all | Kind::Vllm | Kind::Openai => {
            let v = ask(&at.page("/models")).filter(|v| v["data"].is_array())?;
            let owner = match kind {
                Kind::Gpt4all => Some("humanity"),
                Kind::Vllm => Some("vllm"),
                _ => None,
            };
            if owner.is_some_and(|o| !list(&v, "data").iter().any(|m| m["owned_by"] == o)) {
                return None;
            }
            let version = || ask("/version").and_then(|v| text(&v["version"]));
            Endpoint { version: (kind == Kind::Vllm).then(version).flatten(), models: openai_models(&v), ..e }
        }
        Kind::Other => Endpoint { healthy: false, ..e },
    })
}

/// The order matters: KoboldCpp also answers as Ollama, as llama.cpp and as ComfyUI, and LM Studio answers any page, with an
/// error inside.
const ORDER: [Kind; 14] = [
    Kind::Koboldcpp,
    Kind::Lemonade,
    Kind::Ollama,
    Kind::Llama,
    Kind::Comfyui,
    Kind::Textgen,
    Kind::Invokeai,
    Kind::Sillytavern,
    Kind::Lmstudio,
    Kind::Webui,
    Kind::Openwebui,
    Kind::Gpt4all,
    Kind::Vllm,
    Kind::Openai,
];

/// What a server is, by the pages that only it has.
pub fn identify(at: &Place) -> Endpoint {
    ORDER.iter().find_map(|k| read(at, *k)).unwrap_or(Endpoint { healthy: false, ..endpoint(at, Kind::Other) })
}

/// What the server says about the model that is answering.
pub fn loaded(at: &Place, kind: Kind, model: &str) -> Option<Loaded> {
    let e = read(at, kind)?;
    let i = e.loaded.iter().position(|l| l.name == model).or((e.loaded.len() == 1).then_some(0))?;
    e.loaded.into_iter().nth(i)
}

/// What to ask so that a program takes its models out of the memory and stays open. Empty = it has no way, or nothing to free.
pub fn letting_go(kind: Kind, loaded: &[Loaded]) -> Vec<(&'static str, String)> {
    let each = |path: &'static str, body: &dyn Fn(&str) -> Value| -> Vec<(&'static str, String)> {
        loaded.iter().map(|l| (path, body(l.copy.as_ref().unwrap_or(&l.name)).to_string())).collect()
    };
    let once = |path: &'static str, body: Value| match loaded {
        [] => vec![],
        _ => vec![(path, body.to_string())],
    };
    match kind {
        Kind::Ollama => each("/api/generate", &|m| json!({ "model": m, "keep_alive": 0 })),
        Kind::Lmstudio => each("/api/v1/models/unload", &|m| json!({ "instance_id": m })),
        // It doesn't say what it has in the memory.
        Kind::Comfyui => vec![("/free", json!({ "unload_models": true, "free_memory": true }).to_string())],
        Kind::Textgen => once("/v1/internal/model/unload", json!({})),
        Kind::Lemonade => once("/v1/unload", json!({})),
        Kind::Webui => once("/sdapi/v1/unload-checkpoint", json!({})),
        _ => vec![],
    }
}

#[derive(Deserialize)]
pub struct Port {
    port: u16,
}

/// Frees the memory that an AI program holds, without closing it. The next question opens the model again.
pub fn free(_: &Arc<Ctx>, a: Port) -> Res<()> {
    let at = a.port.into();
    let e = identify(&at);
    let_go(&at, e.kind, &e.loaded)
}

pub fn let_go(at: &Place, kind: Kind, loaded: &[Loaded]) -> Res<()> {
    for (path, body) in letting_go(kind, loaded) {
        let answer = local::Call::post(at, path, &body, Duration::from_secs(30)).send()?;
        if answer.status != 200 {
            return Err(ApiError::new(msg::local_refused(answer.status)));
        }
        // Closing the connection before the end could cancel it.
        answer.text()?;
    }
    Ok(())
}

/// Time of a complete question and answer, in milliseconds.
pub fn latency(at: &Place, kind: Kind) -> Option<f64> {
    let path = match kind {
        Kind::Ollama => "/api/version".into(),
        Kind::Llama => "/health".into(),
        Kind::Koboldcpp => "/api/extra/version".into(),
        Kind::Other => return None,
        _ => at.page("/models"),
    };
    let t = Instant::now();
    local::get(at, &path, WAIT).ok().map(|_| t.elapsed().as_secs_f64() * 1000.0)
}

/// Asks every port that has someone listening, at the same time.
pub fn endpoints(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Endpoint>> {
    let wanted = all(ctx);
    let share = settings::read(ctx).share.port;
    let mut open: Vec<(u16, u32)> = ip::listeners()
        .into_iter()
        // alkaline's own page for the network only repeats the managed server.
        .filter(|l| wanted.contains(&l.port) && !(l.port == share && l.pid == std::process::id()))
        .map(|l| (l.port, l.pid))
        .collect();
    open.sort_unstable();
    open.dedup_by_key(|o| o.0);
    let has_gpu = super::has_gpu(ctx);
    let found = std::thread::scope(|s| {
        let asked: Vec<_> = open
            .into_iter()
            .map(|(port, pid)| {
                s.spawn(move || {
                    let at = port.into();
                    let mut e = identify(&at);
                    e.frees = !letting_go(e.kind, &e.loaded).is_empty();
                    e.loaded = e.loaded.into_iter().map(|l| l.in_a_pc(has_gpu)).collect();
                    e.latency = latency(&at, e.kind);
                    let path = win::process_path(pid).unwrap_or_default();
                    let name = path.rsplit('\\').next().unwrap_or_default();
                    e.program = by_kind(e.kind).or_else(|| Some(programs::of_process(name, &path)?.id));
                    e.process = (!name.is_empty()).then(|| name.to_string());
                    e
                })
            })
            .collect();
        asked.into_iter().filter_map(|t| t.join().ok()).collect()
    });
    Ok(found)
}

/// What the server says about itself is worth more than the name of its process, which may be only "node.exe".
fn by_kind(kind: Kind) -> Option<programs::Id> {
    use programs::Id;
    Some(match kind {
        Kind::Ollama => Id::Ollama,
        Kind::Lmstudio => Id::Lmstudio,
        Kind::Llama => Id::Llama,
        Kind::Koboldcpp => Id::Koboldcpp,
        Kind::Comfyui => Id::Comfyui,
        Kind::Openwebui => Id::Openwebui,
        Kind::Textgen => Id::Textgen,
        Kind::Lemonade => Id::Lemonade,
        Kind::Invokeai => Id::Invokeai,
        Kind::Sillytavern => Id::Sillytavern,
        Kind::Gpt4all => Id::Gpt4all,
        // SD.Next answers in the same way.
        Kind::Webui | Kind::Vllm | Kind::Openai | Kind::Other => return None,
    })
}

// ---------------------------------------------------------------- exposure

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Reach {
    /// Only this PC.
    Local,
    /// It accepts the network, but Windows Firewall blocks it.
    Blocked,
    /// Any device on the same network.
    Network,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Exposure {
    pub port: u16,
    pub process: String,
    /// Name of the AI program. `null` = something else uses the port.
    pub program: Option<&'static str>,
    pub reach: Reach,
    /// How to close it, when it's open.
    pub advice: Option<Text>,
    /// alkaline itself, sharing because the person asked.
    pub ours: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Audit {
    pub rows: Vec<Exposure>,
    pub checked: Vec<u16>,
}

fn advice(id: programs::Id) -> Key {
    use programs::Id::*;
    match id {
        Ollama => Key::ai_close_ollama,
        Lmstudio => Key::ai_close_lmstudio,
        Llama => Key::ai_close_llama,
        Comfyui | Webui | Textgen | Fooocus | Sdnext | Sillytavern => Key::ai_close_listen,
        Jan | Gpt4all | Koboldcpp | Openwebui | Anythingllm | Lemonade | Invokeai | Swarmui | Stabilitymatrix
        | Pinokio | Msty => Key::ai_close_host,
    }
}

pub fn audit(ctx: &Arc<Ctx>, _: ()) -> Res<Audit> {
    let checked = all(ctx);
    let mut rows: Vec<Exposure> = vec![];
    for l in ip::listeners() {
        let path = win::process_path(l.pid).unwrap_or_default();
        let name = path.rsplit('\\').next().unwrap_or_default().to_string();
        let known = programs::of_process(&name, &path);
        let ours = l.pid == std::process::id();
        // The other ports of these programs only matter when they're open to the network.
        if !(checked.contains(&l.port) || (l.open && known.is_some())) || (ours && !l.open) {
            continue;
        }
        let reach = match (l.open, path.is_empty()) {
            (false, _) => Reach::Local,
            // The process belongs to Windows or to another account: without its path there's no rule to look for.
            (true, true) => Reach::Network,
            (true, false) => match firewall::access(&path, l.port, Look::Widest) {
                Ok(Access::Open) | Err(_) => Reach::Network,
                Ok(Access::Blocked | Access::Ask) => Reach::Blocked,
            },
        };
        rows.push(Exposure {
            port: l.port,
            process: if name.is_empty() { format!("PID {}", l.pid) } else { name },
            program: known.map(|k| k.name),
            advice: known.filter(|_| reach != Reach::Local && !ours).map(|k| advice(k.id).into()),
            reach,
            ours,
        });
    }
    rows.sort_by_key(|r| (r.reach == Reach::Local, r.port));
    Ok(Audit { rows, checked })
}

/// How each kind of server appears on the screen.
pub fn title(kind: Kind) -> Text {
    match kind {
        Kind::Ollama => Text::plain("Ollama"),
        Kind::Lmstudio => Text::plain("LM Studio"),
        Kind::Llama => Text::plain("llama.cpp"),
        Kind::Koboldcpp => Text::plain("KoboldCpp"),
        Kind::Comfyui => Text::plain("ComfyUI"),
        Kind::Webui => Text::plain("Stable Diffusion WebUI"),
        Kind::Openwebui => Text::plain("Open WebUI"),
        Kind::Textgen => Text::plain("TextGen"),
        Kind::Lemonade => Text::plain("Lemonade"),
        Kind::Invokeai => Text::plain("InvokeAI"),
        Kind::Sillytavern => Text::plain("SillyTavern"),
        Kind::Gpt4all => Text::plain("GPT4All"),
        Kind::Vllm => Text::plain("vLLM"),
        Kind::Openai => msg::ai_kind_openai(),
        Kind::Other => msg::ai_kind_other(),
    }
}

#[cfg(test)]
pub mod sample {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    /// The whole request, or the part that arrived. A server that closes with something still to read resets the
    /// connection, and the answer is lost on the way.
    fn request(s: &mut TcpStream) -> String {
        let (mut all, mut buf) = (vec![], [0u8; 4096]);
        loop {
            let head = all.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
            if let Some(start) = head {
                let text = String::from_utf8_lossy(&all[..start]).to_lowercase();
                let body = text.split("content-length:").nth(1).and_then(|v| v.lines().next()?.trim().parse().ok());
                if all.len() >= start + body.unwrap_or(0) {
                    break;
                }
            }
            match s.read(&mut buf) {
                Ok(n) if n > 0 => all.extend_from_slice(&buf[..n]),
                _ => break,
            }
        }
        String::from_utf8_lossy(&all).into_owned()
    }

    /// A server that answers these pages and says 404 to the others. The page "*" answers in place of that 404.
    pub fn server(pages: &'static [(&'static str, &'static str)]) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { break };
                let asked = request(&mut s);
                let path = asked.split_whitespace().nth(1).unwrap_or_default();
                let page = |name: &str| pages.iter().find(|p| p.0 == name);
                let (status, body) = page(path).or(page("*")).map_or(("404 Not Found", "{}"), |p| ("200 OK", p.1));
                let len = body.len();
                let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n{body}");
            }
        });
        port
    }
}

#[cfg(test)]
mod tests {
    use super::sample::server;
    use super::*;

    fn identify(port: u16) -> Endpoint {
        super::identify(&port.into())
    }

    fn names(e: &Endpoint) -> Vec<&str> {
        e.models.iter().map(|m| m.name.as_str()).collect()
    }

    #[test]
    fn recognizes_ollama_and_what_it_has_loaded() {
        let port = server(&[
            (
                "/api/ps",
                r#"{"models":[{"name":"qwen3.5:9b","size":7000000000,"size_vram":5000000000,"context_length":8192}]}"#,
            ),
            ("/api/version", r#"{"version":"0.21.3"}"#),
            (
                "/api/tags",
                r#"{"models":[
                    {"name":"qwen3.5:9b","model":"qwen3.5:9b","size":6594474711,"digest":"64","details":{"parent_model":"",
                     "format":"gguf","family":"qwen35","families":["qwen35"],"parameter_size":"9.7B","quantization_level":"Q4_K_M"}},
                    {"name":"gemma4:12b","size":0,"details":{"parameter_size":"","quantization_level":"unknown"}},
                    {"name":"nomic-embed-text:latest","size":274302450,"capabilities":["embedding"]},
                    {"model":"without a name"}]}"#,
            ),
        ]);
        let e = identify(port);
        assert_eq!((e.kind, e.version.as_deref(), e.chats), (Kind::Ollama, Some("0.21.3"), true));
        assert_eq!(names(&e), ["qwen3.5:9b", "gemma4:12b"]);
        let m = &e.models[0];
        let said = (m.size, m.params.as_deref(), m.quant.as_deref());
        assert_eq!(said, (Some(6594474711.0), Some("9.7B"), Some("Q4_K_M")));
        // What it doesn't say isn't made up.
        assert_eq!(e.models[1], Model { name: "gemma4:12b".into(), ..Model::default() });
        let on = &e.loaded[0];
        assert_eq!((on.size, on.vram, on.context), (Some(7e9), Some(5e9), Some(8192)));
        assert!(latency(&port.into(), e.kind).unwrap() >= 0.0);
    }

    #[test]
    fn recognizes_llama_cpp_lm_studio_and_the_others() {
        let llama = server(&[
            (
                "/props",
                r#"{"default_generation_settings":{"n_ctx":4096},"model_path":"C:\\m\\SmolLM2.gguf","build_info":"b13368"}"#,
            ),
            ("/v1/models", r#"{"data":[{"id":"SmolLM2.gguf","meta":{"size":144000000}}]}"#),
        ]);
        let e = identify(llama);
        assert_eq!((e.kind, e.loaded[0].name.as_str(), e.loaded[0].context), (Kind::Llama, "SmolLM2.gguf", Some(4096)));
        assert_eq!(e.loaded[0].size, Some(1.44e8));
        let studio = server(&[(
            "/api/v0/models",
            r#"{"data":[{"id":"a","state":"loaded","loaded_context_length":2048},{"id":"b","state":"not-loaded"}]}"#,
        )]);
        let e = identify(studio);
        assert_eq!((e.kind, e.loaded.len(), e.models.len()), (Kind::Lmstudio, 1, 2));
        assert_eq!(identify(server(&[("/v1/models", r#"{"data":[{"id":"x"}]}"#)])).kind, Kind::Openai);
        assert_eq!(
            identify(server(&[("/system_stats", r#"{"system":{"comfyui_version":"0.9.1"}}"#)])).kind,
            Kind::Comfyui
        );
        let other = identify(server(&[("/", "hello")]));
        assert_eq!((other.kind, other.healthy, other.chats), (Kind::Other, false, false));
        assert_eq!(latency(&1.into(), Kind::Other), None);
    }

    #[test]
    fn reads_the_list_of_lm_studio_with_the_copies_that_are_open() {
        // From the documentation of LM Studio.
        let studio = server(&[
            (
                "/api/v1/models",
                r#"{"models":[
                {"type":"llm","publisher":"google","key":"google/gemma-4-26b-a4b","display_name":"Gemma 4 26B A4B",
                 "architecture":"gemma4","quantization":{"name":"Q4_K_M","bits_per_weight":4},"size_bytes":17990911801,
                 "params_string":"26B-A4B","loaded_instances":[{"id":"google/gemma-4-26b-a4b:2","config":{"context_length":4096}}],
                 "max_context_length":262144,"format":"gguf"},
                {"type":"llm","publisher":"deepseek","key":"deepseek-r1","quantization":null,"size_bytes":40492610355,
                 "params_string":null,"loaded_instances":[],"max_context_length":131072},
                {"type":"embedding","key":"text-embedding-nomic","quantization":{"name":"F16"},"size_bytes":274290560,
                 "params_string":null,"loaded_instances":[],"max_context_length":2048}]}"#,
            ),
            ("*", r#"{"error":"Unexpected endpoint or method."}"#),
        ]);
        let e = identify(studio);
        // A model that only turns text into numbers can't talk.
        assert_eq!((e.kind, names(&e)), (Kind::Lmstudio, vec!["google/gemma-4-26b-a4b", "deepseek-r1"]));
        let m = &e.models[0];
        let said = (m.size, m.params.as_deref(), m.quant.as_deref(), m.context);
        assert_eq!(said, (Some(17990911801.0), Some("26B-A4B"), Some("Q4_K_M"), Some(262_144)));
        assert_eq!((e.loaded.len(), e.loaded[0].context), (1, Some(4096)));
        // It frees one copy, by the name of the copy.
        assert_eq!(
            letting_go(e.kind, &e.loaded),
            [("/api/v1/models/unload", r#"{"instance_id":"google/gemma-4-26b-a4b:2"}"#.to_string())]
        );
    }

    #[test]
    fn tells_the_servers_that_speak_like_openai_apart() {
        let gpt4all =
            server(&[("/v1/models", r#"{"object":"list","data":[{"id":"Llama 3 8B","owned_by":"humanity"}]}"#)]);
        assert_eq!(identify(gpt4all).kind, Kind::Gpt4all);
        let vllm = server(&[
            ("/v1/models", r#"{"data":[{"id":"Qwen/Qwen3-8B","owned_by":"vllm","max_model_len":32768}]}"#),
            ("/version", r#"{"version":"0.11.0"}"#),
        ]);
        let e = identify(vllm);
        assert_eq!((e.kind, e.version.as_deref(), e.models[0].context), (Kind::Vllm, Some("0.11.0"), Some(32_768)));
        // Jan also lists what it only passes on to an online service.
        let e = identify(server(&[(
            "/v1/models",
            r#"{"data":[{"id":"Jan-v3-4B","owned_by":"llama.cpp"},{"id":"gpt-5","owned_by":"remote"}]}"#,
        )]));
        assert_eq!((e.kind, names(&e)), (Kind::Openai, vec!["Jan-v3-4B"]));
    }

    #[test]
    fn the_address_and_the_key_of_the_person_go_in_every_question() {
        let port = server(&[("/api/oai/models", r#"{"data":[{"id":"m"}]}"#)]);
        let at = Place { api: "/api/oai".into(), ..port.into() };
        assert_eq!(names(&super::identify(&at)), ["m"]);
        assert_eq!(super::identify(&port.into()).kind, Kind::Other);
    }

    #[test]
    fn programs_that_answer_for_others_are_not_mixed_up() {
        // LM Studio says 200 to any page, with an error inside.
        let studio = server(&[
            ("/api/v0/models", r#"{"data":[{"id":"a","state":"loaded","loaded_context_length":2048}]}"#),
            ("/v1/models", r#"{"data":[{"id":"a"}]}"#),
            ("*", r#"{"error":"Unexpected endpoint or method. (GET /api/ps)"}"#),
        ]);
        let e = identify(studio);
        assert_eq!((e.kind, e.models.len(), e.chats), (Kind::Lmstudio, 1, true));
        // KoboldCpp imitates the pages of Ollama and of llama.cpp.
        let kobold = server(&[
            ("/api/ps", r#"{"models":[{"name":"koboldcpp/x","size":1}]}"#),
            ("/api/tags", r#"{"models":[{"name":"koboldcpp/x"}]}"#),
            ("/api/version", r#"{"version":"0.7.0"}"#),
            ("/props", r#"{"default_generation_settings":{"n_ctx":4096}}"#),
            ("/api/extra/version", r#"{"result":"KoboldCpp","version":"1.98"}"#),
            ("/api/v1/model", r#"{"result":"koboldcpp/x"}"#),
            ("/api/extra/true_max_context_length", r#"{"value":8192}"#),
            ("/v1/models", r#"{"data":[{"id":"koboldcpp/x","owned_by":"koboldcpp"}]}"#),
        ]);
        let e = identify(kobold);
        assert_eq!((e.kind, e.version.as_deref(), names(&e)), (Kind::Koboldcpp, Some("1.98"), vec!["koboldcpp/x"]));
        assert_eq!((e.loaded[0].name.as_str(), e.loaded[0].context), ("koboldcpp/x", Some(8192)));
        // Open without a model, it has nothing to talk to.
        let empty = server(&[
            ("/api/extra/version", r#"{"result":"KoboldCpp","version":"1.98"}"#),
            ("/api/v1/model", r#"{"result":"inactive"}"#),
            ("/v1/models", r#"{"data":[{"id":"inactive","owned_by":"koboldcpp"}]}"#),
        ]);
        let e = identify(empty);
        assert!(e.loaded.is_empty() && e.models.is_empty(), "{e:?}");
    }

    #[test]
    fn recognizes_the_programs_of_the_community() {
        let textgen = server(&[
            (
                "/v1/internal/model/info",
                r#"{"model_name":"Qwen3-8B-Q4_K_M.gguf","lora_names":[],"loader":"llama.cpp"}"#,
            ),
            ("/v1/models", r#"{"data":[{"id":"Qwen3-8B-Q4_K_M.gguf"},{"id":"other"}]}"#),
        ]);
        let e = identify(textgen);
        assert_eq!((e.kind, e.loaded.len(), e.models.len(), e.chats), (Kind::Textgen, 1, 2, true));
        // Without a model, it says the word "None".
        let empty = server(&[("/v1/internal/model/info", r#"{"model_name":"None","lora_names":[],"loader":null}"#)]);
        assert_eq!((identify(empty).kind, identify(empty).loaded.len()), (Kind::Textgen, 0));
        let lemonade = server(&[
            ("/api/ps", r#"{"models":[]}"#),
            (
                "/v1/health",
                r#"{"status":"ok","version":"2026.52.0","all_models_loaded":[{"model_name":"Qwen3-0.6B-GGUF","device":"gpu","memory_used_bytes":5521346560,"max_context_window":40960}]}"#,
            ),
            ("/v1/models", r#"{"data":[{"id":"Qwen3-0.6B-GGUF"}]}"#),
        ]);
        let e = identify(lemonade);
        assert_eq!((e.kind, e.version.as_deref(), e.chats), (Kind::Lemonade, Some("2026.52.0"), true));
        assert_eq!((e.loaded[0].size, e.loaded[0].context), (Some(5521346560.0), Some(40960)));
        let e = identify(server(&[("/api/v1/app/version", r#"{"version":"6.4.0"}"#)]));
        assert_eq!((e.kind, e.version.as_deref(), e.chats), (Kind::Invokeai, Some("6.4.0"), false));
        let e = identify(server(&[("/version", r#"{"agent":"SillyTavern:1.14.0:Cohee#1207","pkgVersion":"1.14.0"}"#)]));
        assert_eq!((e.kind, e.version.as_deref(), e.healthy), (Kind::Sillytavern, Some("1.14.0"), true));
    }

    #[test]
    fn tells_what_comfyui_is_doing() {
        let comfy = server(&[
            ("/system_stats", r#"{"system":{"comfyui_version":"0.9.1"}}"#),
            ("/queue", r#"{"queue_running":[[0,"a"]],"queue_pending":[[1,"b"],[2,"c"]]}"#),
        ]);
        assert_eq!(identify(comfy).queue, Some([1, 2]));
        // An older version without that page: nothing is made up.
        assert_eq!(identify(server(&[("/system_stats", r#"{"system":{}}"#)])).queue, None);
    }

    #[test]
    fn asks_each_program_to_let_go_of_the_memory_in_its_own_way() {
        let l = |name: &str| Loaded { name: name.into(), ..Default::default() };
        let on = [l("qwen3:4b"), l("gemma2:9b")];
        assert_eq!(
            letting_go(Kind::Ollama, &on),
            [
                ("/api/generate", r#"{"keep_alive":0,"model":"qwen3:4b"}"#.to_string()),
                ("/api/generate", r#"{"keep_alive":0,"model":"gemma2:9b"}"#.to_string()),
            ]
        );
        assert_eq!(
            letting_go(Kind::Lmstudio, &on[..1]),
            [("/api/v1/models/unload", r#"{"instance_id":"qwen3:4b"}"#.to_string())]
        );
        assert_eq!(letting_go(Kind::Comfyui, &[])[0].0, "/free");
        assert_eq!(letting_go(Kind::Textgen, &on[..1])[0].0, "/v1/internal/model/unload");
        assert_eq!(letting_go(Kind::Lemonade, &on[..1])[0].0, "/v1/unload");
        assert_eq!(letting_go(Kind::Webui, &on[..1])[0].0, "/sdapi/v1/unload-checkpoint");
        // Nothing loaded, nothing to ask. And the others have no such page.
        assert!(letting_go(Kind::Ollama, &[]).is_empty() && letting_go(Kind::Koboldcpp, &on).is_empty());
        let ctx = Ctx::new(crate::core::paths::Paths::at(crate::core::paths::temp_dir("ai-free")));
        let comfy = server(&[("/system_stats", r#"{"system":{"comfyui_version":"1"}}"#), ("/free", "")]);
        free(&ctx, Port { port: comfy }).unwrap();
        // It refuses: the person has to know.
        let old = server(&[("/system_stats", r#"{"system":{"comfyui_version":"1"}}"#)]);
        assert!(free(&ctx, Port { port: old }).is_err());
    }

    #[test]
    fn the_port_of_ollama_is_the_one_of_its_server() {
        // Ollama also opens a port for each model that it runs, with the same program.
        let l = |port: u16, pid: u32| ip::Listener { port, pid, open: false };
        let open = [l(53_211, 7), l(11_500, 7), l(80, 4)];
        let mine = |pid: u32| pid == 7;
        assert_eq!(server_of(&open, 11_434, mine, |p| p == 11_500), Some(11_500));
        assert_eq!(server_of(&open, 11_434, mine, |_| false), None);
        // From Docker or from the Linux of Windows, the port belongs to another program.
        assert_eq!(server_of(&[l(53_211, 7), l(11_434, 9)], 11_434, mine, |_| true), Some(11_434));
        assert_eq!(server_of(&[l(80, 4)], 11_434, mine, |_| true), None);
    }

    #[test]
    fn a_server_only_for_this_pc_is_not_exposed() {
        let port = server(&[("/v1/models", r#"{"data":[]}"#)]);
        let ctx = Ctx::new(crate::core::paths::Paths::at(crate::core::paths::temp_dir("ai-ports")));
        settings::save(&ctx, settings::Patch { ports: Some(vec![port]), ..Default::default() }).unwrap();
        let a = audit(&ctx, ()).unwrap();
        assert!(a.checked.contains(&port) && a.checked.contains(&11434));
        assert!(a.rows.iter().filter(|r| r.port == port).all(|r| r.reach == Reach::Local && r.advice.is_none()));
        let e = endpoints(&ctx, ()).unwrap();
        assert_eq!(e.iter().find(|e| e.port == port).map(|e| e.kind), Some(Kind::Openai));
    }
}
