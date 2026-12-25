//! Server of the dashboard on the phone. It only shows: no route changes anything on this PC.
//!
//! The page brings no data. The readings go out through a WebSocket, only to whoever has the code from the QR code and
//! is on the same network.

use super::data::{self, Live, Who};
use crate::core::httpd::{self, Reply, Request, Response};
use crate::core::win::now_ms;
use crate::core::{lan, web, Ctx, Res};
use crate::i18n::{self, Text};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::io::ErrorKind;
use std::net::{IpAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::CloseFrame;
use tungstenite::{Error, Message, WebSocket};

const PAGE: &str = include_str!("page.html");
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
    let l = lan::listen(port)?;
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

fn answer(ctx: &Arc<Ctx>, r: &Request, s: &TcpStream, stop: &AtomicBool) -> Reply {
    let refuse = |status, why| web::reply(Response::text(status, why));
    let Ok(peer) = s.peer_addr() else {
        return refuse(400, "Invalid request");
    };
    if !lan::is_neighbor(peer.ip()) {
        return refuse(403, "The dashboard only serves the local network");
    }
    match (r.method.as_str(), r.path.as_str()) {
        ("GET", "/") => web::page(PAGE, &words(ctx)),
        ("GET", "/icon.png") => web::icon(),
        ("GET", "/live") => match httpd::websocket(r, s) {
            Some(ws) => {
                let device = web::device(r.headers.get("user-agent").map_or("", String::as_str));
                let code = r.query.get("k").cloned().unwrap_or_default();
                let _ = follow(ctx, ws, stop, &code, peer.ip(), device);
                Reply::Taken
            }
            None => refuse(400, "Expected a WebSocket"),
        },
        _ => refuse(404, "Not found"),
    }
}

/// Texts, units and currency of the app.
fn words(ctx: &Ctx) -> Value {
    let mut w = web::words("web_");
    w["currency"] = json!(ctx.config().currency);
    w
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

/// Sends one reading per second until the phone leaves, the dashboard is turned off or the code changes. What changes
/// rarely goes apart, and only when it changes.
fn follow(
    ctx: &Arc<Ctx>,
    mut ws: WebSocket<TcpStream>,
    stop: &AtomicBool,
    code: &str,
    ip: IpAddr,
    device: Text,
) -> Result<(), Error> {
    let valid = || lan::same_code(code, &ctx.config().remote.code);
    if !valid() {
        return close(&mut ws, EXPIRED);
    }
    let _listed = Listed::new(ip, device);
    let _steady = ctx.hub.steady();
    let feed = data::feed(ctx);
    let spoken = || (i18n::lang(), i18n::temp_unit(), ctx.config().currency);
    let mut told = spoken();
    let mut who = Who::default();
    let mut drive = None;
    let past = data::past(&ctx.hub.history());
    ws.send(Message::text(json!({ "words": words(ctx), "past": past }).to_string()))?;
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
            ws.send(Message::text(json!({ "words": words(ctx) }).to_string()))?;
        }
        if let Some(s) = feed.next(&mut seen, Duration::from_millis(500)) {
            let now = Who::of(&s);
            if now != who {
                who = now;
                ws.send(Message::text(json!({ "who": who }).to_string()))?;
            }
            let now = data::drive(ctx);
            if now != drive {
                drive = now;
                ws.send(Message::text(json!({ "drive": drive }).to_string()))?;
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_speaks_the_language_of_the_app() {
        web::check::texts(PAGE, "web_");
        web::check::alone(PAGE);
    }
}
