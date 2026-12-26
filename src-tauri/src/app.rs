//! Window, tray and life cycle.
//!
//! WebView2 runs in processes of its own and accounts for most of the memory. That's why, on going to the tray, the
//! window is destroyed; only the backend stays active.

use crate::core::config::{Config, WindowBounds};
use crate::core::heavy::Heavy;
use crate::core::host::{self, Event};
use crate::core::paths::Paths;
use crate::core::reg::{self, Hive};
use crate::core::win::{guarded, idle_for, wait_pid_exit};
use crate::core::{dialogs, elevation, errlog, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use crate::{modules, routes, webview2};
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, CheckMenuItemBuilder, MenuBuilder, MenuItem, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::PageLoadEvent;
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent, Wry,
};

const MAIN: &str = "main";
/// Full-screen monitor tests.
const LAB: &str = "lab";
/// 3D scenes for stress and benchmark.
const SCENE: &str = "scene";

/// Cuts WebView2 processes and services that the app doesn't use.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,msEdgeSidebarV2,\
SpareRendererForSitePerProcess,Translate,MediaRouter,OptimizationHints,CalculateNativeWinOcclusion --renderer-process-limit=1 \
--disable-extensions --disable-background-networking --disable-component-update --disable-sync --no-pings \
--autoplay-policy=no-user-gesture-required";

/// Only on the main window, which has no 3D. Measured on a real PC: from 218 to 116 MB with the window open, 5 MB less
/// with the network in the same process, and 1 MB less without the 3D that the processor would draw. `expose-gc` lets
/// the interface release the memory of the previous screen (`lib/memory.ts`), and the other two let go of what the engine
/// compiled for the screens that nobody opened for a minute: 2.4 MB less after going around all of them.
const LEAN_ARGS: &str = "--disable-gpu --disable-software-rasterizer --enable-low-end-device-mode \
--enable-features=NetworkServiceInProcess2 --js-flags=--expose-gc,--flush-baseline-code,--bytecode-old-time=60";

/// For the 3D scenes: uses the dedicated GPU on hybrid PCs and doesn't slow down with the window covered.
const GPU_ARGS: &str = "--force_high_performance_gpu --ignore-gpu-blocklist --disable-backgrounding-occluded-windows \
--disable-renderer-backgrounding --disable-background-timer-throttling";

#[derive(Default)]
pub struct Launch {
    /// Everything that came in the command line, to hand over to an elevated copy.
    pub args: Vec<String>,
    pub tab: Option<String>,
    pub wait_pid: Option<u32>,
    pub minimized: bool,
    /// Step of the first setup to go on from, after a restart as Administrator.
    pub setup: Option<u8>,
    /// Data folder of the account that started the setup.
    pub setup_from: Option<PathBuf>,
    /// Replaces the WebView2 arguments. Used to measure the memory use of each option.
    pub browser_args: Option<String>,
}

/// By then the first questions about the PC are over, with or without a window.
const STARTED: Duration = Duration::from_secs(20);

static EXTRA_ARGS: OnceLock<String> = OnceLock::new();
/// Step of the setup for the next window; 0 = none. Only the first window after the restart goes on with it.
static SETUP: AtomicU8 = AtomicU8::new(0);
/// Windows was already asked for Administrator, by this process or by the one that opened it.
static ASKED: AtomicBool = AtomicBool::new(false);
/// The person said no to the prompt of "always as Administrator". The next window tells what that means.
static DECLINED: AtomicBool = AtomicBool::new(false);

struct State(Arc<Ctx>);

#[tauri::command]
async fn api(
    state: tauri::State<'_, State>,
    cmd: String,
    args: Option<Value>,
) -> Result<tauri::ipc::Response, ApiError> {
    let ctx = state.0.clone();
    // No command runs on the main thread: a slow drive can't freeze the window.
    tauri::async_runtime::spawn_blocking(move || routes::dispatch(&ctx, &cmd, args.unwrap_or(Value::Null)))
        .await
        .map_err(|_| ApiError::new(msg::command_crashed()))?
        .map(tauri::ipc::Response::new)
}

/// Live image of a benchmark or of the overlay, as raw bytes.
#[tauri::command(async)]
fn frame(state: tauri::State<'_, State>, source: String) -> tauri::ipc::Response {
    tauri::ipc::Response::new(routes::image(&state.0, &source))
}

pub fn run(launch: Launch) {
    if let Some(pid) = launch.wait_pid {
        wait_pid_exit(pid, Duration::from_secs(15));
    }
    let paths = Paths::discover();
    let config = Config::load(&paths);
    config.speak();
    let Some(_instance) = host::claim().or_else(|| take_over(launch.minimized)) else {
        return;
    };
    errlog::install(&paths.root);
    ASKED.store(launch.args.iter().any(|a| a == elevation::ATTEMPT), Ordering::SeqCst);
    // Before WebView2 and the window, so that nothing is loaded twice. In the tray at sign-in nobody is waiting for a
    // prompt: it's left for when the person opens the window.
    if !launch.minimized
        && ask_for_admin(&config, elevation::is_elevated(), || elevation::reopen_as_admin(&launch.args))
    {
        return;
    }
    if !webview2::ensure() {
        return;
    }
    if let Some(a) = launch.browser_args {
        let _ = EXTRA_ARGS.set(a);
    }
    host::start();
    let ctx = Ctx::new(paths);
    if let Some(t) = &launch.tab {
        let _ = ctx.update_config(|c| c.last_tab = t.clone());
    }
    if let Some(step) = launch.setup {
        resume_setup(&ctx, step, launch.setup_from);
    }
    ctx.start_telemetry();
    modules::start_background(&ctx);

    let minimized = launch.minimized || (ctx.config().start_minimized && launch.tab.is_none());
    let setup_ctx = ctx.clone();
    let app = tauri::Builder::default()
        .manage(State(ctx.clone()))
        .invoke_handler(tauri::generate_handler![api, frame])
        .setup(move |app| {
            let h = app.handle().clone();
            setup_ctx.set_app(h.clone());
            build_tray(&h, &setup_ctx)?;
            let c = setup_ctx.clone();
            host::on_event(move |e| match e {
                Event::Show => show_window(&h, &c),
                Event::Quit => h.exit(0),
                Event::EndSession => shutdown(&c),
                _ => {}
            });
            if minimized {
                trim_in(STARTED);
            } else {
                show_window(app.handle(), &setup_ctx);
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            match e {
                WindowEvent::CloseRequested { .. } if w.label() == MAIN => {
                    let ctx = w.state::<State>().0.clone();
                    save_bounds(w.app_handle(), &ctx);
                    if !ctx.config().close_to_tray {
                        w.app_handle().exit(0);
                    }
                }
                WindowEvent::Focused(on) if w.label() == MAIN => focus_changed(w.app_handle(), *on),
                // The size that comes with the event isn't zero in a minimized window without a frame.
                WindowEvent::Resized(_) if w.label() == MAIN => {
                    show_page(w.app_handle(), !w.is_minimized().unwrap_or(false));
                }
                WindowEvent::Destroyed => {
                    match w.label() {
                        // No heavy test goes on without the screen that controls it.
                        MAIN => drop(std::thread::spawn(modules::stop_tests)),
                        SCENE => modules::scene_closed(),
                        _ => {}
                    }
                    // WebView2 still releases resources for a few moments.
                    trim_in(Duration::from_secs(3));
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to start the window");
    app.run(move |_, e| match e {
        // Without an exit code: the last window was destroyed, but the app stays in the tray.
        RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
        RunEvent::Exit => shutdown(&ctx),
        _ => {}
    });
}

/// Another copy of alkaline is open. If it's this same program, its window comes up. If it runs from another folder, such
/// as the installed one for whoever opens the portable, the person chooses: showing that one without a word would look
/// like this one had opened.
fn take_over(minimized: bool) -> Option<host::Instance> {
    // At sign-in nobody is waiting for a window.
    if minimized {
        return None;
    }
    let close =
        host::running_elsewhere().is_some_and(|p| dialogs::confirm(&msg::app_other_copy(p.display().to_string())));
    if close && host::quit_running(Duration::from_secs(20)) {
        return host::claim();
    }
    host::show_running();
    None
}

/// "Always as Administrator": asks Windows, once per process. `true` = the elevated copy takes over from here.
fn ask_for_admin(c: &Config, elevated: bool, open: impl FnOnce() -> Res<()>) -> bool {
    if !c.always_admin || elevated || ASKED.swap(true, Ordering::SeqCst) {
        return false;
    }
    let taken = open().is_ok();
    DECLINED.store(!taken, Ordering::SeqCst);
    taken
}

/// Goes on with the first setup after a restart as Administrator. On a standard account, the administrator is somebody
/// else, with settings of their own: the choices made so far come along, unless that account already made its choices.
fn resume_setup(ctx: &Ctx, step: u8, from: Option<PathBuf>) {
    if elevation::other_account().is_some() {
        if ctx.config().onboarding_completed {
            return;
        }
        if let Some(dir) = from.filter(|d| d.is_dir()) {
            let theirs = Config::load(&Paths::at(dir));
            let _ = ctx.update_config(|c| c.adopt(theirs));
        }
    }
    SETUP.store(step, Ordering::SeqCst);
}

/// When the open window can do with less memory. It goes on showing the readings, with only what it uses for that.
#[derive(Default)]
struct Calm {
    /// Behind another program for half a minute, a game for example.
    behind: bool,
    /// Nobody touched the PC for a while.
    alone: bool,
    low: bool,
}

static CALM: Mutex<Calm> = Mutex::new(Calm { behind: false, alone: false, low: false });
/// When the window opened.
static OPENED: Mutex<Option<Instant>> = Mutex::new(None);
const REST: Duration = Duration::from_secs(60);

impl Calm {
    /// `Some` = the window needs less memory from now on, or needs all of it again.
    fn now(&mut self, change: impl FnOnce(&mut Self)) -> Option<bool> {
        change(self);
        let low = self.behind || self.alone;
        (std::mem::replace(&mut self.low, low) != low).then_some(low)
    }
}

/// Is there nobody using the PC? `idle` is the time since the last key or movement of the mouse. A test that runs for
/// minutes has somebody looking at it, and keeps the display on for that.
fn alone(idle: Duration, open: Duration, testing: bool) -> bool {
    !testing && idle.min(open) >= REST
}

/// When the person went to another screen, until the memory of the ones before it goes back to Windows. Each kind of
/// question loads libraries of its own, and most of that isn't touched again.
#[derive(Default)]
struct Stay(Option<Instant>);

static SCREEN: Mutex<Stay> = Mutex::new(Stay(None));
/// How long the person stays on a screen before that.
const STAY: Duration = Duration::from_secs(20);

impl Stay {
    fn opened(&mut self, now: Instant) {
        self.0 = Some(now);
    }

    /// `true` once for each change, when it's time.
    fn over(&mut self, now: Instant, testing: bool) -> bool {
        !testing && self.0.take_if(|t| now.duration_since(*t) >= STAY).is_some()
    }
}

/// The person went to another screen.
pub fn screen_opened() {
    SCREEN.lock().opened(Instant::now());
}

fn calm(app: &AppHandle, change: impl FnOnce(&mut Calm)) {
    let Some(low) = CALM.lock().now(change) else { return };
    browser_memory(app, false);
    if low {
        trim_memory();
    }
}

fn focus_changed(app: &AppHandle, on: bool) {
    static TURN: AtomicU32 = AtomicU32::new(0);
    let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    if on {
        return calm(app, |c| c.behind = false);
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(30));
        if TURN.load(Ordering::SeqCst) == turn && app.get_webview_window(MAIN).is_some() {
            calm(&app, |c| c.behind = true);
        }
    });
}

/// Goes with each reading that the window gets, which is when it notices that the person left or came back. `true` =
/// nobody is there.
pub fn look_around(app: &AppHandle) -> bool {
    let open = OPENED.lock().map_or(Duration::ZERO, |t| t.elapsed());
    let testing = Heavy::current().is_some();
    let alone = alone(idle_for(), open, testing);
    calm(app, |c| c.alone = alone);
    if SCREEN.lock().over(Instant::now(), testing) {
        give_back(app);
    }
    alone
}

/// The page of a minimized window still believes that it's visible, and would go on receiving the readings. WebView2
/// leaves it to the app to say so: https://learn.microsoft.com/microsoft-edge/webview2/reference/win32/icorewebview2controller
fn show_page(app: &AppHandle, on: bool) {
    static HIDDEN: AtomicBool = AtomicBool::new(false);
    if HIDDEN.swap(!on, Ordering::SeqCst) != on {
        return;
    }
    let Some(w) = app.get_webview_window(MAIN) else { return };
    let _ = w.with_webview(move |v| unsafe {
        let _ = v.controller().SetIsVisible(on);
    });
}

/// Tells the browser how much memory the window needs now, or for a moment the `opposite`.
fn browser_memory(app: &AppHandle, opposite: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use windows::core::Interface;
    let Some(w) = app.get_webview_window(MAIN) else { return };
    // Old versions of WebView2 don't have this control.
    let _ = w.with_webview(move |v| unsafe {
        // Asked here, in the thread of the window, so that the last one to arrive always brings what counts now.
        let low = CALM.lock().low != opposite;
        let level = if low {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        };
        if let Ok(c) = v.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_19>()) {
            let _ = c.SetMemoryUsageTargetLevel(level);
        }
    });
}

/// Sends a message in JSON to the page of the main window. `false` = there is no window.
pub fn tell(app: &AppHandle, message: String) -> bool {
    let Some(w) = app.get_webview_window(MAIN) else { return false };
    let sent = w.with_webview(move |v| unsafe {
        if let Ok(c) = v.controller().CoreWebView2() {
            let _ = c.PostWebMessageAsJson(&windows::core::HSTRING::from(message));
        }
    });
    sent.is_ok()
}

/// Gives Windows back the memory that was only used until now, such as the one of the start: libraries, WMI and the
/// questions about the hardware.
fn trim_in(time: Duration) {
    std::thread::spawn(move || {
        std::thread::sleep(time);
        trim_memory();
    });
}

/// Gives Windows back what the last screens used and nobody touches anymore: of the program and of the browser, which only
/// looks for it at the moment when it hears that the window needs less.
fn give_back(app: &AppHandle) {
    trim_memory();
    let app = app.clone();
    std::thread::spawn(move || {
        browser_memory(&app, true);
        std::thread::sleep(Duration::from_millis(300));
        browser_memory(&app, false);
    });
}

/// Gives Windows back the memory that isn't in use.
pub fn trim_memory() {
    use windows::Win32::System::Memory::{GetProcessHeap, HeapCompact, HEAP_FLAGS};
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    unsafe {
        if let Ok(h) = GetProcessHeap() {
            HeapCompact(h, HEAP_FLAGS(0));
        }
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

fn shutdown(ctx: &Arc<Ctx>) {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::SeqCst) {
        return;
    }
    modules::shutdown(ctx);
    ctx.hub.shutdown();
    ctx.hub.sidecar.lock().stop();
}

/// Shows the window, creating it if it's only in the tray.
pub fn show_window(app: &AppHandle, ctx: &Arc<Ctx>) {
    if let (Some(t), Ok(i)) = (app.tray_by_id("tray"), tray_icon()) {
        // The theme of the taskbar may have changed since the last time it opened.
        let _ = t.set_icon(Some(i));
    }
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    static CREATING: AtomicBool = AtomicBool::new(false);
    if CREATING.swap(true, Ordering::SeqCst) {
        return;
    }
    let (app, ctx) = (app.clone(), ctx.clone());
    // Creating the window inside an event handler freezes WebView2; a thread of its own avoids that.
    std::thread::spawn(move || {
        // After an internal failure too, the next click has to be able to try again.
        guarded(|| {
            let c = ctx.config();
            if ask_for_admin(&c, ctx.elevated, || elevation::relaunch_as_admin(&c.last_tab, None)) {
                return app.exit(0);
            }
            if let Err(e) = create_window(&app, &ctx) {
                eprintln!("alkaline: failed to create the window: {e}");
            }
        });
        CREATING.store(false, Ordering::SeqCst);
    });
}

/// What a page needs before the first answer of the backend: `__ALKALINE__`, declared in `src/lib/ipc.ts`.
fn boot(ctx: &Ctx, setup: Option<u8>, lab: Option<&Lab>) -> String {
    let c = ctx.config();
    let boot = json!({
        "declined": lab.is_none() && DECLINED.swap(false, Ordering::SeqCst),
        "theme": c.theme,
        "tab": c.last_tab,
        "elevated": ctx.elevated,
        "lang": c.language,
        "units": units(&c),
        "setup": setup,
        "lab": lab,
    });
    format!("window.__ALKALINE__ = {boot};")
}

/// Step of the first setup that a new window opens on: the one where a restart as Administrator left it, or the first
/// one for as long as nobody finishes or skips it.
fn setup_step(resumed: u8, c: &Config) -> Option<u8> {
    match resumed {
        0 => (!c.onboarding_completed).then_some(1),
        step => Some(step),
    }
}

fn units(c: &Config) -> Value {
    json!({ "temp": c.temperature_unit, "currency": c.currency })
}

fn create_window(app: &AppHandle, ctx: &Arc<Ctx>) -> tauri::Result<()> {
    *CALM.lock() = Calm::default();
    *OPENED.lock() = Some(Instant::now());
    let cfg = ctx.config();
    let light = cfg.theme == "light";
    let setup = setup_step(SETUP.swap(0, Ordering::SeqCst), &cfg);
    let bg = if light { (0xF4, 0xF5, 0xF7) } else { (0x1A, 0x1D, 0x20) };
    let screen = app.primary_monitor().ok().flatten();
    let ((width, height), (least_w, least_h)) =
        window_sizes(screen.map(|m| m.work_area().size.to_logical::<f64>(m.scale_factor()).into()));
    let mut w = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()));
    if let Some(folder) = ctx.paths.browser(MAIN) {
        w = w.data_directory(folder);
    }
    let w = w
        .title("alkaline")
        .inner_size(width, height)
        .min_inner_size(least_w, least_h)
        .center()
        .decorations(false)
        .shadow(true)
        .visible(false)
        .background_color(tauri::window::Color(bg.0, bg.1, bg.2, 255))
        .zoom_hotkeys_enabled(false)
        .disable_drag_drop_handler()
        .additional_browser_args(&format!("{BROWSER_ARGS} {LEAN_ARGS} {}", EXTRA_ARGS.get().map_or("", String::as_str)))
        .initialization_script(boot(ctx, setup, None))
        .on_page_load(|w, p| {
            // Only appears after loading, so as not to flash an empty window.
            if p.event() == PageLoadEvent::Finished {
                let _ = w.show();
                let _ = w.set_focus();
                trim_in(STARTED);
            }
        })
        .build()?;
    let monitors: Vec<(Area, Area)> = w
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| (Area::of(*m.position(), *m.size()), Area::of(m.work_area().position, m.work_area().size)))
        .collect();
    if let Some(b) = cfg.window.and_then(|b| placed(&b, &monitors)) {
        let _ = w.set_size(PhysicalSize::new(b.width, b.height));
        let _ = w.set_position(PhysicalPosition::new(b.x, b.y));
        if b.maximized {
            let _ = w.maximize();
        }
    }
    Ok(())
}

/// Separate window for what needs the GPU: monitor tests and 3D scenes. See `src/lab/Lab.tsx`.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Lab {
    view: String,
    /// Target monitor, e.g. `\\.\DISPLAY1`. Without it, uses the main one.
    #[serde(default)]
    device: Option<String>,
    /// Options of the scene, passed on to the page.
    #[serde(default)]
    options: Value,
}

/// Each type uses its own WebView2 profile: different arguments can't share the same data folder.
fn lab_window(app: &AppHandle, ctx: &Arc<Ctx>, label: &str, lab: &Lab, args: &str) -> Res<tauri::WebviewWindow> {
    let err = |e: tauri::Error| ApiError::new(e.to_string());
    let folder = match ctx.paths.browser(label) {
        Some(folder) => folder,
        None => app.path().app_local_data_dir().map_err(err)?.join(label),
    };
    let monitor = label == LAB;
    WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
        .title("alkaline")
        .inner_size(1280.0, 760.0)
        .center()
        .decorations(false)
        .shadow(!monitor)
        .skip_taskbar(monitor)
        .always_on_top(monitor)
        .visible(false)
        .background_color(tauri::window::Color(0, 0, 0, 255))
        .zoom_hotkeys_enabled(false)
        .disable_drag_drop_handler()
        .data_directory(folder)
        .additional_browser_args(args)
        .initialization_script(boot(ctx, None, Some(lab)))
        .on_page_load(|w, p| {
            if p.event() == PageLoadEvent::Finished {
                let _ = w.show();
                let _ = w.set_focus();
            }
        })
        .build()
        .map_err(err)
}

pub fn open_lab(app: &AppHandle, ctx: &Arc<Ctx>, lab: Lab) -> Res<()> {
    if let Some(w) = app.get_webview_window(LAB) {
        let _ = w.set_focus();
        return Ok(());
    }
    let w = lab_window(app, ctx, LAB, &lab, BROWSER_ARGS)?;
    let monitors = w.available_monitors().unwrap_or_default();
    if let Some(m) = monitors.iter().find(|m| m.name() == lab.device.as_ref()) {
        let _ = w.set_position(*m.position());
    }
    w.set_fullscreen(true).map_err(|e| ApiError::new(e.to_string()))
}

pub fn close_lab(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LAB) {
        let _ = w.close();
    }
}

/// 3D window opened by a test. Closes together with it.
pub struct Scene(Option<AppHandle>);

impl Scene {
    pub fn open(ctx: &Arc<Ctx>, view: &str, options: Value) -> Res<Self> {
        let Some(app) = ctx.app() else {
            // On the development bridge, the page is opened separately.
            return if cfg!(debug_assertions) {
                Ok(Self(None))
            } else {
                Err(ApiError::unsupported(msg::scene_needs_window()))
            };
        };
        // The window of the previous test may still be closing.
        for _ in 0..50 {
            if app.get_webview_window(SCENE).is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let lab = Lab { view: view.into(), device: None, options };
        lab_window(app, ctx, SCENE, &lab, &format!("{BROWSER_ARGS} {GPU_ARGS}"))?;
        Ok(Self(Some(app.clone())))
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        if let Some(w) = self.0.as_ref().and_then(|a| a.get_webview_window(SCENE)) {
            let _ = w.destroy();
        }
    }
}

/// "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Laptop GPU (0x0000249D) Direct3D11 vs_5_0 ps_5_0, D3D11)" → just the name.
pub fn clean_renderer(r: &str) -> String {
    let inner = r.strip_prefix("ANGLE (").and_then(|s| s.split(", ").nth(1)).unwrap_or(r);
    let end = [" (0x", " Direct3D", " OpenGL", " Vulkan"].iter().filter_map(|m| inner.find(m)).min();
    inner[..end.unwrap_or(inner.len())].trim().to_string()
}

/// Size of the window of the first time and the smallest one that it accepts, in points. `room` is the screen without the
/// taskbar: a small one, or a large scale in Windows, has less of it than the design asks for.
fn window_sizes(room: Option<(f64, f64)>) -> ((f64, f64), (f64, f64)) {
    let within = |w: f64, h: f64| room.map_or((w, h), |r| (w.min(r.0), h.min(r.1)));
    (within(1360.0, 880.0), within(1040.0, 680.0))
}

/// Part of the desktop, in pixels.
#[derive(Clone, Copy)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Area {
    fn of(position: PhysicalPosition<i32>, size: PhysicalSize<u32>) -> Self {
        Self { x: position.x, y: position.y, w: size.width as i32, h: size.height as i32 }
    }
}

/// Where the window opens again: where it was, as long as the middle of its title bar is still on a monitor. Each one comes
/// with its part without the taskbar, and a window larger than that part takes all of it.
fn placed(b: &WindowBounds, monitors: &[(Area, Area)]) -> Option<WindowBounds> {
    let (cx, cy) = (b.x.saturating_add(b.width as i32 / 2), b.y.saturating_add(20));
    let on = |a: &Area| cx >= a.x && cx < a.x + a.w && cy >= a.y && cy < a.y + a.h;
    let (_, work) = monitors.iter().find(|(full, _)| on(full)).filter(|_| b.width >= 400 && b.height >= 300)?;
    let mut to = *b;
    if b.width as i32 > work.w {
        (to.x, to.width) = (work.x, work.w as u32);
    }
    if b.height as i32 > work.h {
        (to.y, to.height) = (work.y, work.h as u32);
    }
    Some(to)
}

fn save_bounds(app: &AppHandle, ctx: &Ctx) {
    let Some(w) = app.get_webview_window(MAIN) else {
        return;
    };
    if w.is_minimized().unwrap_or(false) {
        return;
    }
    let maximized = w.is_maximized().unwrap_or(false);
    let _ = ctx.update_config(|c| {
        if maximized {
            // Keeps the previous normal size for when the window is restored.
            if let Some(b) = c.window.as_mut() {
                b.maximized = true;
            }
        } else if let (Ok(p), Ok(s)) = (w.outer_position(), w.inner_size()) {
            c.window = Some(WindowBounds { x: p.x, y: p.y, width: s.width, height: s.height, maximized: false });
        }
    });
}

/// Actions of the custom title bar. Returns whether the window is maximized.
pub fn window_action(app: &AppHandle, ctx: &Arc<Ctx>, action: &str) -> Res<bool> {
    let w = app.get_webview_window(MAIN).ok_or_else(|| ApiError::new(Text::plain("The window isn't open")))?;
    let r = match action {
        "minimize" => w.minimize(),
        "toggleMaximize" => match w.is_maximized() {
            Ok(true) => w.unmaximize(),
            _ => {
                save_bounds(app, ctx);
                w.maximize()
            }
        },
        "close" => w.close(),
        // Stays only in the tray, even when the close button exits the app.
        "tray" => {
            save_bounds(app, ctx);
            w.destroy()
        }
        "quit" => {
            app.exit(0);
            Ok(())
        }
        "state" => Ok(()),
        _ => return Err(ApiError::invalid(Text::plain("Unknown window action"))),
    };
    r.map_err(|e| ApiError::new(e.to_string()))?;
    Ok(w.is_maximized().unwrap_or(false))
}

/// An item of the tray menu that turns something on or off.
struct Switch {
    item: CheckMenuItem<Wry>,
    /// State drawn in the menu; 2 = needs redrawing.
    shown: AtomicU8,
    label: fn() -> Text,
}

impl Switch {
    fn new(app: &AppHandle, id: &str, label: fn() -> Text) -> tauri::Result<Self> {
        let item = CheckMenuItemBuilder::with_id(id, label().to_string()).build(app)?;
        Ok(Self { item, shown: AtomicU8::new(2), label })
    }

    fn draw(&self, on: bool) {
        if self.shown.swap(on as u8, Ordering::Relaxed) != on as u8 {
            let _ = self.item.set_checked(on);
        }
    }

    /// Windows ticks the item by itself on click, even when the change fails.
    fn redraw(&self) {
        self.shown.store(2, Ordering::Relaxed);
    }
}

struct Tray {
    open: MenuItem<Wry>,
    overlay: Switch,
    widget: Switch,
    eco: Switch,
    exit: MenuItem<Wry>,
}

static TRAY: OnceLock<Tray> = OnceLock::new();

/// The language or the unit changed. The screens that asked already know; the tray and the test windows find out here.
pub fn words_changed(app: &AppHandle, c: &Config) {
    if let Some(t) = TRAY.get() {
        let _ = t.open.set_text(msg::tray_open().to_string());
        let _ = t.exit.set_text(msg::tray_exit().to_string());
        for s in [&t.overlay, &t.widget, &t.eco] {
            let _ = s.item.set_text((s.label)().to_string());
        }
    }
    let detail = json!({ "lang": c.language, "units": units(c) });
    for w in [LAB, SCENE].iter().filter_map(|l| app.get_webview_window(l)) {
        let _ = w.eval(format!("dispatchEvent(new CustomEvent('alkaline-words', {{ detail: {detail} }}))"));
    }
}

/// Called by the tray menu. If it doesn't work, opens the screen of the mode, which explains why.
fn toggle_eco(app: AppHandle) {
    let ctx = app.state::<State>().0.clone();
    std::thread::spawn(move || {
        if modules::eco::toggle(&ctx).is_err() {
            let _ = ctx.update_config(|c| c.last_tab = "bench.eco".into());
            show_window(&app, &ctx);
        }
        if let Some(t) = TRAY.get() {
            t.eco.redraw();
        }
    });
}

fn build_tray(app: &AppHandle, ctx: &Arc<Ctx>) -> tauri::Result<()> {
    let items = Tray {
        open: MenuItemBuilder::with_id("open", msg::tray_open().to_string()).build(app)?,
        overlay: Switch::new(app, "overlay", msg::tray_overlay)?,
        widget: Switch::new(app, "widget", msg::tray_widget)?,
        eco: Switch::new(app, "eco", msg::tray_eco)?,
        exit: MenuItemBuilder::with_id("quit", msg::tray_exit().to_string()).build(app)?,
    };
    let tray = TRAY.get_or_init(|| items);
    let menu = MenuBuilder::new(app)
        .item(&tray.open)
        .separator()
        .items(&[&tray.overlay.item, &tray.widget.item, &tray.eco.item])
        .separator()
        .item(&tray.exit)
        .build()?;
    // They also change in other ways: screens, shortcut, history of changes and the menu of the widget itself.
    let weak = Arc::downgrade(ctx);
    ctx.hub.subscribe(move |_| {
        tray.overlay.draw(modules::overlay::is_on());
        tray.widget.draw(modules::widget::is_on());
        tray.eco.draw(weak.upgrade().is_some_and(|c| modules::eco::is_on(&c)));
    });
    let mut t = TrayIconBuilder::with_id("tray")
        .tooltip("alkaline")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, e| match e.id().as_ref() {
            "open" => show_window(app, &app.state::<State>().0.clone()),
            "eco" => toggle_eco(app.clone()),
            "overlay" => {
                if modules::overlay::is_on() {
                    modules::overlay::turn_off();
                } else {
                    modules::overlay::turn_on(&app.state::<State>().0);
                }
                tray.overlay.redraw();
            }
            "widget" => {
                modules::widget::turn(&app.state::<State>().0, !modules::widget::is_on());
                tray.widget.redraw();
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|t, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                let app = t.app_handle();
                show_window(app, &app.state::<State>().0.clone());
            }
        });
    t = t.icon(tray_icon()?);
    t.build(app)?;
    Ok(())
}

/// Light strokes on a dark taskbar and vice versa.
fn tray_icon() -> tauri::Result<Image<'static>> {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let light_bar = reg::read_u32(Hive::Hkcu, key, "SystemUsesLightTheme") == Some(1);
    Image::from_bytes(if light_bar {
        include_bytes!("../icons/tray-dark.png")
    } else {
        include_bytes!("../icons/tray-light.png")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_window_never_goes_behind_the_taskbar() {
        assert_eq!(window_sizes(None), ((1360.0, 880.0), (1040.0, 680.0)));
        assert_eq!(window_sizes(Some((2560.0, 1392.0))), ((1360.0, 880.0), (1040.0, 680.0)));
        // 1920×1080 at 125% and at 150%.
        assert_eq!(window_sizes(Some((1536.0, 816.0))), ((1360.0, 816.0), (1040.0, 680.0)));
        assert_eq!(window_sizes(Some((1280.0, 672.0))), ((1280.0, 672.0), (1040.0, 672.0)));
        // 1366×768 at 150%: smaller than the design, but every corner of the window can be reached.
        assert_eq!(window_sizes(Some((910.0, 464.0))), ((910.0, 464.0), (910.0, 464.0)));
    }

    #[test]
    fn the_window_comes_back_where_it_was_if_that_place_still_exists() {
        let full = Area { x: 0, y: 0, w: 1920, h: 1080 };
        let work = Area { h: 1032, ..full };
        let side = Area { x: 1920, y: -200, w: 1280, h: 1024 };
        let at = |x, y, width, height| WindowBounds { x, y, width, height, maximized: false };
        let two = [(full, work), (side, side)];
        assert_eq!(placed(&at(100, 50, 1360, 880), &two), Some(at(100, 50, 1360, 880)));
        assert_eq!(placed(&at(2000, -100, 1100, 800), &two), Some(at(2000, -100, 1100, 800)));
        // The second monitor was taken away.
        assert_eq!(placed(&at(2000, -100, 1100, 800), &two[..1]), None);
        // The resolution went down: the whole window still fits above the taskbar.
        let low = Area { x: 0, y: 0, w: 1280, h: 720 };
        assert_eq!(placed(&at(100, 50, 1360, 880), &[(low, Area { h: 672, ..low })]), Some(at(0, 0, 1280, 672)));
        // Most of it past the right side, where the person left it on purpose: nothing moves.
        assert_eq!(placed(&at(1000, 300, 1360, 700), &two[..1]), Some(at(1000, 300, 1360, 700)));
        // A size that no person chose.
        assert_eq!(placed(&at(0, 0, 10, 10), &two), None);
    }

    #[test]
    fn the_window_needs_less_memory_behind_another_one_or_with_nobody_at_the_pc() {
        let mut c = Calm::default();
        assert_eq!(c.now(|c| c.alone = false), None, "nothing changed");
        assert_eq!(c.now(|c| c.behind = true), Some(true));
        assert_eq!(c.now(|c| c.alone = true), None, "it was already low");
        assert_eq!(c.now(|c| c.behind = false), None, "in front again, but still with nobody there");
        assert_eq!(c.now(|c| c.alone = false), Some(false));
        // A window that has just opened needs its memory, even if nobody touches the PC, as when it opens by itself.
        assert!(!alone(REST * 9, Duration::from_secs(5), false));
        assert!(!alone(Duration::from_secs(5), REST * 9, false));
        assert!(alone(REST, REST, false));
        assert!(!alone(REST * 9, REST * 9, true), "whoever waits for a test looks at it without touching anything");
    }

    #[test]
    fn what_the_last_screens_used_goes_back_once_the_person_stays_on_one() {
        let mut s = Stay::default();
        let start = Instant::now();
        assert!(!s.over(start, false), "no screen was left yet");
        s.opened(start);
        s.opened(start + STAY / 2);
        assert!(!s.over(start + STAY, false), "it opened a moment ago");
        assert!(!s.over(start + STAY * 2, true), "a test needs the memory that it touched");
        assert!(s.over(start + STAY * 2, false));
        assert!(!s.over(start + STAY * 9, false), "once for each change");
    }

    /// The page saves the last screen once the person stops at one (`src/lib/nav.ts`).
    #[test]
    fn a_quick_look_around_that_ends_where_it_began_counts_as_a_change() {
        let ctx = Ctx::new(Paths::at(crate::core::paths::temp_dir("screens")));
        let tab = ctx.config().last_tab.clone();
        let told = |patch| {
            *SCREEN.lock() = Stay::default();
            modules::app::set_config(&ctx, patch).unwrap();
            SCREEN.lock().0.is_some()
        };
        assert!(told(json!({ "lastTab": tab })));
        assert!(!told(json!({ "theme": "light" })));
    }

    #[test]
    fn the_first_setup_opens_until_it_is_finished_or_skipped() {
        let c = Config::default();
        assert_eq!(setup_step(0, &c), Some(1));
        assert_eq!(setup_step(5, &c), Some(5), "after a restart it goes on from where it was");
        let done = Config { onboarding_completed: true, ..c };
        assert_eq!(setup_step(0, &done), None);
        // Asked for in the settings, and restarted in the middle.
        assert_eq!(setup_step(5, &done), Some(5));
    }

    /// One test, because the flags belong to the process.
    #[test]
    fn a_refused_prompt_opens_the_normal_mode_and_never_loops() {
        let off = Config::default();
        let on = Config { always_admin: true, ..Default::default() };
        let never = || -> Res<()> { panic!("Windows must not be asked") };
        ASKED.store(false, Ordering::SeqCst);
        assert!(!ask_for_admin(&off, false, never));
        assert!(!ask_for_admin(&on, true, never));
        // "No" in the prompt: the app goes on, says so once and doesn't ask again, not even when the window reopens.
        assert!(!ask_for_admin(&on, false, || Err(ApiError::new(msg::elevation_cancelled()))));
        assert!(DECLINED.swap(false, Ordering::SeqCst));
        assert!(!ask_for_admin(&on, false, never));
        assert!(!DECLINED.load(Ordering::SeqCst));
        ASKED.store(false, Ordering::SeqCst);
        assert!(ask_for_admin(&on, false, || Ok(())));
        assert!(!DECLINED.load(Ordering::SeqCst));
        ASKED.store(false, Ordering::SeqCst);
    }
}
