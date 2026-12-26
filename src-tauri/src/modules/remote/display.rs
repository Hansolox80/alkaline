//! Sends the compact line to an external display through the serial port.

use super::data;
use crate::core::bell::Bell;
use crate::core::serial::Serial;
use crate::core::Ctx;
use crate::i18n::Text;
use parking_lot::Mutex;
use serde::Serialize;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

/// Wait between attempts when the port doesn't open or the cable comes out.
const RETRY: Duration = Duration::from_secs(3);

struct Run {
    /// Closes when it's turned off.
    bell: Bell,
    port: String,
    baud: u32,
    live: Mutex<Live>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Live {
    connected: bool,
    error: Option<Text>,
    /// Last line sent.
    last: Option<String>,
    sent: u64,
}

static RUN: Mutex<Option<Arc<Run>>> = Mutex::new(None);
static SENDER: Relay = Relay(Mutex::new(None));

/// Threads that use the same port, one at a time: each one begins when the one before has let go of it.
struct Relay(Mutex<Option<JoinHandle<()>>>);

impl Relay {
    fn next(&self, work: impl FnOnce() + Send + 'static) {
        let mut last = self.0.lock();
        let before = last.take();
        *last = std::thread::Builder::new()
            .name("display-serial".into())
            .spawn(move || {
                if let Some(t) = before {
                    let _ = t.join();
                }
                work();
            })
            .ok();
    }
}

/// `None` = off.
pub fn live() -> Option<Live> {
    RUN.lock().as_ref().map(|r| r.live.lock().clone())
}

pub fn start(ctx: &Arc<Ctx>, port: &str, baud: u32) {
    let mut run = RUN.lock();
    if run.as_ref().is_some_and(|r| r.port == port && r.baud == baud) {
        return;
    }
    if let Some(r) = run.take() {
        r.bell.close();
    }
    let r = Arc::new(Run { bell: Bell::new(), port: port.into(), baud, live: Mutex::default() });
    *run = Some(r.clone());
    let ctx = ctx.clone();
    SENDER.next(move || {
        while !r.bell.closed() {
            if let Err(e) = send(&ctx, &r) {
                let mut l = r.live.lock();
                l.connected = false;
                l.error = Some(e.message);
            }
            r.bell.rest(RETRY);
        }
    });
}

pub fn stop() {
    if let Some(r) = RUN.lock().take() {
        r.bell.close();
    }
}

/// One line per reading until it's turned off or the port fails.
fn send(ctx: &Arc<Ctx>, r: &Run) -> crate::core::Res<()> {
    let port = Serial::open(&r.port, r.baud)?;
    let _steady = ctx.hub.steady();
    let feed = data::feed(ctx);
    let mut seen = 0;
    {
        let mut l = r.live.lock();
        l.connected = true;
        l.error = None;
    }
    while !r.bell.closed() {
        data::keep_fps(ctx);
        let Some(s) = feed.next(&mut seen, Duration::from_millis(500)) else { continue };
        let line = data::line(&s);
        port.write(format!("{line}\n").as_bytes())?;
        let mut l = r.live.lock();
        l.last = Some(line);
        l.sent += 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::until;

    /// Windows gives a port to one at a time: with a new speed, the old thread still had it for up to half a second, and
    /// the display said "in use" for 3 s.
    #[test]
    fn who_comes_next_waits_for_the_port() {
        static R: Relay = Relay(Mutex::new(None));
        static PORT: Mutex<()> = Mutex::new(());
        static GOT: Mutex<Vec<bool>> = Mutex::new(vec![]);
        for _ in 0..3 {
            R.next(|| {
                let port = PORT.try_lock();
                std::thread::sleep(Duration::from_millis(60));
                GOT.lock().push(port.is_some());
            });
        }
        assert!(until(10, || GOT.lock().len() == 3));
        assert_eq!(*GOT.lock(), [true; 3]);
    }
}
