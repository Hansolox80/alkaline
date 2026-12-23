//! Janela, bandeja e ciclo de vida.
//!
//! O WebView2 roda em processos próprios e responde pela maior parte da memória. Por isso, ao ir para a
//! bandeja a janela é destruída; só o backend continua ativo.

use crate::core::config::WindowBounds;
use crate::core::host::{self, Event};
use crate::core::paths::Paths;
use crate::core::reg::{self, Hive};
use crate::core::win::{shell_open, wait_pid_exit, wide};
use crate::core::{errlog, ApiError, Ctx, Res};
use crate::{modules, routes};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::image::Image;
use tauri::menu::{CheckMenuItemBuilder, MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::PageLoadEvent;
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};
use windows::core::PCWSTR;
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_ICONWARNING, MB_YESNO};

const MAIN: &str = "main";
/// Testes de monitor em tela cheia.
const LAB: &str = "lab";
/// Cenas 3D de stress e benchmark.
const SCENE: &str = "scene";

/// Reduz processos e serviços do WebView2 que o app não usa.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,msEdgeSidebarV2,\
SpareRendererForSitePerProcess,Translate,MediaRouter,OptimizationHints,CalculateNativeWinOcclusion --renderer-process-limit=1 \
--disable-extensions --disable-background-networking --disable-component-update --disable-sync --no-pings \
--autoplay-policy=no-user-gesture-required";

/// Só na janela principal, que não tem 3D. Medido em um PC real: de 218 para 116 MB com a janela aberta, e mais 5 MB a
/// menos com a rede no mesmo processo. `expose-gc` deixa a interface soltar a memória da tela anterior (`lib/memory.ts`).
const LEAN_ARGS: &str = "--disable-gpu --enable-low-end-device-mode --enable-features=NetworkServiceInProcess2 \
--js-flags=--expose-gc";

/// Para as cenas 3D: usa a GPU dedicada em PCs híbridos e não reduz o ritmo com a janela coberta.
const GPU_ARGS: &str = "--force_high_performance_gpu --ignore-gpu-blocklist --disable-backgrounding-occluded-windows \
--disable-renderer-backgrounding --disable-background-timer-throttling";

#[derive(Default)]
pub struct Launch {
    pub tab: Option<String>,
    pub wait_pid: Option<u32>,
    pub minimized: bool,
    /// Substitui os argumentos do WebView2. Serve para medir o consumo de memória de cada opção.
    pub browser_args: Option<String>,
}

static EXTRA_ARGS: std::sync::OnceLock<String> = std::sync::OnceLock::new();

struct State(Arc<Ctx>);

#[tauri::command]
async fn api(
    state: tauri::State<'_, State>,
    cmd: String,
    args: Option<Value>,
) -> Result<tauri::ipc::Response, ApiError> {
    let ctx = state.0.clone();
    // Nenhum comando roda na thread principal: um disco lento não pode travar a janela.
    tauri::async_runtime::spawn_blocking(move || routes::dispatch(&ctx, &cmd, args.unwrap_or(Value::Null)))
        .await
        .map_err(|_| ApiError::new("O comando falhou inesperadamente."))?
        .map(tauri::ipc::Response::new)
}

/// Imagem ao vivo de um benchmark ou do overlay, em bytes puros.
#[tauri::command(async)]
fn frame(state: tauri::State<'_, State>, source: String) -> tauri::ipc::Response {
    tauri::ipc::Response::new(routes::image(&state.0, &source))
}

pub fn run(launch: Launch) {
    if let Some(pid) = launch.wait_pid {
        wait_pid_exit(pid, Duration::from_secs(15));
    }
    let Some(_instance) = host::claim() else {
        return;
    };
    if tauri::webview_version().is_err() {
        offer_webview2();
        return;
    }
    if let Some(a) = launch.browser_args {
        let _ = EXTRA_ARGS.set(a);
    }
    let paths = Paths::discover();
    errlog::install(&paths.root);
    host::start();
    let ctx = Ctx::new(paths);
    if let Some(t) = &launch.tab {
        let _ = ctx.update_config(|c| c.last_tab = t.clone());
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
                Event::EndSession => shutdown(&c),
                _ => {}
            });
            if !minimized {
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
                WindowEvent::Destroyed => {
                    match w.label() {
                        // Nenhum teste pesado continua sem a tela que o controla.
                        MAIN => drop(std::thread::spawn(modules::stop_tests)),
                        SCENE => modules::scene_closed(),
                        _ => {}
                    }
                    std::thread::spawn(|| {
                        // O WebView2 ainda libera recursos por alguns instantes.
                        std::thread::sleep(Duration::from_secs(3));
                        trim_memory();
                    });
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("falha ao iniciar a janela");
    app.run(move |_, e| match e {
        // Sem código de saída: a última janela foi destruída, mas o app continua na bandeja.
        RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
        RunEvent::Exit => shutdown(&ctx),
        _ => {}
    });
}

/// Com a janela atrás de outro programa por meio minuto, um jogo por exemplo, o app solta caches até ela voltar.
fn focus_changed(app: &AppHandle, on: bool) {
    static TURN: AtomicU32 = AtomicU32::new(0);
    static LOW: AtomicBool = AtomicBool::new(false);
    let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    if on {
        if LOW.swap(false, Ordering::SeqCst) {
            browser_memory(app, false);
        }
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(30));
        if TURN.load(Ordering::SeqCst) == turn && app.get_webview_window(MAIN).is_some() {
            LOW.store(true, Ordering::SeqCst);
            browser_memory(&app, true);
            trim_memory();
        }
    });
}

fn browser_memory(app: &AppHandle, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use windows::core::Interface;
    let Some(w) = app.get_webview_window(MAIN) else { return };
    let level =
        if low { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
    // Versões antigas do WebView2 não têm este controle.
    let _ = w.with_webview(move |v| unsafe {
        if let Ok(c) = v.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_19>()) {
            let _ = c.SetMemoryUsageTargetLevel(level);
        }
    });
}

/// Devolve ao Windows a memória que não está em uso.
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

/// Mostra a janela, criando-a se estiver só na bandeja.
pub fn show_window(app: &AppHandle, ctx: &Arc<Ctx>) {
    if let (Some(t), Ok(i)) = (app.tray_by_id("tray"), tray_icon()) {
        // O tema da barra de tarefas pode ter mudado desde a última abertura.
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
    // Criar a janela dentro de um manipulador de eventos trava o WebView2; uma thread própria evita isso.
    std::thread::spawn(move || {
        let r = create_window(&app, &ctx);
        CREATING.store(false, Ordering::SeqCst);
        if let Err(e) = r {
            eprintln!("alkaline: falha ao criar a janela: {e}");
        }
    });
}

fn create_window(app: &AppHandle, ctx: &Arc<Ctx>) -> tauri::Result<()> {
    let cfg = ctx.config();
    let light = cfg.theme == "light";
    let boot = json!({ "theme": cfg.theme, "tab": cfg.last_tab, "elevated": ctx.elevated });
    let bg = if light { (0xF4, 0xF5, 0xF7) } else { (0x1A, 0x1D, 0x20) };
    let w = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title("alkaline")
        .inner_size(1360.0, 880.0)
        .min_inner_size(1040.0, 680.0)
        .center()
        .decorations(false)
        .shadow(true)
        .visible(false)
        .background_color(tauri::window::Color(bg.0, bg.1, bg.2, 255))
        .zoom_hotkeys_enabled(false)
        .disable_drag_drop_handler()
        .additional_browser_args(&format!("{BROWSER_ARGS} {LEAN_ARGS} {}", EXTRA_ARGS.get().map_or("", String::as_str)))
        .initialization_script(format!("window.__ALKALINE__ = {boot};"))
        .on_page_load(|w, p| {
            // Só aparece depois de carregar, para não piscar uma janela vazia.
            if p.event() == PageLoadEvent::Finished {
                let _ = w.show();
                let _ = w.set_focus();
                std::thread::spawn(|| {
                    // Boa parte da memória só serve para iniciar: bibliotecas, WMI e consultas ao hardware.
                    std::thread::sleep(Duration::from_secs(20));
                    trim_memory();
                });
            }
        })
        .build()?;
    if let Some(b) = cfg.window.filter(|b| is_visible(&w, b)) {
        let _ = w.set_size(PhysicalSize::new(b.width, b.height));
        let _ = w.set_position(PhysicalPosition::new(b.x, b.y));
        if b.maximized {
            let _ = w.maximize();
        }
    }
    Ok(())
}

/// Janela separada para o que precisa da GPU: testes de monitor e cenas 3D. Ver `src/lab/Lab.tsx`.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Lab {
    view: String,
    /// Monitor de destino, ex.: `\\.\DISPLAY1`. Sem ele, usa o principal.
    #[serde(default)]
    device: Option<String>,
    /// Opções da cena, repassadas à página.
    #[serde(default)]
    options: Value,
}

/// Cada tipo usa um perfil próprio do WebView2: argumentos diferentes não podem dividir a mesma pasta de dados.
fn lab_window(app: &AppHandle, ctx: &Arc<Ctx>, label: &str, lab: &Lab, args: &str) -> Res<tauri::WebviewWindow> {
    let err = |e: tauri::Error| ApiError::new(e.to_string());
    let monitor = label == LAB;
    let boot = json!({ "theme": ctx.config().theme, "tab": "", "elevated": ctx.elevated, "lab": lab });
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
        .data_directory(app.path().app_local_data_dir().map_err(err)?.join(label))
        .additional_browser_args(args)
        .initialization_script(format!("window.__ALKALINE__ = {boot};"))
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

/// Janela 3D aberta por um teste. Fecha junto com ele.
pub struct Scene(Option<AppHandle>);

impl Scene {
    pub fn open(ctx: &Arc<Ctx>, view: &str, options: Value) -> Res<Self> {
        let Some(app) = ctx.app() else {
            // Na ponte de desenvolvimento, a página é aberta à parte.
            return if cfg!(debug_assertions) {
                Ok(Self(None))
            } else {
                Err(ApiError::unsupported("O teste de GPU precisa da janela do aplicativo."))
            };
        };
        // A janela do teste anterior pode ainda estar terminando de fechar.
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

/// "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Laptop GPU (0x0000249D) Direct3D11 vs_5_0 ps_5_0, D3D11)" → só o nome.
pub fn clean_renderer(r: &str) -> String {
    let inner = r.strip_prefix("ANGLE (").and_then(|s| s.split(", ").nth(1)).unwrap_or(r);
    let end = [" (0x", " Direct3D", " OpenGL", " Vulkan"].iter().filter_map(|m| inner.find(m)).min();
    inner[..end.unwrap_or(inner.len())].trim().to_string()
}

/// Ignora uma posição salva em um monitor que não está mais conectado.
fn is_visible(w: &tauri::WebviewWindow, b: &WindowBounds) -> bool {
    let (cx, cy) = (b.x + b.width as i32 / 2, b.y + 20);
    b.width >= 400
        && b.height >= 300
        && w.available_monitors().unwrap_or_default().iter().any(|m| {
            let (p, s) = (m.position(), m.size());
            cx >= p.x && cx < p.x + s.width as i32 && cy >= p.y && cy < p.y + s.height as i32
        })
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
            // Mantém o tamanho normal anterior para quando a janela for restaurada.
            if let Some(b) = c.window.as_mut() {
                b.maximized = true;
            }
        } else if let (Ok(p), Ok(s)) = (w.outer_position(), w.inner_size()) {
            c.window = Some(WindowBounds { x: p.x, y: p.y, width: s.width, height: s.height, maximized: false });
        }
    });
}

/// Ações da barra de título própria. Devolve se a janela está maximizada.
pub fn window_action(app: &AppHandle, ctx: &Arc<Ctx>, action: &str) -> Res<bool> {
    let w = app.get_webview_window(MAIN).ok_or_else(|| ApiError::new("A janela não está aberta"))?;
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
        // Fica só na bandeja, mesmo quando o botão fechar encerra o app.
        "tray" => {
            save_bounds(app, ctx);
            w.destroy()
        }
        "quit" => {
            app.exit(0);
            Ok(())
        }
        "state" => Ok(()),
        _ => return Err(ApiError::invalid("Ação de janela desconhecida")),
    };
    r.map_err(|e| ApiError::new(e.to_string()))?;
    Ok(w.is_maximized().unwrap_or(false))
}

/// Estado do Modo Eco desenhado no menu da bandeja; 2 = precisa redesenhar.
static ECO_SHOWN: AtomicU8 = AtomicU8::new(2);
/// O mesmo para o mini-widget.
static WIDGET_SHOWN: AtomicU8 = AtomicU8::new(2);

/// Chamado pelo menu da bandeja. Se não der certo, abre a tela do modo, que explica o motivo.
fn toggle_eco(app: AppHandle) {
    let ctx = app.state::<State>().0.clone();
    std::thread::spawn(move || {
        if modules::eco::toggle(&ctx).is_err() {
            let _ = ctx.update_config(|c| c.last_tab = "bench.eco".into());
            show_window(&app, &ctx);
        }
        // O Windows marca o item sozinho ao clicar, mesmo quando a troca falha.
        ECO_SHOWN.store(2, Ordering::Relaxed);
    });
}

fn build_tray(app: &AppHandle, ctx: &Arc<Ctx>) -> tauri::Result<()> {
    let open = MenuItemBuilder::with_id("open", "Abrir alkaline").build(app)?;
    let eco = CheckMenuItemBuilder::with_id("eco", "Modo Eco").checked(modules::eco::is_on(ctx)).build(app)?;
    let widget = CheckMenuItemBuilder::with_id("widget", "Mini-widget").checked(modules::widget::is_on()).build(app)?;
    let quit = MenuItemBuilder::with_id("quit", "Sair").build(app)?;
    let menu = MenuBuilder::new(app).item(&open).item(&widget).item(&eco).separator().item(&quit).build()?;
    // Os dois também mudam por outros caminhos: telas, histórico de alterações e o menu do próprio widget.
    let weak = Arc::downgrade(ctx);
    ctx.hub.subscribe(move |_| {
        let on = weak.upgrade().is_some_and(|c| modules::eco::is_on(&c));
        for (item, shown, on) in [(&eco, &ECO_SHOWN, on), (&widget, &WIDGET_SHOWN, modules::widget::is_on())] {
            if shown.swap(on as u8, Ordering::Relaxed) != on as u8 {
                let _ = item.set_checked(on);
            }
        }
    });
    let mut t = TrayIconBuilder::with_id("tray")
        .tooltip("alkaline")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "open" => show_window(app, &app.state::<State>().0.clone()),
            "eco" => toggle_eco(app.clone()),
            "widget" => {
                modules::widget::turn(&app.state::<State>().0, !modules::widget::is_on());
                WIDGET_SHOWN.store(2, Ordering::Relaxed);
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

/// Traço claro em barra de tarefas escura e vice-versa.
fn tray_icon() -> tauri::Result<Image<'static>> {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let light_bar = reg::read_u32(Hive::Hkcu, key, "SystemUsesLightTheme") == Some(1);
    Image::from_bytes(if light_bar {
        include_bytes!("../icons/tray-dark.png")
    } else {
        include_bytes!("../icons/tray-light.png")
    })
}

/// O Windows 11 já traz o WebView2; em alguns Windows 10 ele precisa ser instalado.
fn offer_webview2() {
    let text = wide(
        "O alkaline usa o Microsoft Edge WebView2 para desenhar a interface, e ele não está instalado neste PC.\n\n\
         Abrir a página oficial da Microsoft para baixar?",
    );
    let title = wide("alkaline");
    let r = unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), MB_YESNO | MB_ICONWARNING) };
    if r == IDYES {
        let _ = shell_open("https://go.microsoft.com/fwlink/p/?LinkId=2124703");
    }
}
