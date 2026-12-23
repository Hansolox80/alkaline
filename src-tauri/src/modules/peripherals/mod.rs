//! Leitura direta de mouse e teclado (Raw Input), para medir o que o navegador não enxerga: taxa real de
//! leitura, cliques duplicados por desgaste e todas as teclas, inclusive as que o Windows reserva.

mod keyboard;
mod mouse;

use crate::core::lease::Leased;
use crate::core::sys::display::{self, Monitor};
use crate::core::win::{qpc, qpc_freq};
use crate::core::{ApiError, Ctx, Res};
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
    /// Avisa quem espera por teclas novas.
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
        rx.recv_timeout(Duration::from_secs(3))
            .map_err(|_| ApiError::new("O Windows não liberou a leitura direta"))??;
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

/// Registra mouse e teclado em uma janela só de mensagens. O fim da thread desfaz o registro.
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
                // E0 marca as teclas estendidas; E1, só a Pause, que de outra forma pareceria o Ctrl.
                let prefix = if has(RI_KEY_E0) {
                    0xE000
                } else if has(RI_KEY_E1) {
                    0xE100
                } else {
                    0
                };
                // 0xFF são prefixos que o Windows insere em teclas especiais.
                if d.MakeCode != 0 && d.VKey != 0xFF {
                    s.keys.lock().event(d.MakeCode | prefix, has(RI_KEY_BREAK), ms);
                    s.typed.notify_all();
                }
            }
            _ => {}
        }
        // Obrigatório para WM_INPUT em primeiro plano liberar o buffer.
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
    /// Último evento recebido. A resposta espera até haver um mais novo (ou 1 s).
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
    fn abre_e_encerra_a_leitura() {
        let l = Live::start().unwrap();
        assert_ne!(l.thread.load(Ordering::SeqCst), 0);
        let s = l.shared.clone();
        drop(l);
        // A thread solta a sua cópia ao terminar.
        for _ in 0..100 {
            if Arc::strong_count(&s) == 1 {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("a thread de leitura não encerrou");
    }
}
