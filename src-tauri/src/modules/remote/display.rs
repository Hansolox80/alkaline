//! Sends the compact line to an external display through the serial port.

use super::data;
use crate::core::serial::Serial;
use crate::core::Ctx;
use crate::i18n::Text;
use parking_lot::Mutex;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Wait between attempts when the port doesn't open or the cable comes out.
const RETRY: Duration = Duration::from_secs(3);

struct Run {
    stop: AtomicBool,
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
        r.stop.store(true, Ordering::Relaxed);
    }
    let r = Arc::new(Run { stop: AtomicBool::new(false), port: port.into(), baud, live: Mutex::default() });
    *run = Some(r.clone());
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new().name("display-serial".into()).spawn(move || {
        while !r.stop.load(Ordering::Relaxed) {
            if let Err(e) = send(&ctx, &r) {
                let mut l = r.live.lock();
                l.connected = false;
                l.error = Some(e.message);
            }
            for _ in 0..RETRY.as_millis() / 100 {
                if r.stop.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    });
}

pub fn stop() {
    if let Some(r) = RUN.lock().take() {
        r.stop.store(true, Ordering::Relaxed);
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
    while !r.stop.load(Ordering::Relaxed) {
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
