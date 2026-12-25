//! Servers of AI programs on this PC: who answers in each port, what they have loaded and whether other devices of the
//! network can reach them. Nothing here leaves the PC: the questions go only to 127.0.0.1.

use super::programs::{self, KNOWN};
use super::settings;
use crate::core::sys::firewall::{self, Access, Look};
use crate::core::{ip, local, win, ApiError, Ctx, Res};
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
    /// Answers like the OpenAI API, but doesn't say which program it is.
    Openai,
    Other,
}

impl Kind {
    /// Understands `/v1/chat/completions`.
    pub fn chats(self) -> bool {
        matches!(
            self,
            Self::Ollama
                | Self::Lmstudio
                | Self::Llama
                | Self::Koboldcpp
                | Self::Textgen
                | Self::Lemonade
                | Self::Openai
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Loaded {
    pub name: String,
    /// Bytes in total and on the card, when the server says.
    pub size: Option<f64>,
    pub vram: Option<f64>,
    pub context: Option<u64>,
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
    pub models: Vec<String>,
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
    server_of(&ip::listeners(), is, |port| ask(port, "/api/version").is_some_and(|v| v["version"].is_string()))
}

/// Ollama opens another port, with the same program, for each model that it runs. Only the one of its server says a version.
fn server_of(open: &[ip::Listener], is: impl Fn(u32) -> bool, answers: impl Fn(u16) -> bool) -> Option<u16> {
    let usual = open.iter().filter(|l| l.port == 11434);
    usual.chain(open.iter().filter(|l| l.port != 11434 && is(l.pid))).map(|l| l.port).find(|p| answers(*p))
}

fn ask(port: u16, path: &str) -> Option<Value> {
    let (status, text) = local::get(port, path, WAIT).ok()?;
    (status == 200).then(|| serde_json::from_str(&text).ok()).flatten()
}

fn names(v: &Value, list: &str, key: &str) -> Vec<String> {
    let items = v[list].as_array().map(Vec::as_slice).unwrap_or_default();
    items.iter().filter_map(|m| m[key].as_str()).map(str::to_string).collect()
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string).filter(|s| !s.is_empty())
}

/// Models that Ollama runs on this PC. It also lists models of its online service, which receive everything that the
/// person writes: those stay out.
pub fn ollama_models(port: u16) -> Vec<String> {
    let tags = ask(port, "/api/tags").unwrap_or_default();
    let all = tags["models"].as_array().map(Vec::as_slice).unwrap_or_default();
    all.iter()
        .filter(|m| text(&m["remote_host"]).is_none())
        .filter_map(|m| text(&m["name"]))
        .filter(|n| !online(n))
        .collect()
}

/// Same rule as Ollama's: the tag is "cloud" or ends with "-cloud".
fn online(model: &str) -> bool {
    let tag = model.rsplit_once(':').map_or("", |(_, t)| t).trim().to_lowercase();
    tag == "cloud" || (!tag.contains('/') && tag.ends_with("-cloud"))
}

/// What a server is, by the pages that only it has. The order matters: KoboldCpp also answers as Ollama and as llama.cpp,
/// and LM Studio answers any page, with an error inside.
fn identify(port: u16) -> Endpoint {
    let e = |kind: Kind| Endpoint {
        port,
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
    };
    if let Some(v) = ask(port, "/api/extra/version").filter(|v| v["result"] == "KoboldCpp") {
        let model = ask(port, "/api/v1/model").and_then(|m| text(&m["result"]));
        return Endpoint {
            version: text(&v["version"]),
            loaded: model.iter().map(|m| Loaded { name: m.clone(), ..Default::default() }).collect(),
            models: model.into_iter().collect(),
            ..e(Kind::Koboldcpp)
        };
    }
    // It also answers as Ollama.
    if let Some(v) = ask(port, "/v1/health").filter(|v| v["all_models_loaded"].is_array()) {
        let loaded = v["all_models_loaded"].as_array().map(Vec::as_slice).unwrap_or_default();
        return Endpoint {
            version: text(&v["version"]),
            loaded: loaded
                .iter()
                .map(|m| Loaded {
                    name: text(&m["model_name"]).unwrap_or_default(),
                    size: m["memory_used_bytes"].as_f64(),
                    vram: None,
                    context: m["max_context_window"].as_u64(),
                })
                .collect(),
            models: names(&ask(port, "/v1/models").unwrap_or_default(), "data", "id"),
            ..e(Kind::Lemonade)
        };
    }
    if let Some(ps) = ask(port, "/api/ps").filter(|v| v["models"].is_array()) {
        let loaded = ps["models"].as_array().map(Vec::as_slice).unwrap_or_default();
        return Endpoint {
            version: ask(port, "/api/version").and_then(|v| text(&v["version"])),
            loaded: loaded
                .iter()
                .map(|m| Loaded {
                    name: text(&m["name"]).unwrap_or_default(),
                    size: m["size"].as_f64(),
                    vram: m["size_vram"].as_f64(),
                    context: m["context_length"].as_u64(),
                })
                .collect(),
            models: ollama_models(port),
            ..e(Kind::Ollama)
        };
    }
    if let Some(p) =
        ask(port, "/props").filter(|p| !p["default_generation_settings"].is_null() || !p["build_info"].is_null())
    {
        let models = ask(port, "/v1/models").unwrap_or_default();
        let ids = names(&models, "data", "id");
        let path = text(&p["model_path"]).filter(|p| p != "none");
        let name = text(&p["model_alias"]).or(path).or(ids.first().cloned());
        return Endpoint {
            version: text(&p["build_info"]),
            loaded: name
                .map(|name| Loaded {
                    name: name.rsplit(['/', '\\']).next().unwrap_or_default().to_string(),
                    size: models["data"][0]["meta"]["size"].as_f64(),
                    vram: None,
                    context: p["default_generation_settings"]["n_ctx"].as_u64(),
                })
                .into_iter()
                .collect(),
            models: ids,
            ..e(Kind::Llama)
        };
    }
    if let Some(v) = ask(port, "/system_stats").filter(|v| !v["system"].is_null()) {
        let queue = ask(port, "/queue")
            .and_then(|q| Some([q["queue_running"].as_array()?.len(), q["queue_pending"].as_array()?.len()]));
        return Endpoint { version: text(&v["system"]["comfyui_version"]), queue, ..e(Kind::Comfyui) };
    }
    if let Some(v) = ask(port, "/v1/internal/model/info").filter(|v| v["model_name"].is_string()) {
        // Without a model, it says the word "None".
        let name = text(&v["model_name"]).filter(|n| n != "None");
        return Endpoint {
            loaded: name.map(|name| Loaded { name, ..Default::default() }).into_iter().collect(),
            models: names(&ask(port, "/v1/models").unwrap_or_default(), "data", "id"),
            ..e(Kind::Textgen)
        };
    }
    if let Some(v) = ask(port, "/api/v1/app/version").filter(|v| v["version"].is_string()) {
        return Endpoint { version: text(&v["version"]), ..e(Kind::Invokeai) };
    }
    if let Some(v) = ask(port, "/version").filter(|v| v["agent"].as_str().is_some_and(|a| a.starts_with("SillyTavern")))
    {
        return Endpoint { version: text(&v["pkgVersion"]), ..e(Kind::Sillytavern) };
    }
    if let Some(v) = ask(port, "/api/v0/models").filter(|v| v["data"].is_array()) {
        let items = v["data"].as_array().cloned().unwrap_or_default();
        let on = items.iter().filter(|m| m["state"] == "loaded");
        return Endpoint {
            loaded: on
                .map(|m| Loaded {
                    name: text(&m["id"]).unwrap_or_default(),
                    context: m["loaded_context_length"].as_u64().or(m["max_context_length"].as_u64()),
                    ..Default::default()
                })
                .collect(),
            models: names(&v, "data", "id"),
            ..e(Kind::Lmstudio)
        };
    }
    if ask(port, "/sdapi/v1/progress?skip_current_image=true").is_some_and(|v| !v["progress"].is_null()) {
        let model = ask(port, "/sdapi/v1/options").and_then(|v| text(&v["sd_model_checkpoint"]));
        let loaded = model.map(|name| Loaded { name, ..Default::default() });
        return Endpoint { loaded: loaded.into_iter().collect(), ..e(Kind::Webui) };
    }
    if let Some(v) = ask(port, "/api/config").filter(|v| v["name"].as_str().is_some_and(|n| n.contains("Open WebUI"))) {
        return Endpoint { version: text(&v["version"]), ..e(Kind::Openwebui) };
    }
    if let Some(v) = ask(port, "/v1/models").filter(|v| v["data"].is_array()) {
        return Endpoint { models: names(&v, "data", "id"), ..e(Kind::Openai) };
    }
    Endpoint { healthy: false, ..e(Kind::Other) }
}

/// What the server says about the model that is answering.
pub fn loaded(port: u16, model: &str) -> Option<Loaded> {
    let e = identify(port);
    let i = e.loaded.iter().position(|l| l.name == model).or((e.loaded.len() == 1).then_some(0))?;
    e.loaded.into_iter().nth(i)
}

/// What to ask so that a program takes its models out of the memory and stays open. Empty = it has no way, or nothing to free.
fn letting_go(kind: Kind, loaded: &[Loaded]) -> Vec<(&'static str, String)> {
    let each = |path: &'static str, body: &dyn Fn(&str) -> Value| -> Vec<(&'static str, String)> {
        loaded.iter().map(|l| (path, body(&l.name).to_string())).collect()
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
    let e = identify(a.port);
    for (path, body) in letting_go(e.kind, &e.loaded) {
        let answer = local::Call::post(a.port, path, &body, Duration::from_secs(30)).send()?;
        if answer.status != 200 {
            return Err(ApiError::new(msg::local_refused(answer.status)));
        }
        // Closing the connection before the end could cancel it.
        answer.text()?;
    }
    Ok(())
}

/// Time of a complete question and answer, in milliseconds.
fn latency(port: u16, kind: Kind) -> Option<f64> {
    let path = match kind {
        Kind::Ollama => "/api/version",
        Kind::Llama => "/health",
        Kind::Other => return None,
        _ => "/v1/models",
    };
    let t = Instant::now();
    local::get(port, path, WAIT).ok().map(|_| t.elapsed().as_secs_f64() * 1000.0)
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
    let found = std::thread::scope(|s| {
        let asked: Vec<_> = open
            .into_iter()
            .map(|(port, pid)| {
                s.spawn(move || {
                    let mut e = identify(port);
                    e.frees = !letting_go(e.kind, &e.loaded).is_empty();
                    e.latency = latency(port, e.kind);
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
        // SD.Next answers in the same way.
        Kind::Webui | Kind::Openai | Kind::Other => return None,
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
        Kind::Openai => msg::ai_kind_openai(),
        Kind::Other => msg::ai_kind_other(),
    }
}

#[cfg(test)]
pub mod sample {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A server that answers these pages and says 404 to the others. The page "*" answers in place of that 404.
    pub fn server(pages: &'static [(&'static str, &'static str)]) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { break };
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                let path = head.split_whitespace().nth(1).unwrap_or_default();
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

    #[test]
    fn recognizes_ollama_and_what_it_has_loaded() {
        let port = server(&[
            (
                "/api/ps",
                r#"{"models":[{"name":"qwen3.5:9b","size":7000000000,"size_vram":5000000000,"context_length":8192}]}"#,
            ),
            ("/api/version", r#"{"version":"0.21.3"}"#),
            ("/api/tags", r#"{"models":[{"name":"qwen3.5:9b"},{"name":"gemma4:12b"}]}"#),
        ]);
        let e = identify(port);
        assert_eq!((e.kind, e.version.as_deref(), e.chats), (Kind::Ollama, Some("0.21.3"), true));
        assert_eq!(e.models, ["qwen3.5:9b", "gemma4:12b"]);
        let on = &e.loaded[0];
        assert_eq!((on.size, on.vram, on.context), (Some(7e9), Some(5e9), Some(8192)));
        assert!(latency(port, e.kind).unwrap() >= 0.0);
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
        assert_eq!(latency(1, Kind::Other), None);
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
        ]);
        let e = identify(kobold);
        assert_eq!((e.kind, e.version.as_deref()), (Kind::Koboldcpp, Some("1.98")));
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
        assert_eq!(server_of(&open, mine, |p| p == 11_500), Some(11_500));
        assert_eq!(server_of(&open, mine, |_| false), None);
        // From Docker or from the Linux of Windows, the port belongs to another program.
        assert_eq!(server_of(&[l(53_211, 7), l(11_434, 9)], mine, |_| true), Some(11_434));
        assert_eq!(server_of(&[l(80, 4)], mine, |_| true), None);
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
