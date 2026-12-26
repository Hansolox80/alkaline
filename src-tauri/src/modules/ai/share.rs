//! The program that runs the models, for the other devices of the house: a chat page for the phone, opened by QR code, and
//! the same address for programs of another PC. It starts turned off, serves only the local network and only whoever has the
//! code.
//!
//! The program itself keeps answering only this PC. What goes out passes through here, and only what is on the list below.

use super::chat::with_system;
use super::ports::{Kind, Model};
use super::talk::{self, Message, Piece, Server};
use super::{runtime, server, settings};
use crate::core::httpd::{self, Reply, Request, Response};
use crate::core::lan::{self, Address};
use crate::core::local::Call;
use crate::core::rollback::Change;
use crate::core::sys::firewall::Access;
use crate::core::{web, win, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::Cell;
use std::io::{ErrorKind, Write};
use std::net::{IpAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

pub const MODULE: &str = "ai_share";
const PAGE: &str = include_str!("share.html");
/// Enough for a whole book, and small enough for nobody to fill the memory with requests.
const MAX_BODY: usize = 2 << 20;
/// A long conversation on a slow CPU takes minutes before the first word.
const SILENCE: Duration = Duration::from_secs(900);
/// Who answers now, and every model that it offers.
type Host = Option<(Server, Vec<Model>)>;
/// What a program of another PC can ask, as in the OpenAI API.
const API: [(&str, &str); 5] = [
    ("GET", "/health"),
    ("GET", "/v1/models"),
    ("POST", "/v1/chat/completions"),
    ("POST", "/v1/completions"),
    ("POST", "/v1/embeddings"),
];

struct Running {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

static RUN: Mutex<Option<Running>> = Mutex::new(None);
static GUESTS: Mutex<Vec<Guest>> = Mutex::new(vec![]);

/// A device that used the model since the sharing was turned on.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Guest {
    pub ip: String,
    pub device: Text,
    pub last: u64,
    pub questions: u32,
}

#[derive(Serialize)]
pub struct Status {
    pub on: bool,
    pub port: u16,
    /// Password for programs. `null` = turned off.
    pub key: Option<String>,
    pub addresses: Vec<Address>,
    pub guests: Vec<Guest>,
    /// `null` = turned off, or Windows didn't say.
    pub firewall: Option<Access>,
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let s = settings::read(ctx).share;
    let on = RUN.lock().is_some();
    Ok(Status {
        on,
        port: s.port,
        addresses: if on { lan::addresses(s.port, &s.code) } else { vec![] },
        firewall: on.then(|| lan::firewall_now(s.port, false)).flatten(),
        key: on.then_some(s.code),
        guests: GUESTS.lock().clone(),
    })
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Args {
    pub on: Option<bool>,
    pub port: Option<u16>,
    /// A new code: whoever had the old one has to scan again.
    pub renew: bool,
}

pub fn set(ctx: &Arc<Ctx>, a: Args) -> Res<Status> {
    let now = settings::read(ctx);
    if let Some(port) = a.port {
        if port < 1024 {
            return Err(ApiError::invalid(msg::remote_bad_port()));
        }
        if port == now.server.port {
            return Err(ApiError::invalid(msg::ai_share_same_port(port)));
        }
    }
    if a.renew || (a.on == Some(true) && now.share.code.is_empty()) {
        let code = lan::new_code()?;
        settings::update(ctx, |s| s.share.code = code)?;
    }
    let old = RUN.lock().as_ref().map(|r| r.port);
    let port = a.port.unwrap_or(now.share.port);
    match (a.on.unwrap_or(old.is_some()), old) {
        // The new port has to work before it's saved.
        (true, _) if old != Some(port) => {
            // The other devices may ask at any time, with the window closed too.
            server::keep(ctx, ())?;
            stop();
            if let Err(e) = open(ctx, port) {
                if let Some(old) = old {
                    let _ = open(ctx, old);
                }
                return Err(e);
            }
        }
        (false, Some(_)) => stop(),
        _ => {}
    }
    settings::update(ctx, |s| s.share.port = port)?;
    status(ctx, ())
}

/// Creates the rule in Windows Firewall. It shows up in "Restore" and can be undone.
pub fn allow(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    ctx.require_admin(msg::ai_share_admin())?;
    let exe = std::env::current_exe()?.to_string_lossy().into_owned();
    ctx.rollback.apply(MODULE, msg::ai_share_firewall(), Change::firewall(&exe)?)?;
    lan::firewall_now(settings::read(ctx).share.port, true);
    status(ctx, ())
}

fn open(ctx: &Arc<Ctx>, port: u16) -> Res<()> {
    let mut run = RUN.lock();
    let l = lan::listen(port)?;
    GUESTS.lock().clear();
    let stop = Arc::new(AtomicBool::new(false));
    let (ctx, end, s) = (ctx.clone(), stop.clone(), stop.clone());
    let thread = std::thread::Builder::new()
        .name("ai-share".into())
        .spawn(move || httpd::serve(l, s, MAX_BODY, move |r, s| answer(&ctx, &r, s, &end, &|| runtime::ready(&ctx))))?;
    *run = Some(Running { port, stop, thread });
    Ok(())
}

/// Turns it off and cuts the answers in progress.
pub fn stop() {
    let running = RUN.lock().take();
    if let Some(r) = running {
        r.stop.store(true, Ordering::Relaxed);
        let _ = r.thread.join();
    }
}

fn refuse(status: u16, kind: &str, message: Text) -> Reply {
    let body = json!({ "error": { "message": message, "type": kind, "code": status } });
    web::reply(Response { status, ..Response::json(body.to_string()) })
}

/// `host` = who can answer, looked up only when the question needs it.
fn answer(ctx: &Arc<Ctx>, r: &Request, s: &TcpStream, stop: &AtomicBool, host: &dyn Fn() -> Host) -> Reply {
    let Ok(peer) = s.peer_addr() else { return refuse(400, "invalid", msg::ai_share_neighbors()) };
    if !lan::is_neighbor(peer.ip()) {
        return refuse(403, "network", msg::ai_share_neighbors());
    }
    let ask = (r.method.as_str(), r.path.as_str());
    match ask {
        ("GET", "/") => return web::page(PAGE, &web::words("chat_")),
        ("GET", "/icon.png") => return web::icon(),
        _ => {}
    }
    let given = r.headers.get("authorization").and_then(|h| h.strip_prefix("Bearer ")).unwrap_or_default().to_string();
    let valid = || lan::same_code(given.trim(), &settings::read(ctx).share.code);
    if !valid() {
        return refuse(401, "code", msg::ai_share_code());
    }
    // It ends with the sharing, with the code and with whoever asked.
    let quit = || stop.load(Ordering::Relaxed) || !valid() || left(s);
    if ask == ("GET", "/state") {
        let to = host();
        let state = json!({ "ready": to.is_some(), "model": to.and_then(|h| h.0.model) });
        return web::reply(Response::json(state.to_string()));
    }
    if ask != ("POST", "/chat") && !API.contains(&ask) {
        return refuse(404, "path", msg::ai_share_path());
    }
    let Some((to, models)) = host() else { return refuse(503, "off", msg::ai_share_off()) };
    if r.method == "POST" {
        remember(peer.ip(), web::device(r.headers.get("user-agent").map_or("", String::as_str)));
    }
    if ask == ("POST", "/chat") {
        return talk(ctx, r, s, &to, &quit);
    }
    // The server of alkaline has one model, whatever name comes in the question.
    if to.kind == Kind::Llama {
        return forward(r, s, &to, &r.path, &r.body, &quit);
    }
    match ask {
        ("GET", "/health") => web::reply(Response::json(r#"{"status":"ok"}"#.into())),
        // Its own list may have models of an online service, paid by the person or that keep what is written.
        ("GET", _) => {
            let data: Vec<Value> = models.iter().map(|m| json!({ "id": m.name, "object": "model" })).collect();
            web::reply(Response::json(json!({ "object": "list", "data": data }).to_string()))
        }
        _ => {
            let Ok(mut body) = serde_json::from_slice::<Value>(&r.body) else {
                return refuse(400, "invalid", msg::ai_empty_question());
            };
            let wanted = body["model"].as_str().filter(|m| !m.is_empty()).map(str::to_string).or(to.model.clone());
            let Some(m) = wanted.filter(|w| models.iter().any(|m| m.name == *w)) else {
                return refuse(404, "model_not_found", msg::ai_share_model());
            };
            let Some(b) = body.as_object_mut() else { return refuse(400, "invalid", msg::ai_empty_question()) };
            b.insert("model".into(), m.into());
            let path = to.at.page(r.path.trim_start_matches("/v1"));
            forward(r, s, &to, &path, body.to_string().as_bytes(), &quit)
        }
    }
}

fn remember(ip: IpAddr, device: Text) {
    let ip = ip.to_string();
    let mut all = GUESTS.lock();
    let before = all.iter().position(|g| g.ip == ip && g.device == device).map(|i| all.remove(i).questions);
    all.insert(0, Guest { ip, device, last: win::now_ms(), questions: before.unwrap_or(0) + 1 });
    all.truncate(20);
}

/// Has the other side closed the connection?
fn left(s: &TcpStream) -> bool {
    if s.set_nonblocking(true).is_err() {
        return true;
    }
    let end = match s.peek(&mut [0]) {
        Ok(n) => n == 0,
        Err(e) => e.kind() != ErrorKind::WouldBlock,
    };
    let _ = s.set_nonblocking(false);
    end
}

/// Starts an answer whose size nobody knows yet: it ends when the connection closes.
fn begin(mut s: &TcpStream, status: u16, kind: &str) -> std::io::Result<()> {
    let reason = if status == 200 { "OK" } else { "Error" };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {kind}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\r\n"
    );
    s.write_all(head.as_bytes())
}

/// The chat page: one JSON per line, with the same choices of the chat on the PC.
fn talk(ctx: &Arc<Ctx>, r: &Request, mut s: &TcpStream, to: &talk::Server, quit: &dyn Fn() -> bool) -> Reply {
    let Ok(messages) = serde_json::from_slice::<Vec<Message>>(&r.body) else {
        return refuse(400, "invalid", msg::ai_empty_question());
    };
    if begin(s, 200, "application/x-ndjson").is_err() {
        return Reply::Taken;
    }
    let lost = Cell::new(false);
    let mut send = |v: serde_json::Value| lost.set(lost.get() || writeln!(s, "{v}").is_err());
    let sampling = settings::read(ctx).sampling;
    let messages = with_system(&sampling, messages);
    let end = talk::ask(to, &messages, &sampling, &|| lost.get() || quit(), &mut |piece, _| match piece {
        Piece::Text(t) => send(json!({ "text": t })),
        Piece::Thinking(t) => send(json!({ "thinking": t })),
        Piece::Reading(done, total) => send(json!({ "reading": [done, total] })),
    });
    send(match end {
        Ok(stats) => json!({ "stats": stats }),
        Err(e) => json!({ "error": e.message }),
    });
    let _ = s.shutdown(std::net::Shutdown::Write);
    Reply::Taken
}

/// Passes the question to the program and the answer back, as each piece arrives.
fn forward(r: &Request, mut s: &TcpStream, to: &Server, path: &str, body: &[u8], quit: &dyn Fn() -> bool) -> Reply {
    let call = Call { method: &r.method, body, cancelled: quit, ..Call::get(&to.at, path, SILENCE) };
    match call.send() {
        Ok(mut a) => {
            if begin(s, a.status, &a.kind).is_ok() {
                let _ = std::io::copy(&mut a, &mut s);
                let _ = s.shutdown(std::net::Shutdown::Write);
            }
            Reply::Taken
        }
        Err(e) => refuse(502, "server", e.message),
    }
}

#[cfg(test)]
mod tests {
    use super::super::engine;
    use super::*;
    use crate::core::local::sample::server as program;
    use crate::core::paths::{temp_dir, Paths};
    use std::io::Read;
    use std::net::TcpListener;

    /// The sharing with a pretended model, and one request to it.
    struct House {
        ctx: Arc<Ctx>,
        port: u16,
        stop: Arc<AtomicBool>,
    }

    impl House {
        fn new(tag: &str, model: Option<u16>) -> Self {
            Self::with(tag, model.map(|port| (Server::own(port, "m"), vec![])))
        }

        fn with(tag: &str, host: Host) -> Self {
            let ctx = Ctx::new(Paths::at(temp_dir(tag)));
            settings::update(&ctx, |s| s.share.code = "secret".into()).unwrap();
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            let stop = Arc::new(AtomicBool::new(false));
            let (c, s, end) = (ctx.clone(), stop.clone(), stop.clone());
            std::thread::spawn(move || {
                httpd::serve(l, s, MAX_BODY, move |r, s| answer(&c, &r, s, &end, &|| host.clone()))
            });
            Self { ctx, port, stop }
        }

        fn connect(&self, method: &str, path: &str, code: &str, body: &str) -> TcpStream {
            let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
            let n = body.len();
            write!(
                s,
                "{method} {path} HTTP/1.1\r\nAuthorization: Bearer {code}\r\nUser-Agent: iPhone\r\nContent-Length: {n}\r\n\r\n{body}"
            )
            .unwrap();
            s
        }

        fn ask(&self, method: &str, path: &str, code: &str, body: &str) -> String {
            let mut out = String::new();
            self.connect(method, path, code, body).read_to_string(&mut out).unwrap();
            out
        }
    }

    impl Drop for House {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
        }
    }

    #[test]
    fn the_page_speaks_the_language_of_the_app_and_needs_nothing_from_outside() {
        web::check::texts(PAGE, "chat_");
        web::check::alone(PAGE);
    }

    #[test]
    fn only_who_has_the_code_gets_past_the_page() {
        let h = House::new("ai-share-code", None);
        assert!(h.ask("GET", "/", "", "").starts_with("HTTP/1.1 200"), "the page itself brings nothing");
        for code in ["", "wrong", "secre"] {
            for (method, path) in [("GET", "/state"), ("GET", "/v1/models"), ("POST", "/chat"), ("GET", "/slots")] {
                assert!(h.ask(method, path, code, "").starts_with("HTTP/1.1 401"), "{path} with {code:?}");
            }
        }
        assert!(h.ask("GET", "/state", "secret", "").ends_with(r#"{"model":null,"ready":false}"#));
        assert!(h.ask("POST", "/v1/chat/completions", "secret", "{}").starts_with("HTTP/1.1 503"));
        // What llama-server has beyond the list doesn't go out.
        for path in ["/slots", "/metrics", "/props", "/v1/../slots"] {
            assert!(h.ask("GET", path, "secret", "").starts_with("HTTP/1.1 404"), "{path}");
        }
        settings::update(&h.ctx, |s| s.share.code = "other".into()).unwrap();
        assert!(h.ask("GET", "/state", "secret", "").starts_with("HTTP/1.1 401"), "the old code no longer works");
    }

    #[test]
    fn the_chat_arrives_word_by_word_with_the_choices_of_the_pc() {
        let (port, asked) = program(
            vec![
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"Olá\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\" <b>\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
            ],
            20,
        );
        let h = House::new("ai-share-chat", Some(port));
        settings::update(&h.ctx, |s| (s.sampling.system, s.sampling.top_k) = ("Be brief.".into(), 7)).unwrap();
        let out = h.ask("POST", "/chat", "secret", r#"[{"role":"user","content":"Oi"}]"#);
        let lines: Vec<&str> = out.split("\r\n\r\n").nth(1).unwrap().lines().collect();
        assert_eq!(lines[..2], [r#"{"text":"Olá"}"#, r#"{"text":" <b>"}"#]);
        assert!(lines[2].starts_with(r#"{"stats":{"#) && lines.len() == 3, "{out}");
        let asked = asked.join().unwrap();
        assert!(asked.contains("Be brief.") && asked.contains(r#""top_k":7"#), "{asked}");
        assert!(h.ask("POST", "/chat", "secret", "nonsense").starts_with("HTTP/1.1 400"));
        assert_eq!(GUESTS.lock().iter().filter(|g| g.device == "iPhone").count(), 1);
    }

    #[test]
    fn programs_receive_the_answer_untouched() {
        let (port, asked) = program(
            vec!["HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 13\r\n\r\n", "{\"data\":[42]}"],
            20,
        );
        let h = House::new("ai-share-api", Some(port));
        let out = h.ask("POST", "/v1/completions", "secret", r#"{"prompt":"a"}"#);
        assert!(
            out.contains("Content-Type: application/json\r\n") && out.ends_with("\r\n\r\n{\"data\":[42]}"),
            "{out}"
        );
        let asked = asked.join().unwrap();
        assert!(asked.starts_with("POST /v1/completions HTTP/1.1") && asked.ends_with(r#"{"prompt":"a"}"#));
        // The code of this PC doesn't go to the program that answers.
        assert!(!asked.contains("secret"));
    }

    #[test]
    fn whoever_uses_ollama_shares_it_without_the_online_models() {
        let (port, asked) = program(vec!["HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n", "{}"], 20);
        let model = |name: &str| Model { name: name.into(), ..Model::default() };
        let to = Server { at: port.into(), kind: Kind::Ollama, model: Some("qwen3.5:9b".into()), once: false };
        let h = House::with("ai-share-ollama", Some((to, vec![model("llama3.1:8b"), model("qwen3.5:9b")])));
        assert!(h.ask("GET", "/state", "secret", "").ends_with(r#"{"model":"qwen3.5:9b","ready":true}"#));
        assert!(h.ask("GET", "/health", "secret", "").ends_with(r#"{"status":"ok"}"#));
        let list = h.ask("GET", "/v1/models", "secret", "");
        assert!(list.contains("llama3.1:8b") && list.contains("qwen3.5:9b"), "{list}");
        let body = r#"{"model":"big:120b-cloud","messages":[]}"#;
        assert!(h.ask("POST", "/v1/chat/completions", "secret", body).starts_with("HTTP/1.1 404"));
        assert!(h.ask("POST", "/v1/chat/completions", "secret", "[]").starts_with("HTTP/1.1 400"));
        // Without a name, it's the model that the person uses.
        let out = h.ask("POST", "/v1/chat/completions", "secret", r#"{"messages":[],"stream":true}"#);
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        let asked = asked.join().unwrap();
        assert!(asked.starts_with("POST /v1/chat/completions") && asked.contains(r#""model":"qwen3.5:9b""#), "{asked}");
    }

    #[test]
    fn stops_the_model_when_the_phone_leaves() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let h = House::new("ai-share-left", Some(l.local_addr().unwrap().port()));
        let phone = h.connect("POST", "/chat", "secret", r#"[{"role":"user","content":"Oi"}]"#);
        let (mut model, _) = l.accept().unwrap();
        model.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        // The model is still reading the question, without a word, when the phone closes the page.
        drop(phone);
        let mut all = vec![];
        assert!(model.read_to_end(&mut all).is_ok(), "the connection has to close, and not wait for the answer");
    }

    #[test]
    fn turning_on_asks_for_a_code_and_a_port_of_its_own() {
        let ctx = Ctx::new(Paths::at(temp_dir("ai-share-on")));
        let server = settings::read(&ctx).server.port;
        assert!(set(&ctx, Args { port: Some(80), ..Default::default() }).is_err());
        assert!(set(&ctx, Args { port: Some(server), ..Default::default() }).is_err());
        let port = engine::free_port().unwrap();
        let s = set(&ctx, Args { on: Some(true), port: Some(port), renew: false }).unwrap();
        let key = s.key.unwrap();
        assert!(s.on && key.len() == 32 && s.port == port);
        // The same port again, with a new code.
        let s = set(&ctx, Args { renew: true, ..Default::default() }).unwrap();
        assert!(s.on && s.key.unwrap() != key);
        let s = set(&ctx, Args { on: Some(false), ..Default::default() }).unwrap();
        assert!(!s.on && s.key.is_none() && s.addresses.is_empty());
        assert!(TcpListener::bind(("127.0.0.1", port)).is_ok(), "the port is free again");
    }
}
