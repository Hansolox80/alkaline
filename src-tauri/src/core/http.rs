//! Minimal HTTPS client on top of WinHTTP, which uses the certificates and the proxy of Windows itself. It only goes
//! online by an explicit action of the person.

use super::branding::{APP_NAME, APP_VERSION};
use super::error::{ApiError, Res};
use super::win::{from_wide, wide};
use crate::i18n::msg;
use std::ffi::c_void;
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::*;

struct H(*mut c_void);

// SAFETY: WinHTTP's synchronous handles don't belong to the thread that created them, and the library accepts calls
// from several threads. Each request is read by a single one, because `Response` requires exclusive access.
unsafe impl Send for H {}
unsafe impl Sync for H {}

impl H {
    fn check(p: *mut c_void) -> Res<Self> {
        if p.is_null() {
            Err(last_error())
        } else {
            Ok(Self(p))
        }
    }
}

impl Drop for H {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn explain(e: windows::core::Error) -> ApiError {
    let code = (e.code().0 as u32) & 0xFFFF;
    match code {
        12007 | 12029 | 12030 | 12031 => ApiError::new(msg::http_offline()),
        12002 => ApiError::new(msg::http_timeout()),
        12175 | 12037 | 12038 | 12045 => ApiError::new(msg::http_insecure()),
        _ => ApiError::from(e),
    }
}

fn last_error() -> ApiError {
    explain(windows::core::Error::from_thread())
}

struct Url {
    host: String,
    port: u16,
    path: String,
    secure: bool,
}

fn parse_url(url: &str) -> Res<Url> {
    let bad = || ApiError::invalid(msg::http_bad_url(url));
    let (scheme, rest) = url.split_once("://").ok_or_else(bad)?;
    let secure = match scheme {
        "https" => true,
        "http" => false,
        _ => return Err(bad()),
    };
    let (auth, path) = rest.find('/').map_or((rest, "/"), |i| rest.split_at(i));
    let (host, port) = match auth.split_once(':') {
        Some((h, p)) => (h, p.parse().map_err(|_| bad())?),
        None => (auth, if secure { 443 } else { 80 }),
    };
    if host.is_empty() || host.contains('@') {
        return Err(bad());
    }
    Ok(Url { host: host.into(), port, path: path.into(), secure })
}

/// Session and connection. Closing either one cancels the requests in progress, so each response also holds both until
/// it has been read to the end.
struct Link {
    // The order matters: the connection closes before the session.
    conn: H,
    _session: H,
}

/// Reusable connection to a server.
pub struct Client {
    link: Arc<Link>,
    url: Url,
}

pub struct Response {
    // The order matters: the request closes before the connection.
    req: H,
    _link: Arc<Link>,
    pub status: u32,
}

impl Client {
    pub fn new(base: &str, timeout_ms: i32) -> Res<Self> {
        Self::open_with(base, timeout_ms, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY)
    }

    /// Service of another program on this PC: it never goes through a proxy or out to the network.
    pub fn local(base: &str, timeout_ms: i32) -> Res<Self> {
        let host = parse_url(base)?.host;
        if host != "localhost" && host != "127.0.0.1" {
            return Err(ApiError::invalid(msg::http_not_local(host)));
        }
        Self::open_with(base, timeout_ms, WINHTTP_ACCESS_TYPE_NO_PROXY)
    }

    fn open_with(base: &str, timeout_ms: i32, access: WINHTTP_ACCESS_TYPE) -> Res<Self> {
        let url = parse_url(base)?;
        unsafe {
            let agent = wide(&format!("{APP_NAME}/{APP_VERSION}"));
            let s = WinHttpOpen(PCWSTR(agent.as_ptr()), access, PCWSTR::null(), PCWSTR::null(), 0);
            let session = H::check(s)?;
            WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms).map_err(explain)?;
            let host = wide(&url.host);
            let conn = H::check(WinHttpConnect(session.0, PCWSTR(host.as_ptr()), url.port, 0))?;
            Ok(Self { link: Arc::new(Link { conn, _session: session }), url })
        }
    }

    fn open(&self, method: &str, path: &str) -> Res<H> {
        let (m, p) = (wide(method), wide(path));
        let flags = if self.url.secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        unsafe {
            H::check(WinHttpOpenRequest(
                self.link.conn.0,
                PCWSTR(m.as_ptr()),
                PCWSTR(p.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                flags,
            ))
        }
    }

    fn send(&self, req: H, headers: &str, body: &[u8], total: u32) -> Res<H> {
        let h = wide(headers);
        unsafe {
            WinHttpSendRequest(
                req.0,
                (!headers.is_empty()).then(|| &h[..h.len() - 1]),
                (!body.is_empty()).then_some(body.as_ptr() as *const c_void),
                body.len() as u32,
                total,
                0,
            )
            .map_err(explain)?;
        }
        Ok(req)
    }

    fn receive(&self, req: H) -> Res<Response> {
        unsafe {
            WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(explain)?;
            let mut status = 0u32;
            let mut len = 4u32;
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut _ as *mut c_void),
                &mut len,
                std::ptr::null_mut(),
            )
            .map_err(explain)?;
            Ok(Response { req, _link: self.link.clone(), status })
        }
    }

    /// An empty `path` uses the path of the base address. Headers in the format "Name: value\r\n".
    pub fn request(&self, method: &str, path: &str, headers: &str, body: &[u8]) -> Res<Response> {
        let path = if path.is_empty() { &self.url.path } else { path };
        let req = self.send(self.open(method, path)?, headers, body, body.len() as u32)?;
        self.receive(req)
    }

    /// Sends `total` bytes in blocks. `on_sent` returns `false` to stop.
    pub fn upload(&self, path: &str, total: u32, block: &[u8], mut on_sent: impl FnMut(usize) -> bool) -> Res<bool> {
        let req = self.send(self.open("POST", path)?, "Content-Type: application/octet-stream\r\n", &[], total)?;
        let mut left = total as usize;
        while left > 0 {
            let n = left.min(block.len());
            let mut done = 0;
            unsafe { WinHttpWriteData(req.0, Some(block.as_ptr() as *const c_void), n as u32, &mut done) }
                .map_err(explain)?;
            left -= done as usize;
            if !on_sent(done as usize) {
                return Ok(false);
            }
        }
        Ok(self.receive(req)?.status < 300)
    }
}

impl Response {
    /// Reads the next block. Zero = the end.
    pub fn read(&mut self, buf: &mut [u8]) -> Res<usize> {
        let mut n = 0u32;
        unsafe { WinHttpReadData(self.req.0, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut n) }
            .map_err(explain)?;
        Ok(n as usize)
    }

    /// One header of the answer.
    pub fn header(&self, name: &str) -> Option<String> {
        let name = wide(name);
        let mut buf = [0u16; 512];
        let mut len = std::mem::size_of_val(&buf) as u32;
        unsafe {
            WinHttpQueryHeaders(
                self.req.0,
                WINHTTP_QUERY_CUSTOM,
                PCWSTR(name.as_ptr()),
                Some(buf.as_mut_ptr() as *mut c_void),
                &mut len,
                std::ptr::null_mut(),
            )
        }
        .ok()?;
        Some(from_wide(&buf[..len as usize / 2]))
    }

    /// Bytes of the body, when the server says it.
    pub fn length(&self) -> Option<u64> {
        self.header("Content-Length")?.trim().parse().ok()
    }

    pub fn text(mut self, max: usize) -> Res<String> {
        let mut out = vec![];
        let mut buf = vec![0u8; 32 << 10];
        loop {
            let n = self.read(&mut buf)?;
            if n == 0 {
                return Ok(String::from_utf8_lossy(&out).into_owned());
            }
            out.extend(&buf[..n]);
            if out.len() > max {
                return Err(ApiError::new(msg::http_too_big()));
            }
        }
    }
}

/// Simple request with a text response. A status outside 2xx becomes an error.
pub fn fetch(method: &str, url: &str, headers: &str, body: &[u8]) -> Res<String> {
    let r = Client::new(url, 12_000)?.request(method, "", headers, body)?;
    let status = r.status;
    let text = r.text(8 << 20)?;
    if (200..300).contains(&status) {
        Ok(text)
    } else {
        Err(ApiError::new(msg::http_status(status)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::shake;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn splits_the_address() {
        let u = parse_url("https://a.com/x?y=1").unwrap();
        assert_eq!((u.host.as_str(), u.port, u.path.as_str(), u.secure), ("a.com", 443, "/x?y=1", true));
        let u = parse_url("http://127.0.0.1:81").unwrap();
        assert_eq!((u.port, u.path.as_str()), (81, "/"));
        assert!(parse_url("ftp://a").is_err());
        assert!(parse_url("https://user@a/").is_err());
    }

    #[test]
    fn gets_and_posts_on_a_local_server() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            let mut got = vec![];
            for _ in 0..2 {
                let (mut s, _) = l.accept().unwrap();
                s.set_read_timeout(Some(std::time::Duration::from_millis(400))).unwrap();
                let mut b = [0u8; 4096];
                let mut all = vec![];
                while let Ok(n) = s.read(&mut b) {
                    if n == 0 {
                        break;
                    }
                    all.extend(&b[..n]);
                }
                s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\noi").unwrap();
                got.push(String::from_utf8_lossy(&all).into_owned());
            }
            got
        });
        let base = format!("http://127.0.0.1:{port}/a");
        assert_eq!(fetch("GET", &base, "X-Test: 1\r\n", &[]).unwrap(), "oi");
        let mut sent = 0;
        let ok = Client::new(&base, 5000)
            .unwrap()
            .upload("/up", 10, &[b'z'; 4], |n| {
                sent += n;
                true
            })
            .unwrap();
        assert!(ok && sent == 10);
        let got = t.join().unwrap();
        assert!(got[0].starts_with("GET /a") && got[0].contains("X-Test: 1"));
        assert!(got[1].starts_with("POST /up") && got[1].ends_with("zzzzzzzzzz"));
    }

    #[test]
    fn a_damaged_address_stops_nothing() {
        shake::text("https://github.com:443/a/b?c=%20", |u| drop(parse_url(u)));
    }
}
