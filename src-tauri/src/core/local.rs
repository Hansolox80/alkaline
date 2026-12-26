//! HTTP with other programs of this same PC, such as language model servers. It also reaches another PC of the same network
//! when the person types its address. Nothing here goes to the internet: a public address is refused.

use super::{ip, ApiError, Res};
use crate::i18n::msg;
use serde::de::DeserializeOwned;
use std::fmt;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

/// Largest answer kept in memory.
const MAX: u64 = 32 << 20;
/// How long a read waits before looking at whether the person gave up.
const STEP: Duration = Duration::from_millis(100);

/// The password of a server. It never shows up in a log or in a message.
#[derive(Clone, PartialEq, Eq)]
pub struct Key(String);

impl Key {
    /// `None` when there is nothing in it, or something that can't go in a header.
    pub fn new(text: &str) -> Option<Self> {
        let t = text.trim();
        (!t.is_empty() && t.len() <= 500 && t.bytes().all(|b| b.is_ascii_graphic())).then(|| Self(t.into()))
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(…)")
    }
}

/// Where a server answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub host: String,
    pub port: u16,
    /// What comes before the pages of the OpenAI API. Almost always "/v1".
    pub api: String,
    pub key: Option<Key>,
}

const HERE: &str = "127.0.0.1";
const API: &str = "/v1";

impl From<u16> for Place {
    fn from(port: u16) -> Self {
        Self { host: HERE.into(), port, api: API.into(), key: None }
    }
}

impl From<&Place> for Place {
    fn from(p: &Place) -> Self {
        p.clone()
    }
}

impl Place {
    /// Reads what a person types: "11434", "localhost:1234", "192.168.0.9" or "http://127.0.0.1:8000/v1". `usual` is the
    /// port of an address without one.
    pub fn parse(text: &str, usual: u16) -> Res<Self> {
        let bad = || ApiError::invalid(msg::local_bad_address());
        let t = text.trim();
        let rest = match t.split_once("://") {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => rest,
            Some((scheme, _)) if scheme.eq_ignore_ascii_case("https") => {
                return Err(ApiError::invalid(msg::local_no_https()));
            }
            Some(_) => return Err(bad()),
            None => t,
        };
        let (place, path) = rest.split_once('/').map_or((rest, ""), |(a, b)| (a, b));
        let (host, port) = match place.rsplit_once(':') {
            Some((h, p)) => (h, p.parse().ok().filter(|p| *p != 0).ok_or_else(bad)?),
            None => match place.parse::<u16>() {
                Ok(port) if port != 0 => (HERE, port),
                _ => (place, usual),
            },
        };
        let host = match host.to_ascii_lowercase().as_str() {
            "" | "localhost" | "0.0.0.0" | "[::1]" => HERE.into(),
            h => h.to_string(),
        };
        let name = |c: char| c.is_ascii_alphanumeric() || "-._".contains(c);
        let page = |c: char| c.is_ascii_alphanumeric() || "-._/~".contains(c);
        let path = path.trim_matches('/');
        if host.len() > 253 || !host.chars().all(name) || path.len() > 200 || !path.chars().all(page) {
            return Err(bad());
        }
        // Four numbers that aren't an address would be looked up as a name.
        if host.chars().all(|c| c.is_ascii_digit() || c == '.') && host.parse::<Ipv4Addr>().is_err() {
            return Err(bad());
        }
        let api = if path.is_empty() { API.into() } else { format!("/{path}") };
        Ok(Self { host, port, api, key: None })
    }

    /// The same PC, and not another one of the network.
    pub fn is_here(&self) -> bool {
        self.host.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_loopback())
    }

    pub fn address(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    /// The address that other programs use for the OpenAI API.
    pub fn url(&self) -> String {
        format!("http://{}{}", self.address(), self.api)
    }

    /// A page of the OpenAI API: "/models" → "/v1/models".
    pub fn page(&self, path: &str) -> String {
        format!("{}{path}", self.api)
    }

    fn find(&self) -> Res<SocketAddr> {
        let ip = ip::resolve(&self.host)?;
        if !is_private(ip) {
            return Err(ApiError::invalid(msg::local_public(&self.host)));
        }
        // Trying to connect to a closed port of this PC takes over a second on Windows.
        if ip.is_loopback() && !ip::is_listening(self.port) {
            return Err(ApiError::new(msg::local_closed(self.port)));
        }
        Ok((ip, self.port).into())
    }
}

/// This PC, the network of the house or a private network between the person's own devices.
fn is_private(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    // 100.64.0.0/10 is what Tailscale and others like it use.
    ip.is_loopback() || ip.is_private() || ip.is_link_local() || (a == 100 && (64..128).contains(&b))
}

/// A connection that gives up when the other side goes quiet for too long, or when it's told to.
struct Patient<'a> {
    s: TcpStream,
    /// Longest silence accepted.
    wait: Duration,
    cancelled: &'a dyn Fn() -> bool,
}

impl Read for Patient<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let start = Instant::now();
        loop {
            if (self.cancelled)() {
                return Err(ErrorKind::ConnectionAborted.into());
            }
            match self.s.read(buf) {
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    if start.elapsed() > self.wait {
                        return Err(ErrorKind::TimedOut.into());
                    }
                }
                r => return r,
            }
        }
    }
}

enum Body {
    Length(u64),
    /// Bytes left of the current chunk. `None` = the last one has passed.
    Chunks(Option<u64>),
    UntilTheEnd,
}

pub struct Answer<'a> {
    pub status: u16,
    pub kind: String,
    r: BufReader<Patient<'a>>,
    body: Body,
}

pub struct Call<'a> {
    pub to: Place,
    pub method: &'a str,
    pub path: &'a str,
    pub headers: &'a [(&'a str, &'a str)],
    pub body: &'a [u8],
    /// Longest silence accepted.
    pub wait: Duration,
    pub cancelled: &'a dyn Fn() -> bool,
}

impl<'a> Call<'a> {
    pub fn get(to: impl Into<Place>, path: &'a str, wait: Duration) -> Self {
        Self { to: to.into(), method: "GET", path, headers: &[], body: &[], wait, cancelled: &|| false }
    }

    pub fn post(to: impl Into<Place>, path: &'a str, json: &'a str, wait: Duration) -> Self {
        Self { method: "POST", body: json.as_bytes(), ..Self::get(to, path, wait) }
    }

    pub fn send(self) -> Res<Answer<'a>> {
        let to = self.to.find()?;
        let address = self.to.address();
        self.exchange(to).map_err(|e| match e.kind() {
            // Only another PC gets here without an answer: the ports of this one were already looked at.
            ErrorKind::HostUnreachable => ApiError::new(msg::local_unreachable(address)),
            _ => lost(e),
        })
    }

    fn exchange(self, to: SocketAddr) -> std::io::Result<Answer<'a>> {
        let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(3)).map_err(|_| ErrorKind::HostUnreachable)?;
        s.set_nodelay(true)?;
        s.set_read_timeout(Some(STEP))?;
        s.set_write_timeout(Some(Duration::from_secs(30)))?;
        let mut head = format!(
            "{} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nAccept: */*\r\n",
            self.method,
            self.path,
            self.to.address()
        );
        if let Some(Key(key)) = &self.to.key {
            head.push_str(&format!("Authorization: Bearer {key}\r\n"));
        }
        if !self.body.is_empty() {
            head.push_str(&format!("Content-Length: {}\r\n", self.body.len()));
            if !self.headers.iter().any(|h| h.0.eq_ignore_ascii_case("content-type")) {
                head.push_str("Content-Type: application/json\r\n");
            }
        }
        for (k, v) in self.headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        head.push_str("\r\n");
        s.write_all(head.as_bytes())?;
        s.write_all(self.body)?;
        let mut r = BufReader::new(Patient { s, wait: self.wait, cancelled: self.cancelled });
        let first = line(&mut r)?;
        let status = first.split(' ').nth(1).and_then(|c| c.parse().ok()).ok_or(ErrorKind::InvalidData)?;
        let (mut body, mut kind) = (Body::UntilTheEnd, String::new());
        loop {
            let l = line(&mut r)?;
            if l.is_empty() {
                break;
            }
            let Some((k, v)) = l.split_once(':') else { continue };
            let v = v.trim();
            match k.to_ascii_lowercase().as_str() {
                "content-length" if matches!(body, Body::UntilTheEnd) => {
                    body = Body::Length(v.parse().map_err(|_| ErrorKind::InvalidData)?);
                }
                "transfer-encoding" if v.eq_ignore_ascii_case("chunked") => body = Body::Chunks(Some(0)),
                "content-type" => kind = v.to_string(),
                _ => {}
            }
        }
        Ok(Answer { status, kind, r, body })
    }
}

/// One line of the header, without the end. Long ones are refused.
fn line(r: &mut impl BufRead) -> std::io::Result<String> {
    let mut l = String::new();
    if r.take(16 << 10).read_line(&mut l)? == 0 {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    Ok(l.trim_end().to_string())
}

fn lost(e: std::io::Error) -> ApiError {
    match e.kind() {
        ErrorKind::ConnectionAborted => ApiError::new(msg::local_cancelled()),
        ErrorKind::TimedOut => ApiError::new(msg::local_silent()),
        _ => ApiError::from(e).context(msg::local_lost()),
    }
}

impl Read for Answer<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        match &mut self.body {
            Body::UntilTheEnd => self.r.read(buf),
            Body::Length(0) | Body::Chunks(None) => Ok(0),
            Body::Length(left) => {
                let n = buf.len().min(usize::try_from(*left).unwrap_or(usize::MAX));
                let n = self.r.read(&mut buf[..n])?;
                *left -= n as u64;
                if n == 0 {
                    return Err(ErrorKind::UnexpectedEof.into());
                }
                Ok(n)
            }
            Body::Chunks(Some(left)) => {
                if *left == 0 {
                    let mut size = line(&mut self.r)?;
                    if size.is_empty() {
                        // The end of the previous chunk.
                        size = line(&mut self.r)?;
                    }
                    let size = size.split(';').next().unwrap_or("").trim();
                    *left = u64::from_str_radix(size, 16).map_err(|_| ErrorKind::InvalidData)?;
                    if *left == 0 {
                        self.body = Body::Chunks(None);
                        return Ok(0);
                    }
                }
                let n = buf.len().min(usize::try_from(*left).unwrap_or(usize::MAX));
                let n = self.r.read(&mut buf[..n])?;
                *left -= n as u64;
                if n == 0 {
                    return Err(ErrorKind::UnexpectedEof.into());
                }
                Ok(n)
            }
        }
    }
}

impl Answer<'_> {
    pub fn text(self) -> Res<String> {
        let mut v = vec![];
        self.take(MAX).read_to_end(&mut v).map_err(lost)?;
        Ok(String::from_utf8_lossy(&v).into_owned())
    }

    /// Gives each line as soon as it arrives. `each` stops with `false`.
    pub fn lines(self, each: &mut dyn FnMut(&str) -> bool) -> Res<()> {
        let mut r = BufReader::new(self);
        let mut l = vec![];
        loop {
            l.clear();
            // A line is one piece of the answer. Without a limit, a broken server could fill the memory.
            if (&mut r).take(MAX).read_until(b'\n', &mut l).map_err(lost)? == 0 {
                return Ok(());
            }
            if !each(String::from_utf8_lossy(&l).trim_end()) {
                return Ok(());
            }
        }
    }
}

/// Status and body of a page.
pub fn get(to: impl Into<Place>, path: &str, wait: Duration) -> Res<(u16, String)> {
    let a = Call::get(to, path, wait).send()?;
    Ok((a.status, a.text()?))
}

pub fn json<T: DeserializeOwned>(to: impl Into<Place>, path: &str, wait: Duration) -> Res<T> {
    let (status, text) = get(to, path, wait)?;
    if status != 200 {
        return Err(ApiError::new(msg::local_refused(status)));
    }
    Ok(serde_json::from_str(&text)?)
}

/// A server of a single conversation, for the tests of who talks to programs.
#[cfg(test)]
pub mod sample {
    use super::*;
    use std::net::TcpListener;

    /// Sends the pieces with a pause between them and returns what was asked.
    pub fn server(pieces: Vec<&'static str>, pause: u64) -> (u16, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let (mut asked, mut len) = (String::new(), 0);
            loop {
                let mut l = String::new();
                r.read_line(&mut l).unwrap();
                if let Some(n) = l.strip_prefix("Content-Length: ") {
                    len = n.trim().parse().unwrap();
                }
                if l.trim().is_empty() {
                    break;
                }
                asked.push_str(&l);
            }
            let mut body = vec![0; len];
            r.read_exact(&mut body).unwrap();
            asked.push_str(&String::from_utf8(body).unwrap());
            for p in pieces {
                if s.write_all(p.as_bytes()).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(pause));
            }
            asked
        });
        (port, t)
    }
}

#[cfg(test)]
mod tests {
    use super::sample::server;
    use super::*;
    use crate::core::shake;
    use crate::i18n::Key;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};

    const WAIT: Duration = Duration::from_secs(20);

    #[test]
    fn understands_the_addresses_that_people_type() {
        let of = |t: &str| Place::parse(t, 11434).map(|p| p.url()).map_err(|e| e.message);
        for (typed, url) in [
            ("", "http://127.0.0.1:11434/v1"),
            ("1234", "http://127.0.0.1:1234/v1"),
            (" localhost:8000 ", "http://127.0.0.1:8000/v1"),
            ("LOCALHOST", "http://127.0.0.1:11434/v1"),
            ("http://", "http://127.0.0.1:11434/v1"),
            ("0.0.0.0:11434", "http://127.0.0.1:11434/v1"),
            ("http://127.0.0.1:8000", "http://127.0.0.1:8000/v1"),
            ("HTTP://192.168.0.9:5001/v1/", "http://192.168.0.9:5001/v1"),
            ("http://other-pc:1337/api/v3", "http://other-pc:1337/api/v3"),
        ] {
            assert_eq!(of(typed).as_deref(), Ok(url), "{typed}");
        }
        for wrong in ["ftp://x:1", "a b:80", "x:99999", "x:0", "300.1.1.1:80", "x:80/\r\nHost: y", "x\r\n:80"] {
            assert!(of(wrong).is_err(), "{wrong}");
        }
        assert!(of("https://x:443").unwrap_err().is(Key::local_no_https));
        assert_eq!(Place::from(7).page("/models"), "/v1/models");
        assert!(Place::from(7).is_here() && !Place::parse("192.168.0.9", 1).unwrap().is_here());
    }

    #[test]
    fn nothing_goes_to_a_public_address() {
        for ip in ["127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.9", "169.254.3.3", "100.100.1.1"] {
            assert!(is_private(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "172.32.0.1", "100.128.0.1", "192.169.0.1", "1.1.1.1"] {
            assert!(!is_private(ip.parse().unwrap()), "{ip}");
        }
        let e = get(Place::parse("8.8.8.8:80", 80).unwrap(), "/", WAIT).unwrap_err();
        assert!(e.message.is(Key::local_public), "{e}");
    }

    #[test]
    fn the_key_goes_in_the_question_and_nowhere_else() {
        let (port, t) = server(vec!["HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n"], 0);
        let place = Place { key: super::Key::new(" secret-123 "), ..port.into() };
        get(&place, "/v1/models", WAIT).unwrap();
        assert!(t.join().unwrap().contains("Authorization: Bearer secret-123\r\n"));
        assert!(!format!("{place:?}").contains("secret"), "{place:?}");
        // A line break would start another header.
        assert!(super::Key::new("a\r\nX: y").is_none() && super::Key::new("  ").is_none());
    }

    #[test]
    fn reads_an_answer_of_known_size() {
        let (port, t) = server(vec!["HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"a\":", "[1,2]}extra"], 30);
        let v: serde_json::Value = json(port, "/x?y=1", WAIT).unwrap();
        assert_eq!(v["a"][1], 2);
        let asked = t.join().unwrap();
        assert!(asked.starts_with("GET /x?y=1 HTTP/1.1\r\nHost: 127.0.0.1:"), "{asked}");
    }

    #[test]
    fn gives_the_lines_of_a_stream_as_they_arrive() {
        let head = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: text/event-stream\r\n\r\n";
        // The pieces don't respect the lines: one line in two chunks, two lines in one.
        let (port, t) = server(vec![head, "7\r\ndata: a\r\n", "a;x=1\r\nb\n\ndata: c\r\n", "1\r\n\n\r\n0\r\n\r\n"], 40);
        let a = Call::post(port, "/s", r#"{"n":1}"#, WAIT).send().unwrap();
        assert_eq!((a.status, a.kind.as_str()), (200, "text/event-stream"));
        let mut got = vec![];
        a.lines(&mut |l| {
            got.push(l.to_string());
            true
        })
        .unwrap();
        assert_eq!(got, ["data: ab", "", "data: c"]);
        assert!(t.join().unwrap().ends_with(r#"{"n":1}"#));
    }

    #[test]
    fn a_broken_answer_is_an_error_and_not_half_a_text() {
        let (port, _t) = server(vec!["HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\nshort"], 0);
        assert!(get(port, "/", WAIT).is_err());
        let (port, _t) = server(vec!["HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n"], 0);
        assert!(get(port, "/", WAIT).is_err());
        let (port, _t) = server(vec!["nonsense\r\n\r\n"], 0);
        assert!(get(port, "/", WAIT).is_err());
    }

    #[test]
    fn gives_up_when_told_to() {
        let (port, _t) = server(vec!["HTTP/1.1 200 OK\r\n\r\n", "one\n", "two\n"], 1500);
        let stop = AtomicBool::new(false);
        let cancelled = || stop.load(Ordering::Relaxed);
        let a = Call { cancelled: &cancelled, ..Call::get(port, "/", WAIT) }.send().unwrap();
        let mut got = vec![];
        let r = a.lines(&mut |l| {
            got.push(l.to_string());
            stop.store(true, Ordering::Relaxed);
            true
        });
        assert!(r.is_err() && got == ["one"], "{got:?}");
    }

    #[test]
    fn a_silent_program_does_not_hold_the_app() {
        let (port, _t) = server(vec!["HTTP/1.1 200 OK\r\n"], 3000);
        let t = Instant::now();
        assert!(get(port, "/", Duration::from_millis(300)).is_err());
        assert!(t.elapsed() < Duration::from_millis(2500));
    }

    #[test]
    fn a_closed_port_answers_at_once() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let e = get(port, "/", WAIT).unwrap_err();
        assert!(e.message.has(&port.to_string()), "{e}");
    }

    #[test]
    fn a_damaged_address_stops_nothing() {
        shake::text("http://127.0.0.1:8000/v1", |t| drop(Place::parse(t, 1)));
    }
}
