//! Direct reading of mouse and keyboard (Raw Input), to measure what the browser can't see: real polling rate, clicks
//! duplicated by wear, and every key, including the ones that Windows reserves.

mod keyboard;
mod mouse;

use crate::core::lease::Leased;
use crate::core::sys::display::{self, Monitor};
use crate::core::win::{qpc, qpc_freq};
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::msg;
use parking_lot::{Condvar, Mutex};
use serde::Deserialize;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Shared {
    mouse: Mutex<mouse::Meter>,
    keys: Mutex<keyboard::Meter>,
    /// Wakes up whoever is waiting for new keys.
    typed: Condvar,
}

struct Live {
    shared: Arc<Shared>,
    thread: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
}

static LIVE: Leased<Live> = Leased::new(Duration::from_secs(4));

impl Live {
    fn start() -> Res<Self> {
        let shared = Arc::new(Shared { mouse: Mutex::default(), keys: Mutex::default(), typed: Condvar::new() });
        let (thread, stop) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
        let (tx, rx) = std::sync::mpsc::channel();
        let (s, t, q) = (shared.clone(), thread.clone(), stop.clone());
        std::thread::Builder::new().name("raw-input".into()).spawn(move || unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            t.store(GetCurrentThreadId(), Ordering::SeqCst);
            let _ = tx.send(open());
            pump(&s, &q);
        })?;
        rx.recv_timeout(Duration::from_secs(3)).map_err(|_| ApiError::new(msg::raw_input_refused()))??;
        Ok(Self { shared, thread, stop })
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        unsafe {
            let _ = PostThreadMessageW(self.thread.load(Ordering::SeqCst), WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Registers mouse and keyboard on a message-only window. The end of the thread undoes the registration.
unsafe fn open() -> Res<()> {
    let inst = GetModuleHandleW(None)?;
    let h: HWND = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        w!("STATIC"),
        None,
        WINDOW_STYLE(0),
        0,
        0,
        0,
        0,
        Some(HWND_MESSAGE),
        None,
        Some(inst.into()),
        None,
    )?;
    let dev = |usage| RAWINPUTDEVICE { usUsagePage: 1, usUsage: usage, dwFlags: RIDEV_INPUTSINK, hwndTarget: h };
    RegisterRawInputDevices(&[dev(2), dev(6)], std::mem::size_of::<RAWINPUTDEVICE>() as u32)?;
    Ok(())
}

unsafe fn pump(s: &Shared, stop: &AtomicBool) {
    let tick = 1000.0 / qpc_freq() as f64;
    let header = std::mem::size_of::<RAWINPUTHEADER>() as u32;
    let mut m = MSG::default();
    while !stop.load(Ordering::SeqCst) && GetMessageW(&mut m, None, 0, 0).0 > 0 {
        if m.message != WM_INPUT {
            DispatchMessageW(&m);
            continue;
        }
        let ms = qpc() as f64 * tick;
        let mut raw = RAWINPUT::default();
        let mut size = std::mem::size_of::<RAWINPUT>() as u32;
        let n = GetRawInputData(
            HRAWINPUT(m.lParam.0 as _),
            RID_INPUT,
            Some(&mut raw as *mut _ as *mut _),
            &mut size,
            header,
        );
        if n == u32::MAX || n < header {
            continue;
        }
        match RID_DEVICE_INFO_TYPE(raw.header.dwType) {
            RIM_TYPEMOUSE => {
                let d = &raw.data.mouse;
                let flags = d.Anonymous.Anonymous.usButtonFlags as u32;
                s.mouse.lock().event(raw.header.hDevice.0 as isize, ms, d.lLastX != 0 || d.lLastY != 0, flags);
            }
            RIM_TYPEKEYBOARD => {
                let d = &raw.data.keyboard;
                let has = |f: u32| d.Flags as u32 & f != 0;
                // E0 marks the extended keys; E1, only Pause, which would otherwise look like Ctrl.
                let prefix = if has(RI_KEY_E0) {
                    0xE000
                } else if has(RI_KEY_E1) {
                    0xE100
                } else {
                    0
                };
                // 0xFF are prefixes that Windows inserts in special keys.
                if d.MakeCode != 0 && d.VKey != 0xFF {
                    s.keys.lock().event(d.MakeCode | prefix, has(RI_KEY_BREAK), ms);
                    s.typed.notify_all();
                }
            }
            _ => {}
        }
        // Required for a foreground WM_INPUT to release its buffer.
        DefWindowProcW(m.hwnd, m.message, m.wParam, m.lParam);
    }
}

pub fn monitors(_: &Arc<Ctx>, _: ()) -> Res<Vec<Monitor>> {
    Ok(display::monitors())
}

pub fn mouse(_: &Arc<Ctx>, _: ()) -> Res<mouse::Status> {
    let l = LIVE.get(Live::start)?;
    let now = qpc() as f64 * 1000.0 / qpc_freq() as f64;
    let s = l.shared.mouse.lock().status(now);
    Ok(s)
}

pub fn mouse_reset(_: &Arc<Ctx>, _: ()) -> Res<()> {
    if let Some(l) = LIVE.peek() {
        *l.shared.mouse.lock() = Default::default();
    }
    Ok(())
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct KeysArgs {
    /// Last event received. The answer waits until there is a newer one (or 1 s).
    since: u64,
    wait: bool,
}

pub fn keys(_: &Arc<Ctx>, a: KeysArgs) -> Res<keyboard::Status> {
    let l = LIVE.get(Live::start)?;
    let mut k = l.shared.keys.lock();
    if a.wait && k.seq() <= a.since {
        l.shared.typed.wait_for(&mut k, Duration::from_millis(900));
    }
    Ok(k.status(a.since))
}

pub fn keys_reset(_: &Arc<Ctx>, _: ()) -> Res<()> {
    if let Some(l) = LIVE.peek() {
        l.shared.keys.lock().reset();
    }
    Ok(())
}

pub fn stop() {
    LIVE.release();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_and_closes_the_reading() {
        let l = Live::start().unwrap();
        assert_ne!(l.thread.load(Ordering::SeqCst), 0);
        let s = l.shared.clone();
        drop(l);
        // The thread drops its copy when it ends.
        for _ in 0..100 {
            if Arc::strong_count(&s) == 1 {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("the reading thread didn't end");
    }
}
