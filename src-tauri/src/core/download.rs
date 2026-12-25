//! Download of one file, which goes on from where it stopped: a connection that drops, or a download canceled halfway,
//! doesn't lose what already arrived. Only by an explicit action of the person.

use super::http::{Client, Response};
use super::paths::insist;
use super::{fmt, win, ApiError, Res};
use crate::i18n::msg;
use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Attempts in a row without a single new byte.
const TRIES: u32 = 4;
const TIMEOUT_MS: i32 = 30_000;
/// Left free on the drive after the download.
const SPARE: u64 = 200 << 20;

enum Trouble {
    /// Trying again wouldn't change anything.
    Final(ApiError),
    Again(ApiError),
}

fn part(to: &Path) -> PathBuf {
    let mut name = to.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    to.with_file_name(name)
}

/// Which file of the server the part belongs to: its address and its version there.
fn tag(to: &Path) -> PathBuf {
    let mut name = to.file_name().unwrap_or_default().to_os_string();
    name.push(".part.tag");
    to.with_file_name(name)
}

fn size(p: &Path) -> u64 {
    std::fs::metadata(p).map_or(0, |m| m.len())
}

/// Throws away what a download left halfway.
pub fn forget(to: &Path) {
    let _ = std::fs::remove_file(part(to));
    let _ = std::fs::remove_file(tag(to));
}

/// Downloads to `to`, up to `max` bytes. `on` receives what arrived so far and the whole size, when the server says it,
/// and stops with `false`: then the answer is `false`, and the next call goes on from there.
pub fn file(url: &str, to: &Path, max: u64, on: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Res<bool> {
    let part = part(to);
    let mut tries = 0;
    loop {
        let before = size(&part);
        match attempt(url, to, max, on) {
            Ok(false) => return Ok(false),
            Ok(true) => {
                insist(|| std::fs::rename(&part, to))?;
                let _ = std::fs::remove_file(tag(to));
                return Ok(true);
            }
            Err(Trouble::Final(e)) => {
                forget(to);
                return Err(e);
            }
            Err(Trouble::Again(e)) => {
                // A connection that drops but moves forward isn't stuck.
                tries = if size(&part) > before { 1 } else { tries + 1 };
                if tries >= TRIES {
                    return Err(e);
                }
                for _ in 0..(10 << tries) {
                    if !on(size(&part), None) {
                        return Ok(false);
                    }
                    std::thread::sleep(Duration::from_millis(if cfg!(test) { 1 } else { 100 }));
                }
            }
        }
    }
}

fn attempt(url: &str, to: &Path, max: u64, on: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<bool, Trouble> {
    let (part, tag) = (part(to), tag(to));
    let disk = |e: std::io::Error| Trouble::Final(e.into());
    // Without the version there is no way to know if the rest still belongs to the same file.
    let saved = std::fs::read_to_string(&tag).unwrap_or_default();
    let version = saved.strip_prefix(url).and_then(|s| s.strip_prefix('\n')).filter(|v| !v.is_empty());
    let mut start = version.map_or(0, |_| size(&part));
    let headers = match version {
        Some(v) if start > 0 => format!("Range: bytes={start}-\r\nIf-Range: {v}\r\n"),
        _ => String::new(),
    };
    let mut r =
        Client::new(url, TIMEOUT_MS).and_then(|c| c.request("GET", "", &headers, &[])).map_err(Trouble::Again)?;
    let total = match r.status {
        200 => {
            start = 0;
            r.length()
        }
        206 => match r.header("Content-Range").as_deref().and_then(range) {
            Some((from, total)) if from == start => total,
            _ => {
                forget(to);
                return Err(Trouble::Again(ApiError::new(msg::download_cut())));
            }
        },
        // What is saved doesn't fit in the file of the server: start over.
        416 => {
            forget(to);
            return Err(Trouble::Again(ApiError::new(msg::http_status(416))));
        }
        s @ (408 | 425 | 429 | 500..=599) => return Err(Trouble::Again(ApiError::new(msg::http_status(s)))),
        s => return Err(Trouble::Final(ApiError::new(msg::http_status(s)))),
    };
    if total.is_some_and(|t| t > max) {
        return Err(Trouble::Final(ApiError::new(msg::download_too_big())));
    }
    if let (Some(t), Some(free)) = (total, win::free_space(to)) {
        let need = t.saturating_sub(start) + SPARE;
        if free < need {
            return Err(Trouble::Final(ApiError::new(msg::download_no_space(fmt::size(need), fmt::size(free)))));
        }
    }
    if start == 0 {
        let _ = std::fs::write(&tag, version_of(&r).map(|v| format!("{url}\n{v}")).unwrap_or_default());
    }
    // Not `append`: Windows only lets a file opened for plain writing change its size.
    let mut f = OpenOptions::new().create(true).write(true).truncate(false).open(&part).map_err(disk)?;
    f.set_len(start).map_err(disk)?;
    f.seek(SeekFrom::Start(start)).map_err(disk)?;
    let done = copy(&mut r, &mut f, start, max, total, on);
    // What arrived is worth keeping, whatever happened.
    let _ = f.sync_all();
    match done? {
        None => Ok(false),
        Some(n) if total.is_none_or(|t| t == n) => Ok(true),
        Some(_) => Err(Trouble::Again(ApiError::new(msg::download_cut()))),
    }
}

/// Bytes in the file in the end, or `None` if it was asked to stop.
fn copy(
    r: &mut Response,
    f: &mut File,
    start: u64,
    max: u64,
    total: Option<u64>,
    on: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Option<u64>, Trouble> {
    let (mut buf, mut done) = (vec![0u8; 256 << 10], start);
    loop {
        if !on(done, total) {
            return Ok(None);
        }
        let n = r.read(&mut buf).map_err(Trouble::Again)?;
        if n == 0 {
            return Ok(Some(done));
        }
        done += n as u64;
        if done > max {
            return Err(Trouble::Final(ApiError::new(msg::download_too_big())));
        }
        f.write_all(&buf[..n]).map_err(|e| Trouble::Final(e.into()))?;
    }
}

/// What identifies this version of the file. A weak `ETag` doesn't promise the same bytes.
fn version_of(r: &Response) -> Option<String> {
    r.header("ETag").filter(|t| t.starts_with('"')).or_else(|| r.header("Last-Modified"))
}

/// "bytes 100-199/200" → (100, Some(200))
fn range(v: &str) -> Option<(u64, Option<u64>)> {
    let (span, total) = v.trim().strip_prefix("bytes ")?.split_once('/')?;
    Some((span.split_once('-')?.0.parse().ok()?, total.parse().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;
    use std::io::Read;
    use std::net::TcpListener;

    /// Receives a request and returns the headers and the body of the answer.
    type Answer = Box<dyn Fn(&str) -> Vec<u8> + Send>;

    /// Answers each request, in order, and closes in the end.
    fn serve(answers: Vec<Answer>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/f.bin", l.local_addr().unwrap().port());
        let t = std::thread::spawn(move || {
            let mut asked = vec![];
            for answer in answers {
                let (mut s, _) = l.accept().unwrap();
                let (mut b, mut all) = ([0u8; 4096], vec![]);
                while !all.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = s.read(&mut b).unwrap();
                    all.extend(&b[..n]);
                }
                let text = String::from_utf8_lossy(&all).into_owned();
                let _ = s.write_all(&answer(&text));
                asked.push(text);
            }
            asked
        });
        (url, t)
    }

    fn answer(head: &str, body: &[u8]) -> Vec<u8> {
        [format!("HTTP/1.1 {head}\r\nConnection: close\r\n\r\n").as_bytes(), body].concat()
    }

    fn data() -> Vec<u8> {
        (0..700_000u32).map(|i| (i * 7 % 251) as u8).collect()
    }

    #[test]
    fn a_connection_that_drops_goes_on_from_where_it_was() {
        let to = temp_dir("download-drop").join("f.bin");
        let (url, server) = serve(vec![
            // It promises everything and drops after 300 000 bytes.
            Box::new(|_| answer("200 OK\r\nContent-Length: 700000\r\nETag: \"v1\"", &data()[..300_000])),
            Box::new(|_| {
                answer(
                    "206 Partial Content\r\nContent-Length: 400000\r\nContent-Range: bytes 300000-699999/700000",
                    &data()[300_000..],
                )
            }),
        ]);
        let mut seen = vec![];
        assert!(file(&url, &to, 1 << 20, &mut |n, t| (seen.push((n, t)), true).1).unwrap());
        assert!(std::fs::read(&to).unwrap() == data());
        assert_eq!(seen.last(), Some(&(700_000, Some(700_000))));
        let asked = server.join().unwrap();
        assert!(!asked[0].contains("Range:"), "{}", asked[0]);
        assert!(asked[1].contains("Range: bytes=300000-") && asked[1].contains("If-Range: \"v1\""), "{}", asked[1]);
        assert!(!part(&to).exists() && !tag(&to).exists());
    }

    #[test]
    fn a_canceled_download_continues_next_time_and_starts_over_if_the_file_changed() {
        let to = temp_dir("download-cancel").join("f.bin");
        let whole = |v: &'static str| answer(&format!("200 OK\r\nContent-Length: 700000\r\nETag: \"{v}\""), &data());
        // Another version on the server answers 200 with everything, even with the range asked.
        let (url, server) = serve(vec![Box::new(move |_| whole("v1")), Box::new(move |_| whole("v2"))]);
        assert!(!file(&url, &to, 1 << 20, &mut |n, _| n == 0).unwrap());
        assert!(!to.exists() && size(&part(&to)) > 0);
        assert!(file(&url, &to, 1 << 20, &mut |_, _| true).unwrap());
        assert!(std::fs::read(&to).unwrap() == data());
        assert!(server.join().unwrap()[1].contains("Range: bytes="));
    }

    #[test]
    fn refuses_what_is_too_big_or_missing_and_leaves_nothing_behind() {
        let to = temp_dir("download-no").join("f.bin");
        let (url, _server) = serve(vec![
            Box::new(|_| answer("200 OK\r\nContent-Length: 700000", &data())),
            Box::new(|_| answer("200 OK", &data())),
            Box::new(|_| answer("404 Not Found\r\nContent-Length: 0", b"")),
        ]);
        for _ in 0..3 {
            assert!(file(&url, &to, 1000, &mut |_, _| true).is_err());
            assert!(!to.exists() && !part(&to).exists());
        }
    }

    #[test]
    fn gives_up_when_nothing_moves() {
        let to = temp_dir("download-stuck").join("f.bin");
        let busy = || -> Answer { Box::new(|_| answer("503 Service Unavailable\r\nContent-Length: 0", b"")) };
        let (url, server) = serve((0..TRIES).map(|_| busy()).collect());
        let e = file(&url, &to, 1000, &mut |_, _| true).unwrap_err();
        assert!(e.message.to_string().contains("503"), "{e}");
        assert_eq!(server.join().unwrap().len(), TRIES as usize);
    }

    #[test]
    fn reads_the_range_of_the_answer() {
        assert_eq!(range("bytes 100-199/200"), Some((100, Some(200))));
        assert_eq!(range("bytes 0-9/*"), Some((0, None)));
        assert_eq!(range("items 0-9/10"), None);
    }
}
