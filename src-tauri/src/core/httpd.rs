//! Minimal HTTP server for the remote dashboard and the development bridge. One thread per connection, with size and
//! time limits.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tungstenite::protocol::{Role, WebSocketConfig};
use tungstenite::WebSocket;

const MAX_HEAD: u64 = 16 * 1024;
const MAX_CONN: usize = 32;
/// Largest message accepted from a WebSocket.
const MAX_MESSAGE: usize = 4096;

#[derive(Debug, Default)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
    /// Names in lowercase.
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

pub struct Response {
    pub status: u16,
    pub kind: &'static str,
    pub body: Vec<u8>,
    pub headers: Vec<(&'static str, String)>,
}

impl Response {
    pub fn new(status: u16, kind: &'static str, body: impl Into<Vec<u8>>) -> Self {
        Self { status, kind, body: body.into(), headers: vec![] }
    }
    pub fn json(body: String) -> Self {
        Self::new(200, "application/json; charset=utf-8", body)
    }
    pub fn html(body: impl Into<Vec<u8>>) -> Self {
        Self::new(200, "text/html; charset=utf-8", body)
    }
    pub fn text(status: u16, t: &str) -> Self {
        Self::new(status, "text/plain; charset=utf-8", t)
    }
}

/// The handler answers the request or takes over the connection (WebSocket).
pub enum Reply {
    Http(Response),
    Taken,
}

pub fn parse_query(q: &str) -> HashMap<String, String> {
    q.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (percent_decode(k), percent_decode(v))
        })
        .collect()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => match s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                Some(v) => {
                    out.push(v);
                    i += 3;
                    continue;
                }
                None => out.push(b'%'),
            },
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Completes the switch to WebSocket. `None` = the request wasn't asking for it.
pub fn websocket(r: &Request, mut s: &TcpStream) -> Option<WebSocket<TcpStream>> {
    let key = r.headers.get("sec-websocket-key")?;
    r.headers.get("upgrade").filter(|u| u.eq_ignore_ascii_case("websocket"))?;
    let accept = tungstenite::handshake::derive_accept_key(key.as_bytes());
    let head = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    s.write_all(head.as_bytes()).ok()?;
    // The library's default reserves 128 KB for each direction.
    let limits = WebSocketConfig::default()
        .read_buffer_size(MAX_MESSAGE)
        .write_buffer_size(0)
        .max_message_size(Some(MAX_MESSAGE))
        .max_frame_size(Some(MAX_MESSAGE));
    Some(WebSocket::from_raw_socket(s.try_clone().ok()?, Role::Server, Some(limits)))
}

/// `max_body` limits the accepted body: the memory is reserved before it arrives.
pub fn read_request(s: &TcpStream, max_body: usize) -> std::io::Result<Request> {
    let bad = |m: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, m.to_string());
    let mut r = BufReader::new(s.take(MAX_HEAD));
    let mut line = String::new();
    r.read_line(&mut line)?;
    let mut p = line.split_whitespace();
    let (Some(method), Some(target)) = (p.next(), p.next()) else {
        return Err(bad("invalid request line"));
    };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut req = Request {
        method: method.to_string(),
        path: percent_decode(path),
        query: parse_query(query),
        ..Default::default()
    };
    loop {
        line.clear();
        if r.read_line(&mut line)? == 0 {
            return Err(bad("incomplete header"));
        }
        let l = line.trim_end();
        if l.is_empty() {
            break;
        }
        if let Some((k, v)) = l.split_once(':') {
            req.headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let len: usize = req.headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    if len > max_body {
        return Err(bad("body too large"));
    }
    if len > 0 {
        let mut body = r.buffer().to_vec();
        body.truncate(len);
        let have = body.len();
        body.resize(len, 0);
        let mut raw = s;
        raw.read_exact(&mut body[have..])?;
        req.body = body;
    }
    Ok(req)
}

pub fn write_response(mut s: &TcpStream, r: &Response) -> std::io::Result<()> {
    let reason = match r.status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let mut head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n",
        r.status,
        r.kind,
        r.body.len()
    );
    for (k, v) in &r.headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    s.write_all(head.as_bytes())?;
    s.write_all(&r.body)?;
    s.flush()
}

/// Serves until `stop` becomes true. Blocks the current thread.
pub fn serve(
    listener: TcpListener,
    stop: Arc<AtomicBool>,
    max_body: usize,
    handler: impl Fn(Request, &TcpStream) -> Reply + Send + Sync + 'static,
) {
    let handler = Arc::new(handler);
    let active = Arc::new(AtomicUsize::new(0));
    let _ = listener.set_nonblocking(true);
    while !stop.load(Ordering::Relaxed) {
        let Ok((s, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        if active.load(Ordering::Relaxed) >= MAX_CONN {
            continue;
        }
        let _ = s.set_nonblocking(false);
        let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
        let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
        let _ = s.set_nodelay(true);
        let (h, a) = (handler.clone(), active.clone());
        a.fetch_add(1, Ordering::Relaxed);
        struct Slot(Arc<AtomicUsize>);
        impl Drop for Slot {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::Relaxed);
            }
        }
        let slot = Slot(a);
        let _ = std::thread::Builder::new().name("http".into()).spawn(move || {
            let _slot = slot;
            let reply = match read_request(&s, max_body) {
                Ok(r) => h(r, &s),
                Err(_) => Reply::Http(Response::text(400, "Invalid request")),
            };
            if let Reply::Http(r) = reply {
                let _ = write_response(&s, &r);
                // Closes the sending side before dropping, so that the client receives everything.
                let _ = s.shutdown(std::net::Shutdown::Write);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::shake;

    #[test]
    fn decodes_the_query() {
        let q = parse_query("a=1&b=caf%C3%A9+latte&c&d=%zz&e=%4");
        assert_eq!(q["a"], "1");
        assert_eq!(q["b"], "café latte");
        assert_eq!(q["c"], "");
        assert_eq!(q["d"], "%zz");
        assert_eq!(q["e"], "%4");
    }

    #[test]
    fn handles_a_post_with_a_body() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let st = stop.clone();
        let t = std::thread::spawn(move || {
            serve(l, st, 1 << 20, |r, _| {
                Reply::Http(Response::json(format!("{}:{}:{}", r.method, r.path, r.body.len())))
            })
        });
        let mut s = TcpStream::connect(addr).unwrap();
        let body = vec![b'x'; 100_000];
        write!(s, "POST /api?x=1 HTTP/1.1\r\nContent-Length: {}\r\n\r\n", body.len()).unwrap();
        s.write_all(&body).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        assert!(out.starts_with("HTTP/1.1 200 OK"));
        assert!(out.ends_with("POST:/api:100000"), "{out}");
        stop.store(true, Ordering::Relaxed);
        t.join().unwrap();
    }

    #[test]
    fn a_damaged_question_stops_nothing() {
        shake::text("a=%C3%A7&b=1+2&c", |q| drop(parse_query(q)));
    }
}
