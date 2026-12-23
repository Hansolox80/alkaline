//! Thread nativa com bomba de mensagens: instância única, fim de sessão, suspensão, atalhos globais
//! e as janelas Win32 leves (overlay e mini-widget).

use super::win::{wait_pid_exit, wide, Handle};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("alkaline-host");
const WM_SHOW: u32 = WM_APP + 1;
const WM_RUN: u32 = WM_APP + 2;
const WM_LEAVE: u32 = WM_APP + 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Outra instância foi aberta e pediu para mostrar esta.
    Show,
    /// O instalador pediu para sair.
    Quit,
    /// O Windows está desligando ou encerrando a sessão.
    EndSession,
    Suspend,
    Resume,
    Hotkey(i32),
}

type Listener = Box<dyn Fn(Event) + Send + Sync>;
type Task = Box<dyn FnOnce() + Send>;

static LISTENERS: Mutex<Vec<std::sync::Arc<Listener>>> = Mutex::new(Vec::new());
static TASKS: Mutex<VecDeque<Task>> = Mutex::new(VecDeque::new());
static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Dono da instância única. O mutex é liberado quando o processo termina.
pub struct Instance(#[allow(dead_code)] Option<Handle>);

/// `None` = já existe outra instância, que foi avisada para aparecer.
pub fn claim() -> Option<Instance> {
    unsafe {
        match CreateMutexW(None, false, w!("Local\\alkaline-instancia")) {
            Ok(h) => {
                let exists = GetLastError() == ERROR_ALREADY_EXISTS;
                let h = Handle(h);
                if exists {
                    signal_existing();
                    None
                } else {
                    Some(Instance(Some(h)))
                }
            }
            // Acesso negado: a outra instância roda elevada.
            Err(_) if signal_existing() => None,
            Err(_) => Some(Instance(None)),
        }
    }
}

unsafe fn signal_existing() -> bool {
    match FindWindowW(CLASS, None) {
        Ok(h) if !h.is_invalid() => {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            // Permite que a instância existente assuma o primeiro plano.
            let _ = AllowSetForegroundWindow(pid);
            PostMessageW(Some(h), WM_SHOW, WPARAM(0), LPARAM(0)).is_ok()
        }
        _ => false,
    }
}

/// Pede para a instância aberta sair e espera o fim dela. `true` = nenhuma ficou aberta.
/// Sair por aqui, e não encerrando o processo, devolve ventoinhas, luzes e limites antes.
pub fn quit_running(timeout: Duration) -> bool {
    unsafe {
        let Ok(h) = FindWindowW(CLASS, None) else {
            return true;
        };
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        PostMessageW(Some(h), WM_LEAVE, WPARAM(0), LPARAM(0)).is_ok() && wait_pid_exit(pid, timeout)
    }
}

pub fn on_event(f: impl Fn(Event) + Send + Sync + 'static) {
    LISTENERS.lock().push(std::sync::Arc::new(Box::new(f)));
}

fn emit(e: Event) {
    // Copia a lista para que um ouvinte possa registrar outro sem travar.
    let l: Vec<_> = LISTENERS.lock().clone();
    for f in l {
        f(e);
    }
}

fn hwnd() -> Option<HWND> {
    let h = WINDOW.load(Ordering::SeqCst);
    (h != 0).then_some(HWND(h as *mut _))
}

/// Executa na thread nativa. Usado para criar e atualizar janelas Win32.
pub fn post(f: impl FnOnce() + Send + 'static) {
    TASKS.lock().push_back(Box::new(f));
    if let Some(h) = hwnd() {
        unsafe {
            let _ = PostMessageW(Some(h), WM_RUN, WPARAM(0), LPARAM(0));
        }
    }
}

/// Registra um atalho global. `false` = outro programa já usa a combinação.
pub fn register_hotkey(id: i32, mods: HOT_KEY_MODIFIERS, vk: u32) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    post(move || {
        let ok = hwnd().is_some_and(|h| unsafe { RegisterHotKey(Some(h), id, mods, vk).is_ok() });
        let _ = tx.send(ok);
    });
    rx.recv_timeout(Duration::from_secs(2)).unwrap_or(false)
}

pub fn unregister_hotkey(id: i32) {
    post(move || {
        if let Some(h) = hwnd() {
            unsafe {
                let _ = UnregisterHotKey(Some(h), id);
            }
        }
    });
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_SHOW => emit(Event::Show),
        WM_LEAVE => emit(Event::Quit),
        WM_RUN => loop {
            let Some(f) = TASKS.lock().pop_front() else {
                break;
            };
            f();
        },
        WM_HOTKEY => emit(Event::Hotkey(w.0 as i32)),
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_ENDSESSION if w.0 != 0 => emit(Event::EndSession),
        WM_POWERBROADCAST => match w.0 as u32 {
            PBT_APMSUSPEND => emit(Event::Suspend),
            PBT_APMRESUMEAUTOMATIC => emit(Event::Resume),
            _ => {}
        },
        _ => return DefWindowProcW(h, msg, w, l),
    }
    LRESULT(0)
}

/// Sobe a thread nativa e espera a janela oculta existir.
pub fn start() {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("janelas-nativas".into())
        .spawn(move || unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let inst = GetModuleHandleW(None).unwrap_or_default();
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: inst.into(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&class);
            let title = wide("alkaline");
            // Janela de nível superior invisível: só ela recebe avisos de desligamento e suspensão.
            let h = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(inst.into()),
                None,
            );
            let Ok(h) = h else {
                let _ = tx.send(());
                return;
            };
            // Uma instância comum, ou o instalador, precisa conseguir chamar a elevada.
            for m in [WM_SHOW, WM_LEAVE] {
                let _ = ChangeWindowMessageFilterEx(h, m, MSGFLT_ALLOW, None);
            }
            WINDOW.store(h.0 as isize, Ordering::SeqCst);
            let _ = tx.send(());
            let _ = PostMessageW(Some(h), WM_RUN, WPARAM(0), LPARAM(0));
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        })
        .expect("thread nativa");
    let _ = rx.recv_timeout(Duration::from_secs(5));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executa_tarefas_na_thread_nativa() {
        start();
        let (tx, rx) = std::sync::mpsc::channel();
        post(move || {
            let _ = tx.send(std::thread::current().name().map(String::from));
        });
        let name = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(name.as_deref(), Some("janelas-nativas"));
    }
}
