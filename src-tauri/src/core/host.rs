//! Native thread with a message pump: single instance, end of session, sleep, global shortcuts and the light Win32
//! windows (overlay and mini-widget).

use super::win::{guarded, process_path, wait_pid_exit, wide, Handle};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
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
    /// Another instance was opened and asked to show this one.
    Show,
    /// The installer asked the app to exit.
    Quit,
    /// Windows is shutting down or ending the session.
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

/// Owner of the single instance. The mutex is released when the process ends.
pub struct Instance(#[allow(dead_code)] Option<Handle>);

/// `None` = another copy of alkaline is open, and two of them would fight for the same sensors and fans.
pub fn claim() -> Option<Instance> {
    unsafe {
        match CreateMutexW(None, false, w!("Local\\alkaline-instance")) {
            Ok(h) => {
                let exists = GetLastError() == ERROR_ALREADY_EXISTS;
                let h = Handle(h);
                (!exists).then_some(Instance(Some(h)))
            }
            // Access denied: the other instance runs elevated.
            Err(_) if running().is_some() => None,
            Err(_) => Some(Instance(None)),
        }
    }
}

/// Window and process of the copy that is open.
fn running() -> Option<(HWND, u32)> {
    let h = unsafe { FindWindowW(CLASS, None) }.ok().filter(|h| !h.is_invalid())?;
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    Some((h, pid))
}

/// Brings up the window of the copy that is open.
pub fn show_running() {
    let Some((h, pid)) = running() else { return };
    unsafe {
        // Lets it take the foreground.
        let _ = AllowSetForegroundWindow(pid);
        let _ = PostMessageW(Some(h), WM_SHOW, WPARAM(0), LPARAM(0));
    }
}

/// Where the copy that is open runs from, when it isn't this same program: the installed one, for whoever opens the
/// portable, or an older version left in the tray.
pub fn running_elsewhere() -> Option<PathBuf> {
    let theirs = PathBuf::from(process_path(running()?.1)?);
    let ours = std::env::current_exe().ok()?;
    (!same_file(&ours, &theirs)).then_some(theirs)
}

fn same_file(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| p.canonicalize().unwrap_or(p.into()).to_string_lossy().to_lowercase();
    real(a) == real(b)
}

/// Asks the open instance to exit and waits for it to end. `true` = none was left open. Leaving this way, instead of
/// killing the process, gives back fans, lights and limits first.
pub fn quit_running(timeout: Duration) -> bool {
    let Some((h, pid)) = running() else { return true };
    unsafe { PostMessageW(Some(h), WM_LEAVE, WPARAM(0), LPARAM(0)) }.is_ok() && wait_pid_exit(pid, timeout)
}

pub fn on_event(f: impl Fn(Event) + Send + Sync + 'static) {
    LISTENERS.lock().push(std::sync::Arc::new(Box::new(f)));
}

fn emit(e: Event) {
    // Copies the list so that a listener can register another one without a deadlock.
    let l: Vec<_> = LISTENERS.lock().clone();
    for f in l {
        guarded(|| f(e));
    }
}

fn hwnd() -> Option<HWND> {
    let h = WINDOW.load(Ordering::SeqCst);
    (h != 0).then_some(HWND(h as *mut _))
}

/// Runs on the native thread. Used to create and update Win32 windows.
pub fn post(f: impl FnOnce() + Send + 'static) {
    TASKS.lock().push_back(Box::new(f));
    if let Some(h) = hwnd() {
        unsafe {
            let _ = PostMessageW(Some(h), WM_RUN, WPARAM(0), LPARAM(0));
        }
    }
}

/// Registers a global shortcut. `false` = another program already uses the combination.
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
            guarded(f);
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

/// Starts the native thread and waits for the hidden window to exist. Only the first call counts: a second thread would
/// receive the requests for windows that belong to the first one.
pub fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(spawn);
}

fn spawn() {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("native-windows".into())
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
            // Invisible top-level window: only that kind receives the shutdown and sleep notices.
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
            // A normal instance, or the installer, has to be able to call the elevated one.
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
        .expect("native thread");
    let _ = rx.recv_timeout(Duration::from_secs(5));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_tasks_on_the_native_thread() {
        start();
        let window = WINDOW.load(Ordering::SeqCst);
        start();
        assert_eq!(WINDOW.load(Ordering::SeqCst), window, "a second start keeps the same thread");
        let (tx, rx) = std::sync::mpsc::channel();
        post(move || {
            let _ = tx.send(std::thread::current().name().map(String::from));
        });
        let name = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(name.as_deref(), Some("native-windows"));
    }

    #[test]
    fn knows_whether_the_open_copy_is_this_one() {
        start();
        let (_, pid) = running().expect("the native thread has its window");
        assert_eq!(pid, std::process::id());
        assert_eq!(running_elsewhere(), None, "the copy that is open is this same program");
        let d = crate::core::paths::temp_dir("copies");
        let (installed, portable) = (d.join("alkaline.exe"), d.join("Portátil"));
        std::fs::create_dir_all(&portable).unwrap();
        let portable = portable.join("alkaline.exe");
        for f in [&installed, &portable] {
            std::fs::write(f, b"MZ").unwrap();
        }
        assert!(!same_file(&installed, &portable));
        assert!(same_file(&installed, &d.join(r"Portátil\..\ALKALINE.exe")), "one file, written in two ways");
    }

    #[test]
    fn a_failure_in_one_task_does_not_take_the_app_down() {
        start();
        let (tx, rx) = std::sync::mpsc::channel();
        post(|| std::panic::panic_any("on purpose"));
        post(move || {
            let _ = tx.send(());
        });
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok(), "the next task still runs");
    }
}
