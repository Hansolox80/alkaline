//! Server of the dashboard on the phone. It only shows: no route changes anything on this PC.
//!
//! The page brings no data. The readings go out through a WebSocket, only to whoever has the code from the QR code and
//! is on the same network.

use super::data::{self, Live};
use crate::core::httpd::{self, Reply, Request, Response};
use crate::core::ip::{self, Adapter};
use crate::core::win::now_ms;
use crate::core::{cpuinfo, fps, ApiError, Ctx, Res};
use crate::i18n::{self, msg, Key, TempUnit, Text};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::CloseFrame;
use tungstenite::{Error, Message, WebSocket};

const PAGE: &str = include_str!("page.html");
const ICON: &[u8] = include_bytes!("../../../icons/icon.png");
/// Only its own address, without images, styles or programs from outside.
const POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self' ws:; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
/// The code is no longer valid. The page asks for the QR code to be scanned again.
const EXPIRED: u16 = 4001;
/// The dashboard was turned off on the PC.
const OFF: u16 = 4002;

struct Server {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

static RUN: Mutex<Option<Server>> = Mutex::new(None);
static CLIENTS: Mutex<Vec<Client>> = Mutex::new(Vec::new());

/// A device following the dashboard now.
#[derive(Clone, Debug, Serialize)]
pub struct Client {
    id: u64,
    ip: String,
    device: Text,
    since: u64,
}

pub fn clients() -> Vec<Client> {
    CLIENTS.lock().clone()
}

/// Port in use, if the dashboard is on.
pub fn port() -> Option<u16> {
    RUN.lock().as_ref().map(|s| s.port)
}

pub fn start(ctx: &Arc<Ctx>, port: u16) -> Res<()> {
    let mut run = RUN.lock();
    if run.as_ref().is_some_and(|s| s.port == port) {
        return Ok(());
    }
    halt(run.take());
    let l = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).map_err(|e| busy(port, e))?;
    let stop = Arc::new(AtomicBool::new(false));
    let (ctx, s) = (ctx.clone(), stop.clone());
    let thread = std::thread::Builder::new().name("remote-dashboard".into()).spawn(move || {
        let end = s.clone();
        // No route receives data: the body of the requests is refused.
        httpd::serve(l, s, 0, move |r, s| answer(&ctx, &r, s, &end));
    })?;
    *run = Some(Server { port, stop, thread });
    Ok(())
}

pub fn stop() {
    halt(RUN.lock().take());
}

/// Waits for the port to be released, so that it can be turned on again on the same one.
fn halt(s: Option<Server>) {
    if let Some(s) = s {
        s.stop.store(true, Ordering::Relaxed);
        let _ = s.thread.join();
    }
}

fn busy(port: u16, e: std::io::Error) -> ApiError {
    let owner = ip::listener(port).and_then(fps::process_name);
    match (e.kind(), owner) {
        (_, Some(p)) => ApiError::new(msg::remote_port_used_by(port, p)),
        (ErrorKind::AddrInUse, None) => ApiError::new(msg::remote_port_used(port)),
        // Hyper-V and WSL reserve whole ranges of ports.
        (ErrorKind::PermissionDenied, None) => ApiError::new(msg::remote_port_reserved(port)),
        _ => ApiError::from(e).context(&msg::remote_port_failed(port)),
    }
}

/// Does the address belong to this PC or to one of the networks it's on?
fn is_neighbor(peer: IpAddr, adapters: &[Adapter]) -> bool {
    let IpAddr::V4(p) = peer else { return false };
    p.is_loopback()
        || adapters.iter().any(|a| {
            let mask = u32::MAX.checked_shl(32 - a.prefix.min(32) as u32).unwrap_or(0);
            a.prefix > 0 && u32::from(p) & mask == u32::from(a.ip) & mask
        })
}

/// Compares without stopping at the first different character.
fn same_code(a: &str, b: &str) -> bool {
    !a.is_empty() && a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |x, (a, b)| x | (a ^ b)) == 0
}

fn answer(ctx: &Arc<Ctx>, r: &Request, s: &TcpStream, stop: &AtomicBool) -> Reply {
    let http = |mut x: Response| {
        x.headers.push(("Content-Security-Policy", POLICY.into()));
        x.headers.push(("Referrer-Policy", "no-referrer".into()));
        Reply::Http(x)
    };
    let Ok(peer) = s.peer_addr() else {
        return http(Response::text(400, "Invalid request"));
    };
    if !is_neighbor(peer.ip(), &ip::adapters()) {
        return http(Response::text(403, "The dashboard only serves the local network"));
    }
    match (r.method.as_str(), r.path.as_str()) {
        ("GET", "/") => http(Response::html(page())),
        ("GET", "/icon.png") => http(Response::new(200, "image/png", ICON)),
        ("GET", "/live") => match httpd::websocket(r, s) {
            Some(ws) => {
                let device = device(r.headers.get("user-agent").map_or("", String::as_str));
                let code = r.query.get("k").cloned().unwrap_or_default();
                let _ = follow(ctx, ws, stop, &code, peer.ip(), device);
                Reply::Taken
            }
            None => http(Response::text(400, "Expected a WebSocket")),
        },
        _ => http(Response::text(404, "Not found")),
    }
}

/// The page in the language of the app.
fn page() -> String {
    // Inside a script, `<` could close the tag.
    PAGE.replacen("WORDS", &words().to_string().replace('<', "\\u003c"), 1)
}

/// Texts of the page, still with their gaps: the page fills them in at each reading.
fn words() -> Value {
    let lang = i18n::lang();
    let web = Key::ALL.iter().filter(|k| k.name().starts_with("web_"));
    json!({
        "lang": lang,
        "fahrenheit": i18n::temp_unit() == TempUnit::F,
        "t": web.map(|k| (k.name(), k.text(lang))).collect::<BTreeMap<_, _>>(),
    })
}

fn device(agent: &str) -> Text {
    [
        ("iPhone", Text::plain("iPhone")),
        ("iPad", Text::plain("iPad")),
        ("Android", Text::plain("Android")),
        ("Windows", msg::remote_windows()),
        ("Macintosh", Text::plain("Mac")),
        ("Linux", msg::remote_linux()),
    ]
    .into_iter()
    .find(|(k, _)| agent.contains(k))
    .map_or_else(msg::remote_browser, |(_, v)| v)
}

/// Leaves the list of devices when the connection ends, whatever the reason.
struct Listed(u64);

impl Listed {
    fn new(ip: IpAddr, device: Text) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        CLIENTS.lock().push(Client { id, ip: ip.to_string(), device, since: now_ms() });
        Self(id)
    }
}

impl Drop for Listed {
    fn drop(&mut self) {
        CLIENTS.lock().retain(|c| c.id != self.0);
    }
}

fn close(ws: &mut WebSocket<TcpStream>, code: u16) -> Result<(), Error> {
    ws.close(Some(CloseFrame { code: CloseCode::from(code), reason: "".into() }))?;
    ws.flush()
}

/// Sends one reading per second until the phone leaves, the dashboard is turned off or the code changes.
fn follow(
    ctx: &Arc<Ctx>,
    mut ws: WebSocket<TcpStream>,
    stop: &AtomicBool,
    code: &str,
    ip: IpAddr,
    device: Text,
) -> Result<(), Error> {
    let valid = || same_code(code, &ctx.config().remote.code);
    if !valid() {
        return close(&mut ws, EXPIRED);
    }
    let _listed = Listed::new(ip, device);
    let _steady = ctx.hub.steady();
    let feed = data::feed(ctx);
    let spoken = || (i18n::lang(), i18n::temp_unit());
    let mut told = spoken();
    ws.send(Message::text(hello(ctx)))?;
    let mut seen = 0;
    loop {
        if stop.load(Ordering::Relaxed) {
            return close(&mut ws, OFF);
        }
        if !valid() {
            return close(&mut ws, EXPIRED);
        }
        data::keep_fps(ctx);
        if told != spoken() {
            told = spoken();
            ws.send(Message::text(json!({ "words": words() }).to_string()))?;
        }
        if let Some(s) = feed.next(&mut seen, Duration::from_millis(500)) {
            ws.send(Message::text(serde_json::to_string(&Live::of(&s)).unwrap_or_default()))?;
        }
        // Receives what arrived (a close or a ping) without waiting.
        ws.get_ref().set_nonblocking(true)?;
        let got = ws.read();
        ws.get_ref().set_nonblocking(false)?;
        match got {
            Ok(_) => {}
            Err(Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
    }
}

/// Texts, names of the parts and the last two minutes, so that the charts start out filled in.
fn hello(ctx: &Ctx) -> String {
    let s = ctx.hub.latest();
    let history = ctx.hub.history();
    let recent = &history[history.len().saturating_sub(120)..];
    let round = |v: Option<f32>| v.map(|v| v.round() as i32);
    json!({
        "words": words(),
        "pc": std::env::var("COMPUTERNAME").unwrap_or_default(),
        "cpu": cpuinfo::read().name,
        "gpu": s.gpu().map(|g| &g.name),
        "past": recent.iter().map(|p| [round(p.cpu_load), round(p.gpu_load)]).collect::<Vec<_>>(),
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;

    fn adapter(ip: &str, prefix: u8) -> Adapter {
        Adapter {
            name: "Wi-Fi".into(),
            description: String::new(),
            kind: "wifi",
            index: 1,
            ip: ip.parse().unwrap(),
            prefix,
            gateway: None,
            mac: None,
            link_bps: 0,
        }
    }

    #[test]
    fn only_the_local_network_gets_in() {
        let l = [adapter("192.168.0.10", 24), adapter("10.5.0.2", 32)];
        let ok = |ip: &str| is_neighbor(ip.parse().unwrap(), &l);
        assert!(ok("192.168.0.77") && ok("127.0.0.1"));
        assert!(!ok("192.168.1.77") && !ok("8.8.8.8") && !ok("::1") && !ok("10.5.0.3"));
        // A zero mask doesn't open it to the whole internet.
        assert!(!is_neighbor("8.8.8.8".parse().unwrap(), &[adapter("192.168.0.10", 0)]));
    }

    #[test]
    fn an_empty_code_is_never_valid() {
        assert!(same_code("abc", "abc"));
        assert!(!same_code("abc", "abd") && !same_code("abc", "abcd") && !same_code("", ""));
    }

    #[test]
    fn the_page_speaks_the_language_of_the_app() {
        let first = |lang, unit| {
            i18n::with(lang, unit, || {
                let page = page();
                let line = page.lines().find_map(|l| l.strip_prefix("let words = ")).unwrap().to_string();
                serde_json::from_str::<Value>(&line).unwrap()
            })
        };
        let (en, pt) = (first(Lang::En, TempUnit::F), first(Lang::PtBr, TempUnit::C));
        assert_eq!(
            (&en["lang"], &en["fahrenheit"], &en["t"]["web_drive"]),
            (&json!("en"), &json!(true), &json!("Drive"))
        );
        assert_eq!(
            (&pt["lang"], &pt["fahrenheit"], &pt["t"]["web_drive"]),
            (&json!("pt-BR"), &json!(false), &json!("Disco"))
        );
        // Every text that the page asks for exists, and none is left over.
        let mut asked: Vec<&str> =
            PAGE.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').filter(|w| w.starts_with("web_")).collect();
        asked.sort();
        asked.dedup();
        assert_eq!(asked, en["t"].as_object().unwrap().keys().collect::<Vec<_>>());
    }

    #[test]
    fn recognizes_the_device() {
        assert_eq!(device("Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X)"), "iPhone");
        assert_eq!(device("Mozilla/5.0 (Linux; Android 15; Pixel 9)"), "Android");
        assert_eq!(device("curl/8"), "Browser");
    }
}
