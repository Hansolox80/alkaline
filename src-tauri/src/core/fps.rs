//! Medidor de FPS. Conta os quadros que cada programa entrega ao Windows, sem injetar nada no jogo.
//!
//! Fontes: DXGI (DirectX 10 a 12 e boa parte dos jogos Vulkan), Direct3D 9 e, para o resto, o kernel gráfico.
//! A leitura de eventos em tempo real exige Admin.

use super::error::{ApiError, Res};
use super::etw::{Event, Provider, Session};
use super::folders;
use super::frametimes::smoothness;
use super::lease::Leased;
use super::sys::protected;
use super::telemetry::{Fps, Hub};
use super::win;
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{BOOL, GUID};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetForegroundWindow, GetWindowThreadProcessId};

const DXGI: GUID = GUID::from_u128(0xCA11C036_0102_4A2D_A6AD_F03CFED5D3C9);
const D3D9: GUID = GUID::from_u128(0x783ACA0A_790E_4D7F_8451_AA850511C6B9);
const DXGKRNL: GUID = GUID::from_u128(0x802EC45A_1E99_4B83_9920_87C98277BA9D);
/// `Present::Start` e `PresentMultiplaneOverlay::Start`
const DXGI_PRESENT: &[u16] = &[42, 55];
const D3D9_PRESENT: &[u16] = &[1];
/// `Present::Info`
const KERNEL_PRESENT: &[u16] = &[184];
/// Chamada que só consulta o estado da janela e não entrega quadro.
const DXGI_PRESENT_TEST: u32 = 1;

/// Janela usada para 1% e 0,1% low.
const WINDOW_S: f64 = 30.0;
const MAX_FRAMES: usize = 24_000;
/// Um intervalo maior que este é pausa (menu, carregamento, Alt+Tab), não quadro lento.
const PAUSE_MS: f64 = 1000.0;
/// Sem quadros por este tempo, o programa não está mais desenhando.
const QUIET_S: f64 = 2.5;
const TICK: Duration = Duration::from_millis(250);

static LIVE: Leased<Meter> = Leased::new(Duration::from_secs(4));

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Api {
    /// Direct3D informa cada cadeia de imagens separadamente.
    Runtime,
    Kernel,
}

#[derive(Default)]
struct Chain {
    last: i64,
    /// Instante (QPC) e duração (ms) de cada quadro.
    frames: VecDeque<(i64, f32)>,
}

impl Chain {
    fn push(&mut self, qpc: i64, freq: f64) {
        let ms = (qpc - self.last) as f64 * 1000.0 / freq;
        let first = self.last == 0;
        self.last = qpc;
        if first || !(0.0..PAUSE_MS).contains(&ms) {
            return;
        }
        self.frames.push_back((qpc, ms as f32));
        let old = qpc - (WINDOW_S * freq) as i64;
        while self.frames.len() > MAX_FRAMES || self.frames.front().is_some_and(|f| f.0 < old) {
            self.frames.pop_front();
        }
    }
    fn since(&self, qpc: i64) -> impl Iterator<Item = f32> + '_ {
        let from = self.frames.partition_point(|f| f.0 <= qpc);
        self.frames.range(from..).map(|f| f.1)
    }
}

/// Quadros de todos os programas que estão desenhando.
struct Frames {
    freq: f64,
    chains: HashMap<(u32, Api, u64), Chain>,
}

impl Frames {
    fn new(freq: f64) -> Self {
        Self { freq, chains: HashMap::new() }
    }

    fn event(&mut self, e: &Event) {
        let (api, chain) = match e.provider {
            DXGI | D3D9 => {
                // O ponteiro da cadeia tem o tamanho do processo que chamou.
                let (id, flags) = if e.is_32bit {
                    (e.read::<u32>(0).map(u64::from), e.read::<u32>(4))
                } else {
                    (e.read::<u64>(0), e.read::<u32>(8))
                };
                if e.provider == DXGI && flags.is_some_and(|f| f & DXGI_PRESENT_TEST != 0) {
                    return;
                }
                (Api::Runtime, id.unwrap_or(0))
            }
            DXGKRNL => (Api::Kernel, 0),
            _ => return,
        };
        self.push(e.pid, api, chain, e.qpc);
    }

    fn push(&mut self, pid: u32, api: Api, chain: u64, qpc: i64) {
        let freq = self.freq;
        self.chains.entry((pid, api, chain)).or_default().push(qpc, freq);
    }

    fn forget_quiet(&mut self, now: i64) {
        let old = now - (WINDOW_S * self.freq) as i64;
        self.chains.retain(|_, c| c.last > old);
    }

    /// Cadeia principal do programa: a que mais entregou quadros no último segundo.
    /// O kernel também vê os quadros do Direct3D, então só conta quando não há outra fonte.
    fn main(&self, pid: u32, now: i64) -> Option<&Chain> {
        let alive = now - (QUIET_S * self.freq) as i64;
        let of = |api: Api| {
            self.chains
                .iter()
                .filter(|(k, c)| k.0 == pid && k.1 == api && c.last > alive)
                .map(|(_, c)| (c.since(c.last - self.freq as i64).count(), c))
                .filter(|(n, _)| *n > 0)
                .max_by_key(|(n, _)| *n)
                .map(|(_, c)| c)
        };
        of(Api::Runtime).or_else(|| of(Api::Kernel))
    }

    fn reading(&self, pid: u32, now: i64) -> Option<Fps> {
        let c = self.main(pid, now)?;
        let (n, ms) = c.since(c.last - self.freq as i64).fold((0u32, 0.0), |(n, s), ms| (n + 1, s + ms as f64));
        let all: Vec<f32> = c.frames.iter().map(|f| f.1).collect();
        let s = smoothness(&all);
        Some(Fps {
            process: String::new(),
            pid,
            fps: n as f64 * 1000.0 / ms,
            frametime_ms: ms / n as f64,
            // Com poucos quadros, o 1% seria um quadro só.
            low1: s.filter(|_| all.len() >= 100).map(|s| s.low1),
            low01: s.filter(|_| all.len() >= 1000).map(|s| s.low01),
        })
    }
}

pub struct Meter {
    frames: Arc<Mutex<Frames>>,
    target: Arc<Mutex<Option<u32>>>,
    hub: Arc<Hub>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    _session: Session,
}

/// Liga o medidor (ou renova o prazo). Ele desliga sozinho quando ninguém mais consulta.
pub fn watch(hub: &Arc<Hub>) -> Res<Arc<Meter>> {
    LIVE.get(|| Meter::start(hub))
}

/// O medidor, se já estiver ligado por outro motivo.
pub fn active() -> Option<Arc<Meter>> {
    LIVE.peek()
}

pub fn stop() {
    LIVE.release();
}

impl Meter {
    fn start(hub: &Arc<Hub>) -> Res<Self> {
        let freq = win::qpc_freq() as f64;
        let frames = Arc::new(Mutex::new(Frames::new(freq)));
        let sink = frames.clone();
        let p = |guid, keywords, ids| Provider { guid, keywords, level: 5, ids };
        let session = Session::live(
            "fps",
            &[p(DXGI, 0x2, DXGI_PRESENT), p(D3D9, 0x2, D3D9_PRESENT), p(DXGKRNL, 0x800_0000, KERNEL_PRESENT)],
            move |e| sink.lock().event(e),
        )
        .map_err(|e| match e.code {
            "requires_admin" => ApiError::admin("Medir o FPS"),
            _ => e.context("O Windows não liberou a medição de FPS"),
        })?;
        let stop = Arc::new(AtomicBool::new(false));
        let target = Arc::new(Mutex::new(None));
        let (f, t, s, h) = (frames.clone(), target.clone(), stop.clone(), hub.clone());
        let thread = std::thread::Builder::new().name("fps".into()).spawn(move || {
            let mut name = (0, String::new());
            let mut clean = Instant::now();
            while !s.load(Ordering::Relaxed) {
                std::thread::sleep(TICK);
                let now = win::qpc();
                let mut g = f.lock();
                let mut tgt = t.lock();
                *tgt = choose(*tgt, foreground(), |pid| g.main(pid, now).is_some());
                let r = tgt.and_then(|pid| g.reading(pid, now));
                if clean.elapsed() > Duration::from_secs(5) {
                    clean = Instant::now();
                    g.forget_quiet(now);
                }
                drop((g, tgt));
                let r = r.map(|mut r| {
                    if name.0 != r.pid {
                        name = (r.pid, process_name(r.pid).unwrap_or_default());
                    }
                    r.process.clone_from(&name.1);
                    r
                });
                *h.fps.write() = r;
            }
            *h.fps.write() = None;
        })?;
        Ok(Self { frames, target, hub: hub.clone(), stop, thread: Some(thread), _session: session })
    }

    pub fn current(&self) -> Option<Fps> {
        self.hub.fps.read().clone()
    }

    /// Duração dos quadros do programa acompanhado depois do instante `qpc`, com o instante do último.
    pub fn since(&self, qpc: i64) -> (Vec<f32>, i64) {
        let Some(pid) = *self.target.lock() else { return (vec![], qpc) };
        let g = self.frames.lock();
        match g.main(pid, win::qpc()) {
            Some(c) => (c.since(qpc).collect(), c.frames.back().map_or(qpc, |f| f.0)),
            None => (vec![], qpc),
        }
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Acompanha o programa em primeiro plano. Ao voltar para o alkaline ou para a área de trabalho, continua no jogo
/// enquanto ele estiver desenhando.
fn choose(current: Option<u32>, front: Option<u32>, drawing: impl Fn(u32) -> bool) -> Option<u32> {
    front.filter(|p| drawing(*p)).or(current.filter(|p| drawing(*p)))
}

pub fn process_name(pid: u32) -> Option<String> {
    win::process_path(pid).and_then(|p| p.rsplit('\\').next().map(String::from))
}

/// Programa em primeiro plano, se não for o próprio alkaline nem parte do Windows.
pub fn foreground() -> Option<u32> {
    let pid = unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() {
            return None;
        }
        window_pid(h)
    };
    let name = process_name(pid)?;
    // A moldura dos aplicativos da Microsoft Store é de outro processo; o jogo é a janela de dentro.
    let pid = if name.eq_ignore_ascii_case("ApplicationFrameHost.exe") { store_app()? } else { pid };
    let own = pid == std::process::id() || name.eq_ignore_ascii_case("msedgewebview2.exe");
    (!own && !protected::is_windows_process(&name) && !from_windows(pid)).then_some(pid)
}

/// Janelas do próprio Windows (seletor de arquivos, configurações, terminal) nunca são o jogo.
fn from_windows(pid: u32) -> bool {
    let root = folders::windows().map(|w| format!(r"{}\", w.to_string_lossy().to_lowercase()));
    win::process_path(pid).zip(root).is_some_and(|(p, w)| p.to_lowercase().starts_with(&w))
}

unsafe fn window_pid(h: HWND) -> u32 {
    let mut pid = 0;
    GetWindowThreadProcessId(h, Some(&mut pid));
    pid
}

fn store_app() -> Option<u32> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let found = &mut *(l.0 as *mut (u32, u32));
        let pid = window_pid(h);
        if pid != found.0 {
            found.1 = pid;
        }
        (found.1 == 0).into()
    }
    unsafe {
        let h = GetForegroundWindow();
        let mut found = (window_pid(h), 0u32);
        let _ = EnumChildWindows(Some(h), Some(each), LPARAM(&mut found as *mut _ as isize));
        (found.1 != 0).then_some(found.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const F: f64 = 10_000_000.0;
    fn ms(v: f64) -> i64 {
        (v * F / 1000.0) as i64
    }

    #[test]
    fn mede_a_cadeia_principal() {
        let mut f = Frames::new(F);
        // Jogo a 100 FPS na cadeia 1 e uma sobreposição a 10 FPS na cadeia 2.
        for i in 0..300 {
            f.push(7, Api::Runtime, 1, ms(1000.0 + i as f64 * 10.0));
            f.push(7, Api::Kernel, 0, ms(1000.2 + i as f64 * 10.0));
        }
        for i in 0..30 {
            f.push(7, Api::Runtime, 2, ms(1000.0 + i as f64 * 100.0));
        }
        let now = ms(4000.0);
        let r = f.reading(7, now).unwrap();
        assert!((r.fps - 100.0).abs() < 0.5, "{r:?}");
        assert!((r.low1.unwrap() - 100.0).abs() < 0.5 && r.low01.is_none());
        assert!(f.reading(8, now).is_none());
        // Parou de desenhar.
        assert!(f.reading(7, ms(9000.0)).is_none());
    }

    #[test]
    fn kernel_so_vale_sem_outra_fonte() {
        let mut f = Frames::new(F);
        for i in 0..100 {
            f.push(9, Api::Kernel, 0, ms(1000.0 + i as f64 * 20.0));
        }
        assert!((f.reading(9, ms(3000.0)).unwrap().fps - 50.0).abs() < 1.0);
    }

    #[test]
    fn pausa_nao_e_quadro_lento() {
        let mut c = Chain::default();
        for t in [1000.0, 1010.0, 1020.0, 9000.0, 9010.0] {
            c.push(ms(t), F);
        }
        assert_eq!(c.frames.iter().map(|f| f.1.round()).collect::<Vec<_>>(), [10.0, 10.0, 10.0]);
        assert_eq!(c.since(ms(1010.0)).count(), 2);
    }

    #[test]
    fn historico_tem_limite() {
        let mut c = Chain::default();
        for i in 1..60_000 {
            c.push(ms(i as f64), F);
        }
        assert!(c.frames.len() <= MAX_FRAMES);
        assert!((c.last - c.frames[0].0) as f64 / F <= WINDOW_S);
    }

    #[test]
    fn segue_o_jogo_ao_trocar_de_janela() {
        let drawing = |p: u32| p == 10 || p == 20;
        assert_eq!(choose(None, Some(10), drawing), Some(10));
        // Alt+Tab para um programa que não desenha: continua no jogo.
        assert_eq!(choose(Some(10), Some(5), drawing), Some(10));
        assert_eq!(choose(Some(10), None, drawing), Some(10));
        assert_eq!(choose(Some(10), Some(20), drawing), Some(20));
        // O jogo fechou.
        assert_eq!(choose(Some(30), None, drawing), None);
    }
}
