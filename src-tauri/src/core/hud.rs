//! Painéis nativos por cima de tudo: o overlay dentro do jogo e o mini-widget.
//!
//! O texto usa a GDI e o resto é pintado aqui mesmo: não carrega Direct2D nem acorda a GPU.

use super::host;
use std::cell::{self, RefCell};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

const PANEL: u32 = 0x14171A;
const LINE: u32 = 0xC9CED5;
const GRID: u32 = 0x8E97A2;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    Text,
    Dim,
    Warn,
    Crit,
}

impl Tone {
    fn rgb(self) -> u32 {
        match self {
            Tone::Text => 0xF3F5F7,
            Tone::Dim => 0xAEB5BD,
            Tone::Warn => 0xE5B567,
            Tone::Crit => 0xE06C75,
        }
    }

    /// Preenchimento de uma barra. Só ganha cor quando o valor merece atenção.
    fn fill(self) -> u32 {
        match self {
            Tone::Text | Tone::Dim => LINE,
            t => t.rgb(),
        }
    }

    /// Tom conforme dois limites, como `toneFor` na interface.
    pub fn at(v: f64, warn: f64, crit: f64) -> Self {
        if v >= crit {
            Tone::Crit
        } else if v >= warn {
            Tone::Warn
        } else {
            Tone::Text
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Cell {
    pub value: String,
    pub unit: &'static str,
    pub tone: Tone,
}

impl Cell {
    pub fn new(value: String, unit: &'static str, tone: Tone) -> Option<Self> {
        Some(Self { value, unit, tone })
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Item {
    /// Uma linha da grade. As colunas ficam alinhadas entre as linhas.
    Row { label: String, cells: Vec<Option<Cell>> },
    /// Linha com uma barra de 0 a 1 entre o nome e as colunas. `None` = sem leitura.
    Bar { label: String, part: Option<f32>, tone: Tone, cells: Vec<Option<Cell>> },
    /// Nome e valores encostados à direita, fora da grade.
    Loose { label: String, cells: Vec<Cell> },
    /// Duração dos quadros em ms, do mais antigo ao mais novo.
    Graph(Vec<f32>),
    /// Aviso que ocupa a linha inteira.
    Note(String),
}

/// Imagem com cor já multiplicada pela transparência, como o Windows pede (0xAARRGGBB).
pub struct Image {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

impl Image {
    fn blend(&mut self, x: i32, y: i32, rgb: u32, a: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || a <= 0.0 {
            return;
        }
        let d = &mut self.px[(y * self.w + x) as usize];
        let a = (a.min(1.0) * 255.0 + 0.5) as u32;
        let mix = |s: u32, shift: u32| ((s * a + ((*d >> shift) & 255) * (255 - a) + 127) / 255) << shift;
        *d = mix(255, 24) | mix(rgb >> 16 & 255, 16) | mix(rgb >> 8 & 255, 8) | mix(rgb & 255, 0);
    }

    /// Largura e altura (u32, little-endian) seguidas dos pixels RGBA comuns, para a interface.
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.px.len() * 4 + 8);
        out.extend((self.w as u32).to_le_bytes());
        out.extend((self.h as u32).to_le_bytes());
        for p in &self.px {
            let a = p >> 24;
            let c =
                |shift: u32| ((p >> shift) & 255).checked_mul(255).and_then(|v| v.checked_div(a)).unwrap_or(0) as u8;
            out.extend([c(16), c(8), c(0), a as u8]);
        }
        out
    }
}

/// Bitmap de 32 bits com DC próprio.
struct Dib {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl Dib {
    fn new(w: i32, h: i32) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            match CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bmp) if !bits.is_null() => {
                    let old = SelectObject(dc, bmp.into());
                    Some(Self { dc, bmp, old, bits: bits.cast(), w, h })
                }
                _ => {
                    let _ = DeleteDC(dc);
                    None
                }
            }
        }
    }
    fn pixels(&mut self) -> &mut [u32] {
        // SAFETY: a seção tem exatamente w × h pixels de 32 bits e vive enquanto o bitmap existir.
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize) }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

struct Font(HFONT);

impl Font {
    fn new(px: i32, strong: bool) -> Self {
        let face = if strong { w!("Segoe UI Semibold") } else { w!("Segoe UI") };
        let weight = if strong { FW_SEMIBOLD } else { FW_NORMAL }.0 as i32;
        Self(unsafe {
            CreateFontW(
                -px,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                face,
            )
        })
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}

struct Fonts {
    label: Font,
    value: Font,
    unit: Font,
    /// Da linha de base ao topo e ao pé da fonte principal.
    ascent: i32,
    height: i32,
}

/// Desenha a grade. Guarda a largura das colunas para o painel não tremer quando os números mudam.
#[derive(Default)]
pub struct Painter {
    px: i32,
    fonts: Option<Fonts>,
    glyphs: Option<Dib>,
    label: i32,
    /// Largura do valor e da unidade em cada coluna.
    cols: Vec<(i32, i32)>,
    /// Maior linha fora da grade.
    loose: i32,
}

impl Painter {
    /// `px` é a altura da fonte principal em pixels; `opacity` vale só para o fundo.
    pub fn paint(&mut self, items: &[Item], px: i32, opacity: f32) -> Option<Image> {
        let px = px.clamp(8, 96);
        if self.glyphs.is_none() {
            self.glyphs = Some(Dib::new(512, 128)?);
        }
        if self.px != px || self.fonts.is_none() {
            let dc = self.glyphs.as_ref()?.dc;
            *self = Self { px, glyphs: self.glyphs.take(), ..Default::default() };
            let value = Font::new(px, true);
            let mut tm = TEXTMETRICW::default();
            unsafe {
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, COLORREF(0xFF_FFFF));
                SetTextAlign(dc, TA_BASELINE | TA_LEFT);
                let old = SelectObject(dc, value.0.into());
                let _ = GetTextMetricsW(dc, &mut tm);
                SelectObject(dc, old);
            }
            self.fonts = Some(Fonts {
                label: Font::new(px, false),
                unit: Font::new((px * 5 + 3) / 6, false),
                value,
                ascent: tm.tmAscent,
                height: tm.tmHeight,
            });
        }
        let f = |k: f32| (px as f32 * k).round() as i32;
        let (pad_x, pad_y, gap, thin) = (f(0.8), f(0.55), f(0.95), f(0.2).max(1));
        let (row_h, graph_h) = (f(1.5), f(2.6));

        let fonts = self.fonts.as_ref()?;
        let dc = self.glyphs.as_ref()?.dc;
        let mut note = 0;
        let mut bars = false;
        for i in items {
            let (label, cells) = match i {
                Item::Graph(_) => continue,
                Item::Note(t) => {
                    note = note.max(measure(dc, &fonts.label, t));
                    continue;
                }
                Item::Loose { label, cells } => {
                    let w = cells.iter().map(|c| gap + cell_width(dc, fonts, c, thin)).sum::<i32>();
                    self.loose = self.loose.max(measure(dc, &fonts.label, label) + w);
                    continue;
                }
                Item::Row { label, cells } => (label, cells),
                Item::Bar { label, cells, .. } => {
                    bars = true;
                    (label, cells)
                }
            };
            self.label = self.label.max(measure(dc, &fonts.label, label));
            for (c, cell) in cells.iter().enumerate() {
                if self.cols.len() <= c {
                    self.cols.push((0, 0));
                }
                let Some(cell) = cell else { continue };
                let w = &mut self.cols[c];
                w.0 = w.0.max(measure(dc, &fonts.value, &cell.value));
                if !cell.unit.is_empty() {
                    w.1 = w.1.max(thin + measure(dc, &fonts.unit, cell.unit));
                }
            }
        }
        // Coluna sem nada não ocupa espaço.
        let col_w = |c: &(i32, i32)| if c.0 == 0 { 0 } else { gap + c.0 + c.1 };
        let grid: i32 = self.cols.iter().map(col_w).sum();
        let bar = if bars { gap + f(5.0) } else { 0 };
        let inner = (self.label + bar + grid).max(f(12.0)).max(note).max(self.loose);
        // Com barras, as colunas encostam à direita e a barra ocupa o que sobra.
        let cols_x = if bars { pad_x + inner - grid } else { pad_x + self.label };
        let height: i32 = items.iter().map(|i| if matches!(i, Item::Graph(_)) { graph_h } else { row_h }).sum();
        let (w, h) = (inner + pad_x * 2, height + pad_y * 2);
        let mut img = Image { w, h, px: vec![0; (w * h) as usize] };
        panel(&mut img, px as f32 * 0.5, opacity);

        let mut text = Text { glyphs: self.glyphs.as_mut()?, img: &mut img, halo: (0.75 - opacity).clamp(0.0, 0.6) };
        let mut y = pad_y;
        for i in items {
            let base = y + (row_h - fonts.height) / 2 + fonts.ascent;
            match i {
                Item::Note(t) => {
                    text.draw(pad_x, base, t, &fonts.label, Tone::Dim.rgb());
                    y += row_h;
                }
                Item::Loose { label, cells } => {
                    text.draw(pad_x, base, label, &fonts.label, Tone::Dim.rgb());
                    let mut x = pad_x + inner;
                    for c in cells.iter().rev() {
                        x -= cell_width(dc, fonts, c, thin);
                        let vw = measure(dc, &fonts.value, &c.value);
                        text.draw(x, base, &c.value, &fonts.value, c.tone.rgb());
                        text.draw(x + vw + thin, base, c.unit, &fonts.unit, Tone::Dim.rgb());
                        x -= gap;
                    }
                    y += row_h;
                }
                Item::Row { label, cells } | Item::Bar { label, cells, .. } => {
                    text.draw(pad_x, base, label, &fonts.label, Tone::Dim.rgb());
                    if let Item::Bar { part, tone, .. } = i {
                        let (x0, h) = (pad_x + self.label + gap, f(0.32).max(3));
                        let full = (x0, y + (row_h - h) / 2, cols_x - x0, h);
                        capsule(text.img, full, 0xFFFFFF, 0.12);
                        // Uma ponta redonda precisa de pelo menos a própria altura.
                        let w = (full.2 as f32 * part.unwrap_or(0.0).clamp(0.0, 1.0)).round() as i32;
                        if w > 0 {
                            capsule(text.img, (full.0, full.1, w.max(h), h), tone.fill(), 1.0);
                        }
                    }
                    let mut x = cols_x;
                    for (cell, w) in cells.iter().zip(&self.cols) {
                        if let Some(c) = cell {
                            let right = x + gap + w.0;
                            let vw = measure(dc, &fonts.value, &c.value);
                            text.draw(right - vw, base, &c.value, &fonts.value, c.tone.rgb());
                            text.draw(right + thin, base, c.unit, &fonts.unit, Tone::Dim.rgb());
                        }
                        x += col_w(w);
                    }
                    y += row_h;
                }
                Item::Graph(ms) => {
                    graph(text.img, (pad_x, y + f(0.35), inner, graph_h - f(0.7)), ms, px as f32 / 9.0);
                    y += graph_h;
                }
            }
        }
        Some(img)
    }
}

fn cell_width(dc: HDC, f: &Fonts, c: &Cell, thin: i32) -> i32 {
    let unit = if c.unit.is_empty() { 0 } else { thin + measure(dc, &f.unit, c.unit) };
    measure(dc, &f.value, &c.value) + unit
}

fn measure(dc: HDC, font: &Font, s: &str) -> i32 {
    let t: Vec<u16> = s.encode_utf16().collect();
    if t.is_empty() {
        return 0;
    }
    unsafe {
        let old = SelectObject(dc, font.0.into());
        let mut z = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &t, &mut z);
        SelectObject(dc, old);
        z.cx
    }
}

struct Text<'a> {
    glyphs: &'a mut Dib,
    img: &'a mut Image,
    /// Força do contorno escuro que mantém o texto legível sobre um fundo quase transparente.
    halo: f32,
}

impl Text<'_> {
    /// A GDI não escreve transparência. O texto é desenhado em branco sobre preto, e o brilho vira cobertura.
    fn draw(&mut self, x: i32, base: i32, s: &str, font: &Font, rgb: u32) {
        let t: Vec<u16> = s.encode_utf16().collect();
        if t.is_empty() {
            return;
        }
        const M: i32 = 2;
        let mut tm = TEXTMETRICW::default();
        let mut z = SIZE::default();
        unsafe {
            let old = SelectObject(self.glyphs.dc, font.0.into());
            let _ = GetTextMetricsW(self.glyphs.dc, &mut tm);
            let _ = GetTextExtentPoint32W(self.glyphs.dc, &t, &mut z);
            SelectObject(self.glyphs.dc, old);
        }
        let (w, h) = (z.cx + M * 2, tm.tmHeight + M * 2);
        if w > self.glyphs.w || h > self.glyphs.h {
            let Some(mut d) = Dib::new(w.max(self.glyphs.w), h.max(self.glyphs.h)) else { return };
            unsafe {
                SetBkMode(d.dc, TRANSPARENT);
                SetTextColor(d.dc, COLORREF(0xFF_FFFF));
                SetTextAlign(d.dc, TA_BASELINE | TA_LEFT);
            }
            std::mem::swap(self.glyphs, &mut d);
        }
        let stride = self.glyphs.w;
        for row in self.glyphs.pixels().chunks_mut(stride as usize).take(h as usize) {
            row[..w as usize].fill(0);
        }
        unsafe {
            let old = SelectObject(self.glyphs.dc, font.0.into());
            let _ = TextOutW(self.glyphs.dc, M, M + tm.tmAscent, &t);
            let _ = GdiFlush();
            SelectObject(self.glyphs.dc, old);
        }
        let halo = self.halo;
        let g = self.glyphs.pixels();
        let cov = |cx: i32, cy: i32| {
            if cx < 0 || cy < 0 || cx >= w || cy >= h {
                0.0
            } else {
                (g[(cy * stride + cx) as usize] & 255) as f32 / 255.0
            }
        };
        let top = base - tm.tmAscent - M;
        if halo > 0.0 {
            for cy in 0..h {
                for cx in 0..w {
                    let near = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (i, j)));
                    let c = near.map(|(i, j)| cov(cx + i, cy + j)).fold(0.0, f32::max);
                    self.img.blend(x - M + cx, top + cy, 0, c * halo);
                }
            }
        }
        for cy in 0..h {
            for cx in 0..w {
                self.img.blend(x - M + cx, top + cy, rgb, cov(cx, cy));
            }
        }
    }
}

/// Fundo com cantos arredondados e uma borda discreta.
fn panel(img: &mut Image, r: f32, opacity: f32) {
    let (hw, hh) = (img.w as f32 / 2.0, img.h as f32 / 2.0);
    for y in 0..img.h {
        for x in 0..img.w {
            let dx = (x as f32 + 0.5 - hw).abs() - (hw - r);
            let dy = (y as f32 + 0.5 - hh).abs() - (hh - r);
            // Distância até a borda; negativa do lado de dentro.
            let d = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
            let cover = |d: f32| (0.5 - d).clamp(0.0, 1.0);
            img.blend(x, y, PANEL, cover(d) * opacity);
            img.blend(x, y, 0xFFFFFF, (cover(d) - cover(d + 1.0)) * 0.10 * opacity);
        }
    }
}

/// Barra de pontas redondas.
fn capsule(img: &mut Image, (x0, y0, w, h): (i32, i32, i32, i32), rgb: u32, a: f32) {
    let r = h as f32 / 2.0;
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5 - r);
            let d = (px - px.clamp(r, (w as f32 - r).max(r))).hypot(py) - r;
            img.blend(x0 + x, y0 + y, rgb, (0.5 - d).clamp(0.0, 1.0) * a);
        }
    }
}

/// Linha do tempo dos quadros. Cada coluna mostra o quadro mais lento do trecho, para nenhum engasgo sumir.
fn graph(img: &mut Image, (x0, y0, w, h): (i32, i32, i32, i32), ms: &[f32], thick: f32) {
    let cols = w as usize;
    let mut v = vec![0f32; cols];
    let total: f64 = ms.iter().map(|m| *m as f64).sum();
    if ms.len() >= 2 && total > 0.0 {
        let span = total.max(GRAPH_S * 1000.0);
        // Alinhado à direita: o quadro mais novo fica na borda.
        let mut t = span - total;
        for m in ms {
            let a = (t / span * cols as f64) as usize;
            t += *m as f64;
            let b = ((t / span * cols as f64) as usize).min(cols - 1);
            for c in &mut v[a.min(b)..=b] {
                *c = c.max(*m);
            }
        }
    }
    let top = v.iter().fold(0f32, |a, b| a.max(*b)).clamp(1000.0 / 30.0, 100.0);
    for x in 0..w {
        img.blend(x0 + x, y0 + h - 1, GRID, 0.35);
    }
    let y_of = |m: f32| (h - 1) as f32 * (1.0 - (m / top).min(1.0));
    let t = thick.clamp(1.0, 4.0) / 2.0;
    for x in 1..cols {
        if v[x] <= 0.0 || v[x - 1] <= 0.0 {
            continue;
        }
        let (a, b) = (y_of(v[x - 1]), y_of(v[x]));
        let (lo, hi) = (a.min(b) - t, a.max(b) + t);
        for y in lo.floor() as i32..=hi.ceil() as i32 {
            // Parte do pixel coberta pela linha.
            let c = (hi.min(y as f32 + 0.5) - lo.max(y as f32 - 0.5)).clamp(0.0, 1.0);
            img.blend(x0 + x as i32, y0 + y, LINE, c);
        }
    }
}

/// Trecho mostrado no gráfico, em segundos.
pub const GRAPH_S: f64 = 8.0;

#[derive(Clone, PartialEq, Debug)]
pub struct Spec {
    pub items: Vec<Item>,
    /// Altura da fonte a 100% de escala.
    pub px: f32,
    pub opacity: f32,
    pub place: Place,
}

/// Onde o painel fica.
#[derive(Clone, PartialEq, Debug)]
pub enum Place {
    /// "tl" | "tr" | "bl" | "br", no monitor da janela em uso. Os cliques passam para o jogo.
    Corner(String),
    /// Solto na área de trabalho, para a pessoa arrastar. Sem posição, nasce no canto inferior direito.
    Free { at: Option<(i32, i32)>, on_top: bool },
}

/// O que a pessoa fez com o painel solto.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Moved(i32, i32),
    Open,
    ToggleTop,
    Close,
}

type OnAct = Box<dyn Fn(Act) + Send + Sync>;
static ON_ACT: OnceLock<OnAct> = OnceLock::new();

/// Quem cuida do painel solto. Chamado na thread nativa.
pub fn on_act(f: impl Fn(Act) + Send + Sync + 'static) {
    let _ = ON_ACT.set(Box::new(f));
}

fn act(a: Act) {
    if let Some(f) = ON_ACT.get() {
        f(a);
    }
}

thread_local! {
    /// Distância do ponteiro ao canto da janela enquanto ela é arrastada.
    static GRAB: cell::Cell<Option<(i32, i32)>> = const { cell::Cell::new(None) };
    static ON_TOP: cell::Cell<bool> = const { cell::Cell::new(false) };
}

/// Janela do painel solto. Não usa a movimentação do Windows: em janelas que não recebem foco ela só anda ao soltar.
unsafe extern "system" fn free_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            let (p, r) = (cursor(), bounds(h));
            GRAB.set(Some((p.x - r.left, p.y - r.top)));
            SetCapture(h);
        }
        WM_MOUSEMOVE => {
            if let Some((dx, dy)) = GRAB.get() {
                let (p, r) = (cursor(), bounds(h));
                let size = (r.right - r.left, r.bottom - r.top);
                let (x, y) = snap((p.x - dx, p.y - dy), size, &Screen::at(p));
                let _ = SetWindowPos(h, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
        }
        WM_CAPTURECHANGED => {
            if GRAB.take().is_some() {
                let r = bounds(h);
                act(Act::Moved(r.left, r.top));
            }
        }
        WM_LBUTTONDBLCLK => act(Act::Open),
        WM_RBUTTONUP => menu(h),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}

unsafe fn menu(h: HWND) {
    let Ok(m) = CreatePopupMenu() else { return };
    let top = if ON_TOP.get() { MF_CHECKED } else { MF_UNCHECKED };
    let _ = AppendMenuW(m, MF_STRING, 1, w!("Abrir alkaline"));
    let _ = AppendMenuW(m, MF_STRING | top, 2, w!("Sempre por cima"));
    let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
    let _ = AppendMenuW(m, MF_STRING, 3, w!("Fechar mini-widget"));
    let p = cursor();
    // Sem o primeiro plano, o menu não fecha ao clicar fora dele.
    let _ = SetForegroundWindow(h);
    let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, h, None);
    let _ = DestroyMenu(m);
    match id.0 {
        1 => act(Act::Open),
        2 => act(Act::ToggleTop),
        3 => act(Act::Close),
        _ => {}
    }
}

fn cursor() -> POINT {
    // Os testes não mexem no cursor de quem está usando o PC.
    #[cfg(test)]
    if let Some((x, y)) = *tests::CURSOR.lock() {
        return POINT { x, y };
    }
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    p
}

fn bounds(h: HWND) -> RECT {
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(h, &mut r) };
    r
}

/// Um monitor: área inteira, área sem a barra de tarefas e escala.
struct Screen {
    id: HMONITOR,
    full: RECT,
    work: RECT,
    scale: f32,
}

impl Screen {
    fn new(id: HMONITOR) -> Self {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dx, mut dy) = (96, 96);
        unsafe {
            let _ = GetMonitorInfoW(id, &mut i);
            let _ = GetDpiForMonitor(id, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        }
        Self { id, full: i.rcMonitor, work: i.rcWork, scale: dx as f32 / 96.0 }
    }
    /// O monitor mais perto deste ponto. Vale também para um monitor que foi desligado.
    fn at(p: POINT) -> Self {
        Self::new(unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST) })
    }
    fn of(h: HWND) -> Self {
        Self::new(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY) })
    }
    fn margin(&self) -> i32 {
        (14.0 * self.scale) as i32
    }
    fn is_covered_by(&self, h: HWND) -> bool {
        let (r, s) = (bounds(h), &self.full);
        r.left <= s.left && r.top <= s.top && r.right >= s.right && r.bottom >= s.bottom
    }
    /// Um jogo ou vídeo em tela cheia está na frente? A área de trabalho e uma janela maximizada não contam.
    fn is_busy(&self) -> bool {
        unsafe {
            let front = GetForegroundWindow();
            if front.is_invalid() || MonitorFromWindow(front, MONITOR_DEFAULTTONULL) != self.id {
                return false;
            }
            let mut class = [0u16; 32];
            let n = GetClassNameW(front, &mut class).max(0) as usize;
            let class = String::from_utf16_lossy(&class[..n]);
            class != "Progman" && class != "WorkerW" && !IsZoomed(front).as_bool() && self.is_covered_by(front)
        }
    }
}

/// Encosta na margem quando o painel passa perto dela.
fn snap((x, y): (i32, i32), (w, h): (i32, i32), s: &Screen) -> (i32, i32) {
    let (m, r) = (s.margin(), &s.work);
    let near = |v: i32, a: i32, b: i32| {
        if (v - a).abs() < m {
            a
        } else if (v - b).abs() < m {
            b
        } else {
            v
        }
    };
    (near(x, r.left + m, r.right - m - w), near(y, r.top + m, r.bottom - m - h))
}

/// Mantém o painel inteiro dentro do monitor.
fn fit((x, y): (i32, i32), (w, h): (i32, i32), s: &Screen) -> (i32, i32) {
    let r = &s.work;
    (x.min(r.right - w).max(r.left), y.min(r.bottom - h).max(r.top))
}

struct Panel {
    hwnd: HWND,
    painter: Painter,
    /// O que está na tela: conteúdo, altura da fonte e tamanho.
    shown: Option<(Spec, i32, (i32, i32))>,
    raised: Instant,
}

impl Panel {
    fn new(free: bool) -> Option<Self> {
        unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            DefWindowProcW(h, m, w, l)
        }
        unsafe {
            let inst = GetModuleHandleW(None).ok()?;
            let base = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let (class, title, ex) = if free {
                (w!("alkaline-widget"), w!("alkaline mini-widget"), base)
            } else {
                // Transparente aos cliques: o jogo recebe o mouse como se o painel não existisse.
                (w!("alkaline-painel"), w!("alkaline overlay"), base | WS_EX_TRANSPARENT | WS_EX_TOPMOST)
            };
            // Registrar de novo falha sem consequência.
            RegisterClassW(&WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(if free { free_proc } else { proc }),
                hInstance: inst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: class,
                ..Default::default()
            });
            let hwnd =
                CreateWindowExW(ex, class, title, WS_POPUP, 0, 0, 1, 1, None, None, Some(inst.into()), None).ok()?;
            Some(Self { hwnd, painter: Painter::default(), shown: None, raised: Instant::now() })
        }
    }

    fn show(&mut self, spec: Spec) {
        let screen = match &spec.place {
            Place::Corner(_) => Screen::of(unsafe { GetForegroundWindow() }),
            Place::Free { .. } if self.shown.is_some() => Screen::of(self.hwnd),
            Place::Free { at, .. } => at.map_or_else(
                || Screen::new(unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }),
                |(x, y)| Screen::at(POINT { x, y }),
            ),
        };
        let px = (spec.px * screen.scale).round() as i32;
        let same =
            self.shown.as_ref().is_some_and(|(s, p, _)| *p == px && s.items == spec.items && s.opacity == spec.opacity);
        let size = match (&self.shown, same) {
            (Some((_, _, z)), true) => *z,
            _ => {
                if self.shown.as_ref().is_some_and(|(s, ..)| s.items.len() != spec.items.len()) {
                    // Outras métricas: as larguras antigas não valem mais.
                    self.painter = Painter::default();
                }
                let Some(img) = self.painter.paint(&spec.items, px, spec.opacity) else { return };
                if !upload(self.hwnd, &img) {
                    return;
                }
                (img.w, img.h)
            }
        };
        match &spec.place {
            Place::Corner(c) => self.pin(c, size, &screen),
            Place::Free { at, on_top } => self.float(*at, *on_top, size, &screen),
        }
        self.shown = Some((spec, px, size));
    }

    fn pin(&mut self, corner: &str, size: (i32, i32), screen: &Screen) {
        // Um jogo em tela cheia cobre a barra de tarefas; fora dele, o painel fica acima dela.
        let full = screen.is_covered_by(unsafe { GetForegroundWindow() });
        let (area, m) = (if full { screen.full } else { screen.work }, screen.margin());
        let x = if corner.ends_with('r') { area.right - m - size.0 } else { area.left + m };
        let y = if corner.starts_with('b') { area.bottom - m - size.1 } else { area.top + m };
        // Alguns jogos se põem por cima de tudo de novo; o painel volta ao topo a cada 2 s.
        let mut flags = SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW;
        if self.shown.is_some() && self.raised.elapsed() < Duration::from_secs(2) {
            flags |= SWP_NOZORDER;
        } else {
            self.raised = Instant::now();
        }
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, 0, 0, flags);
        }
    }

    fn float(&mut self, at: Option<(i32, i32)>, on_top: bool, size: (i32, i32), screen: &Screen) {
        // Quem está arrastando manda na posição.
        if GRAB.get().is_some() {
            return;
        }
        let was = self.shown.as_ref().and_then(|(s, ..)| match s.place {
            Place::Free { at, on_top } => Some((at, on_top)),
            _ => None,
        });
        let r = bounds(self.hwnd);
        let place = match was {
            // Continua onde a pessoa deixou, a não ser que a posição salva tenha mudado por outro caminho.
            Some((old, _)) if old == at => (r.left, r.top),
            _ => at.unwrap_or_else(|| {
                let (w, m) = (&screen.work, screen.margin());
                (w.right - m - size.0, w.bottom - m - size.1)
            }),
        };
        let (x, y) = fit(place, size, screen);
        let hide = on_top && screen.is_busy();
        let mut flags = SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOOWNERZORDER;
        flags |= if hide { SWP_HIDEWINDOW } else { SWP_SHOWWINDOW };
        if was.is_some_and(|(_, top)| top == on_top) {
            flags |= SWP_NOZORDER;
        }
        ON_TOP.set(on_top);
        unsafe {
            let _ =
                SetWindowPos(self.hwnd, Some(if on_top { HWND_TOPMOST } else { HWND_NOTOPMOST }), x, y, 0, 0, flags);
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn upload(hwnd: HWND, img: &Image) -> bool {
    let Some(mut d) = Dib::new(img.w, img.h) else { return false };
    d.pixels().copy_from_slice(&img.px);
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    unsafe {
        UpdateLayeredWindow(
            hwnd,
            None,
            None,
            Some(&SIZE { cx: img.w, cy: img.h }),
            Some(d.dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
        .is_ok()
    }
}

thread_local! {
    /// Só existem na thread nativa, dona das janelas.
    static PANELS: RefCell<HashMap<&'static str, Panel>> = RefCell::default();
}

/// Mostra o painel com este conteúdo, criando a janela se preciso.
pub fn show(id: &'static str, spec: Spec) {
    host::post(move || {
        PANELS.with_borrow_mut(|p| {
            if !p.contains_key(id) {
                if let Some(n) = Panel::new(matches!(spec.place, Place::Free { .. })) {
                    p.insert(id, n);
                }
            }
            if let Some(p) = p.get_mut(id) {
                p.show(spec);
            }
        });
    });
}

pub fn hide(id: &'static str) {
    host::post(move || {
        // Solta fora do empréstimo: destruir a janela pode enviar mensagens a esta mesma thread.
        let old = PANELS.with_borrow_mut(|p| p.remove(id));
        drop(old);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::until;

    /// Onde o cursor "está" enquanto um teste arrasta o painel.
    pub static CURSOR: parking_lot::Mutex<Option<(i32, i32)>> = parking_lot::Mutex::new(None);

    fn row(label: &str, cells: &[(&str, &'static str)]) -> Item {
        Item::Row {
            label: label.into(),
            cells: cells.iter().map(|(v, u)| Cell::new((*v).into(), u, Tone::Text)).collect(),
        }
    }

    #[test]
    fn mistura_respeita_transparencia() {
        let mut i = Image { w: 1, h: 1, px: vec![0] };
        i.blend(0, 0, 0xFF0000, 0.5);
        assert_eq!(i.px[0], 0x80800000);
        // De volta ao formato comum, a cor não escurece.
        assert_eq!(i.bytes()[8..], [255, 0, 0, 128]);
        i.blend(0, 0, 0x00FF00, 1.0);
        assert_eq!(i.px[0], 0xFF00FF00);
        i.blend(5, 5, 0, 1.0);
    }

    #[test]
    fn colunas_nao_encolhem() {
        let mut p = Painter::default();
        let wide = p.paint(&[row("GPU", &[("100", "%"), ("1.890", "MHz")])], 14, 0.8).unwrap();
        let narrow = p.paint(&[row("GPU", &[("9", "%"), ("300", "MHz")])], 14, 0.8).unwrap();
        assert_eq!((wide.w, wide.h), (narrow.w, narrow.h));
        let big = p.paint(&[row("GPU", &[("9", "%"), ("300", "MHz")])], 28, 0.8).unwrap();
        assert!(big.h > narrow.h * 3 / 2);
        // O texto aparece: há pixels claros e opacos.
        assert!(wide.px.iter().any(|p| p >> 24 > 240 && p & 255 > 200));
    }

    #[test]
    fn engasgo_aparece_no_grafico() {
        let mut ms = vec![7f32; 800];
        ms[400] = 80.0;
        let (w, h) = (200, 40);
        let mut i = Image { w, h, px: vec![0; (w * h) as usize] };
        graph(&mut i, (0, 0, w, h), &ms, 1.0);
        let bright = |rows: std::ops::Range<i32>| {
            rows.flat_map(|y| (0..w).map(move |x| (y * w + x) as usize)).any(|k| i.px[k] >> 24 > 128)
        };
        assert!(bright(0..4), "o pico precisa chegar ao topo");
        assert!(bright(30..38));
        // Sem quadros, só a linha de base.
        let mut i = Image { w, h, px: vec![0; (w * h) as usize] };
        graph(&mut i, (0, 0, w, h), &[], 1.0);
        assert!(i.px[..(w * (h - 1)) as usize].iter().all(|p| *p == 0));
    }

    #[test]
    fn encosta_na_margem_e_nunca_sai_da_tela() {
        let full = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let s = Screen { id: HMONITOR::default(), full, work: RECT { bottom: 1040, ..full }, scale: 1.0 };
        let size = (200, 100);
        assert_eq!(snap((20, 930), size, &s), (14, 926));
        assert_eq!(snap((500, 500), size, &s), (500, 500));
        // Um monitor que sumiu ou uma resolução menor não deixam o painel fora do alcance.
        assert_eq!(fit((3000, -400), size, &s), (1720, 0));
    }

    #[test]
    fn painel_solto_pode_ser_arrastado() {
        static MOVED: parking_lot::Mutex<Option<Act>> = parking_lot::Mutex::new(None);
        host::start();
        on_act(|a| *MOVED.lock() = Some(a));
        let spec = |value: &str| Spec {
            items: vec![
                Item::Bar { label: "CPU".into(), part: Some(0.5), tone: Tone::Text, cells: vec![] },
                Item::Loose {
                    label: "Rede".into(),
                    cells: Cell::new(value.into(), "KB/s", Tone::Text).into_iter().collect(),
                },
            ],
            px: 13.0,
            opacity: 0.85,
            place: Place::Free { at: Some((300, 200)), on_top: true },
        };
        show("teste", spec("1"));
        // Só a janela deste processo: um alkaline aberto ao lado também pode ter a sua.
        let find = || unsafe {
            let mut h = None;
            loop {
                h = Some(FindWindowExW(None, h, w!("alkaline-widget"), None).ok()?);
                let mut pid = 0;
                GetWindowThreadProcessId(h?, Some(&mut pid));
                if pid == std::process::id() {
                    return h;
                }
            }
        };
        assert!(until(20, || find().is_some_and(|h| bounds(h).left == 300)), "a janela aparece onde foi salva");
        let h = find().unwrap();
        let send = |m: u32, x: i32, y: i32| {
            *CURSOR.lock() = Some((x, y));
            unsafe { SendMessageW(h, m, None, None) };
        };
        send(WM_LBUTTONDOWN, 310, 215);
        send(WM_MOUSEMOVE, 710, 515);
        // Uma leitura nova durante o arrasto não puxa o painel de volta.
        show("teste", spec("2"));
        send(WM_MOUSEMOVE, 730, 535);
        send(WM_LBUTTONUP, 730, 535);
        assert!(until(20, || MOVED.lock().is_some()));
        assert_eq!(*MOVED.lock(), Some(Act::Moved(720, 520)));
        // A posição antiga ainda pode chegar antes de a nova ser salva.
        show("teste", spec("3"));
        let (seen, wait) = std::sync::mpsc::channel();
        host::post(move || {
            let _ = seen.send(());
        });
        wait.recv_timeout(Duration::from_secs(20)).expect("a leitura acima já foi desenhada");
        assert_eq!((bounds(h).left, bounds(h).top), (720, 520));
        hide("teste");
        assert!(until(20, || find().is_none()));
    }
}
