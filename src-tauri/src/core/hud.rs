//! Native panels on top of everything: the overlay inside the game and the mini-widget.
//!
//! GDI draws the text and the rest is painted right here: no Direct2D is loaded and the GPU stays asleep.

use super::host;
use super::win::{guarded, wide};
use crate::i18n::{self, msg};
use std::cell::{self, RefCell};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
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
            Tone::Warn => 0xC9B48C,
            Tone::Crit => 0xC98A8F,
        }
    }

    /// Fill of a bar. It only gets a color when the value deserves attention.
    fn fill(self) -> u32 {
        match self {
            Tone::Text | Tone::Dim => LINE,
            t => t.rgb(),
        }
    }

    /// Tone from two limits, like `toneFor` in the interface.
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
    /// A row of the grid. The columns line up between rows.
    Row { label: String, cells: Vec<Option<Cell>> },
    /// Row with a bar from 0 to 1 between the name and the columns. `None` = no reading.
    Bar { label: String, part: Option<f32>, tone: Tone, cells: Vec<Option<Cell>> },
    /// Name and values aligned to the right, outside the grid.
    Loose { label: String, cells: Vec<Cell> },
    /// Duration of the frames in ms, from oldest to newest.
    Graph(Vec<f32>),
    /// Notice that takes the whole row.
    Note(String),
}

/// Image whose color is already multiplied by the transparency, as Windows asks for (0xAARRGGBB).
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

    /// Width and height (u32, little-endian) followed by plain RGBA pixels, for the interface.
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

/// 32-bit bitmap with its own DC.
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
        // SAFETY: the section has exactly w × h pixels of 32 bits and lives as long as the bitmap.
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
    /// From the baseline to the top and to the bottom of the main font.
    ascent: i32,
    height: i32,
}

/// Draws the grid. Remembers the width of the columns so that the panel doesn't jitter when the numbers change.
#[derive(Default)]
pub struct Painter {
    px: i32,
    fonts: Option<Fonts>,
    glyphs: Option<Dib>,
    label: i32,
    /// Width of the value and of the unit in each column.
    cols: Vec<(i32, i32)>,
    /// Longest row outside the grid.
    loose: i32,
}

impl Painter {
    /// `px` is the height of the main font in pixels; `opacity` applies only to the background.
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
        // An empty column takes no space.
        let col_w = |c: &(i32, i32)| if c.0 == 0 { 0 } else { gap + c.0 + c.1 };
        let grid: i32 = self.cols.iter().map(col_w).sum();
        let bar = if bars { gap + f(5.0) } else { 0 };
        let inner = (self.label + bar + grid).max(f(12.0)).max(note).max(self.loose);
        // With bars, the columns go to the right and the bar takes what is left.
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
                        // A rounded end needs at least its own height.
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
    /// Strength of the dark outline that keeps the text readable over an almost transparent background.
    halo: f32,
}

impl Text<'_> {
    /// GDI doesn't write transparency. The text is drawn in white on black, and the brightness becomes coverage.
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
        #[cfg(test)]
        tests::note(s, x, base - tm.tmAscent, z.cx, tm.tmHeight);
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

/// Background with rounded corners and a subtle border.
fn panel(img: &mut Image, r: f32, opacity: f32) {
    let (hw, hh) = (img.w as f32 / 2.0, img.h as f32 / 2.0);
    for y in 0..img.h {
        for x in 0..img.w {
            let dx = (x as f32 + 0.5 - hw).abs() - (hw - r);
            let dy = (y as f32 + 0.5 - hh).abs() - (hh - r);
            // Distance to the edge; negative on the inside.
            let d = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
            let cover = |d: f32| (0.5 - d).clamp(0.0, 1.0);
            img.blend(x, y, PANEL, cover(d) * opacity);
            img.blend(x, y, 0xFFFFFF, (cover(d) - cover(d + 1.0)) * 0.10 * opacity);
        }
    }
}

/// Bar with rounded ends.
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

/// Timeline of the frames. Each column shows the slowest frame of its stretch, so that no stutter disappears.
fn graph(img: &mut Image, (x0, y0, w, h): (i32, i32, i32, i32), ms: &[f32], thick: f32) {
    let cols = w as usize;
    let mut v = vec![0f32; cols];
    let total: f64 = ms.iter().map(|m| *m as f64).sum();
    if ms.len() >= 2 && total > 0.0 {
        let span = total.max(GRAPH_S * 1000.0);
        // Aligned to the right: the newest frame stays at the edge.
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
            // Part of the pixel covered by the line.
            let c = (hi.min(y as f32 + 0.5) - lo.max(y as f32 - 0.5)).clamp(0.0, 1.0);
            img.blend(x0 + x as i32, y0 + y, LINE, c);
        }
    }
}

/// Stretch shown in the graph, in seconds.
pub const GRAPH_S: f64 = 8.0;

#[derive(Clone, PartialEq, Debug)]
pub struct Spec {
    pub items: Vec<Item>,
    /// Height of the font at 100% scaling.
    pub px: f32,
    pub opacity: f32,
    pub place: Place,
}

/// Where the panel sits.
#[derive(Clone, PartialEq, Debug)]
pub enum Place {
    /// "tl", "tr", "bl" or "br", on the monitor of the window in use. Clicks go through to the game.
    Corner(String),
    /// Loose on the desktop, for the person to drag. Without a position, it starts in the bottom right corner.
    Free { at: Option<(i32, i32)>, on_top: bool },
}

/// What the person did with the loose panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Moved(i32, i32),
    Open,
    ToggleTop,
    Close,
}

type OnAct = Box<dyn Fn(Act) + Send + Sync>;
static ON_ACT: OnceLock<OnAct> = OnceLock::new();

/// Who takes care of the loose panel. Called on the native thread.
pub fn on_act(f: impl Fn(Act) + Send + Sync + 'static) {
    let _ = ON_ACT.set(Box::new(f));
}

fn act(a: Act) {
    if let Some(f) = ON_ACT.get() {
        guarded(|| f(a));
    }
}

thread_local! {
    /// Distance from the pointer to the corner of the window while it's being dragged.
    static GRAB: cell::Cell<Option<(i32, i32)>> = const { cell::Cell::new(None) };
    static ON_TOP: cell::Cell<bool> = const { cell::Cell::new(false) };
}

/// Window of the loose panel. It doesn't use Windows' own moving: windows that don't take focus only move when
/// released.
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
                // On the edge of two monitors, the place where it stays isn't the one where it was dropped.
                let r = bounds(h);
                let (x, y) = fit((r.left, r.top), (r.right - r.left, r.bottom - r.top), &Screen::of(h));
                act(Act::Moved(x, y));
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
    // Windows copies the text while adding the item.
    let add = |flags, id, text: i18n::Text| {
        let text = wide(&text.to_string());
        let _ = AppendMenuW(m, MF_STRING | flags, id, PCWSTR(text.as_ptr()));
    };
    add(MF_UNCHECKED, 1, msg::tray_open());
    add(top, 2, msg::widget_on_top());
    let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
    add(MF_UNCHECKED, 3, msg::widget_close());
    let p = cursor();
    // Without the foreground, the menu doesn't close when the person clicks outside it.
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
    // The tests don't move the cursor of whoever is using the PC.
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

/// A monitor: whole area, area without the taskbar and scaling.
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
    /// The monitor closest to this point. It also works for a monitor that was turned off.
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
    /// Is a game or a video in full screen in front? The desktop and a maximized window don't count.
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

/// Snaps to the margin when the panel gets close to it.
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

/// Keeps the whole panel inside the monitor.
fn fit((x, y): (i32, i32), (w, h): (i32, i32), s: &Screen) -> (i32, i32) {
    let r = &s.work;
    (x.min(r.right - w).max(r.left), y.min(r.bottom - h).max(r.top))
}

struct Panel {
    hwnd: HWND,
    painter: Painter,
    /// What is on the screen: content, font height and size.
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
                // Transparent to clicks: the game gets the mouse as if the panel weren't there.
                (w!("alkaline-panel"), w!("alkaline overlay"), base | WS_EX_TRANSPARENT | WS_EX_TOPMOST)
            };
            // Registering again fails without consequences.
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
                    // Other metrics: the old widths no longer apply.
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
        // A game in full screen covers the taskbar; otherwise, the panel stays above it.
        let full = screen.is_covered_by(unsafe { GetForegroundWindow() });
        let (area, m) = (if full { screen.full } else { screen.work }, screen.margin());
        let x = if corner.ends_with('r') { area.right - m - size.0 } else { area.left + m };
        let y = if corner.starts_with('b') { area.bottom - m - size.1 } else { area.top + m };
        // Some games put themselves on top of everything again; the panel goes back to the top every 2 s.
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
        // Whoever is dragging decides the position.
        if GRAB.get().is_some() {
            return;
        }
        let was = self.shown.as_ref().and_then(|(s, ..)| match s.place {
            Place::Free { at, on_top } => Some((at, on_top)),
            _ => None,
        });
        let r = bounds(self.hwnd);
        let place = match was {
            // Stays where the person left it, unless the saved position changed some other way.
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
    /// They only exist on the native thread, which owns the windows.
    static PANELS: RefCell<HashMap<&'static str, Panel>> = RefCell::default();
}

/// Shows the panel with this content, creating the window if needed.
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
        // Dropped outside the borrow: destroying the window may send messages to this same thread.
        let old = PANELS.with_borrow_mut(|p| p.remove(id));
        drop(old);
    });
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::core::until;

    /// Where the cursor "is" while a test drags the panel.
    pub static CURSOR: parking_lot::Mutex<Option<(i32, i32)>> = parking_lot::Mutex::new(None);

    struct Word {
        text: String,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    thread_local! {
        /// Every text that this thread drew, in the order of the drawing.
        static WORDS: RefCell<Vec<Word>> = RefCell::default();
    }

    pub fn note(text: &str, left: i32, top: i32, w: i32, h: i32) {
        WORDS.with_borrow_mut(|l| l.push(Word { text: text.into(), left, top, right: left + w, bottom: top + h }));
    }

    /// Draws a panel and says what is out of place in it.
    pub fn flaws(painter: &mut Painter, items: &[Item], px: i32) -> Vec<String> {
        WORDS.take();
        let img = painter.paint(items, px, 0.8).expect("GDI draws");
        judge(&WORDS.take(), items, (img.w, img.h), px)
    }

    /// Words past the frame or over each other, and columns whose values don't end together.
    fn judge(words: &[Word], items: &[Item], (w, h): (i32, i32), px: i32) -> Vec<String> {
        let mut out = vec![];
        for (i, a) in words.iter().enumerate() {
            // The frame keeps more than half of a letter free on each side.
            if a.left < px / 2 || a.right > w - px / 2 || a.top < 0 || a.bottom > h {
                out.push(format!("\"{}\" goes past the frame", a.text));
            }
            for b in &words[i + 1..] {
                // The boxes of two lines may share the room of the accents.
                let shared = a.bottom.min(b.bottom) - a.top.max(b.top);
                if shared > (a.bottom - a.top) / 3 && a.right.min(b.right) > a.left.max(b.left) {
                    out.push(format!("\"{}\" is over \"{}\"", b.text, a.text));
                }
            }
        }
        let mut ends: HashMap<usize, i32> = HashMap::new();
        let mut drawn = words.iter();
        let mut next =
            |text: &str| if text.is_empty() { None } else { drawn.next().inspect(|w| assert_eq!(w.text, text)) };
        for i in items {
            match i {
                Item::Graph(_) => {}
                Item::Note(t) => drop(next(t)),
                Item::Loose { label, cells } => {
                    next(label);
                    for c in cells.iter().rev() {
                        next(&c.value);
                        next(c.unit);
                    }
                }
                Item::Row { label, cells } | Item::Bar { label, cells, .. } => {
                    next(label);
                    for (n, c) in cells.iter().enumerate().filter_map(|(n, c)| Some((n, c.as_ref()?))) {
                        let value = next(&c.value);
                        next(c.unit);
                        if value.is_some_and(|v| *ends.entry(n).or_insert(v.right) != v.right) {
                            out.push(format!("\"{}\" is out of its column", c.value));
                        }
                    }
                }
            }
        }
        out
    }

    #[test]
    fn a_panel_out_of_place_is_noticed() {
        let word = |text: &str, left, top, w| Word { text: text.into(), left, top, right: left + w, bottom: top + 18 };
        let items = [row("GPU", &[("100", "%")]), row("CPU", &[("7", "%")])];
        let line = |y, value, x: i32, w| {
            [value, "%"].map(|t| word(t, if t == "%" { x + w + 2 } else { x }, y, if t == "%" { 9 } else { w }))
        };
        let panel = |second: [Word; 2], first: i32| {
            let mut l = vec![word("GPU", first, 8, 30)];
            l.extend(line(8, "100", 60, 24));
            l.push(word("CPU", 11, 30, 30));
            l.extend(second);
            judge(&l, &items, (110, 60), 14)
        };
        assert_eq!(panel(line(30, "7", 76, 8), 11), [""; 0]);
        assert_eq!(panel(line(30, "7", 70, 8), 11), ["\"7\" is out of its column"]);
        assert_eq!(panel(line(30, "7", 76, 8), 2), ["\"GPU\" goes past the frame"]);
        assert_eq!(panel(line(12, "7", 76, 8), 11), ["\"7\" is over \"100\"", "\"%\" is over \"%\""]);
    }

    fn row(label: &str, cells: &[(&str, &'static str)]) -> Item {
        Item::Row {
            label: label.into(),
            cells: cells.iter().map(|(v, u)| Cell::new((*v).into(), u, Tone::Text)).collect(),
        }
    }

    #[test]
    fn blending_respects_transparency() {
        let mut i = Image { w: 1, h: 1, px: vec![0] };
        i.blend(0, 0, 0xFF0000, 0.5);
        assert_eq!(i.px[0], 0x80800000);
        // Back in the plain format, the color doesn't get darker.
        assert_eq!(i.bytes()[8..], [255, 0, 0, 128]);
        i.blend(0, 0, 0x00FF00, 1.0);
        assert_eq!(i.px[0], 0xFF00FF00);
        i.blend(5, 5, 0, 1.0);
    }

    #[test]
    fn columns_do_not_shrink() {
        let mut p = Painter::default();
        let wide = p.paint(&[row("GPU", &[("100", "%"), ("1.890", "MHz")])], 14, 0.8).unwrap();
        let narrow = p.paint(&[row("GPU", &[("9", "%"), ("300", "MHz")])], 14, 0.8).unwrap();
        assert_eq!((wide.w, wide.h), (narrow.w, narrow.h));
        let big = p.paint(&[row("GPU", &[("9", "%"), ("300", "MHz")])], 28, 0.8).unwrap();
        assert!(big.h > narrow.h * 3 / 2);
        // The text shows up: there are light, opaque pixels.
        assert!(wide.px.iter().any(|p| p >> 24 > 240 && p & 255 > 200));
    }

    #[test]
    fn a_stutter_shows_in_the_graph() {
        let mut ms = vec![7f32; 800];
        ms[400] = 80.0;
        let (w, h) = (200, 40);
        let mut i = Image { w, h, px: vec![0; (w * h) as usize] };
        graph(&mut i, (0, 0, w, h), &ms, 1.0);
        let bright = |rows: std::ops::Range<i32>| {
            rows.flat_map(|y| (0..w).map(move |x| (y * w + x) as usize)).any(|k| i.px[k] >> 24 > 128)
        };
        assert!(bright(0..4), "the peak has to reach the top");
        assert!(bright(30..38));
        // Without frames, only the baseline.
        let mut i = Image { w, h, px: vec![0; (w * h) as usize] };
        graph(&mut i, (0, 0, w, h), &[], 1.0);
        assert!(i.px[..(w * (h - 1)) as usize].iter().all(|p| *p == 0));
    }

    #[test]
    fn snaps_to_the_margin_and_never_leaves_the_screen() {
        let full = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let s = Screen { id: HMONITOR::default(), full, work: RECT { bottom: 1040, ..full }, scale: 1.0 };
        let size = (200, 100);
        assert_eq!(snap((20, 930), size, &s), (14, 926));
        assert_eq!(snap((500, 500), size, &s), (500, 500));
        // A monitor that disappeared or a lower resolution never leaves the panel out of reach.
        assert_eq!(fit((3000, -400), size, &s), (1720, 0));
    }

    #[test]
    fn a_loose_panel_can_be_dragged() {
        static MOVED: parking_lot::Mutex<Option<Act>> = parking_lot::Mutex::new(None);
        host::start();
        on_act(|a| *MOVED.lock() = Some(a));
        let spec = |value: &str| Spec {
            items: vec![
                Item::Bar { label: "CPU".into(), part: Some(0.5), tone: Tone::Text, cells: vec![] },
                Item::Loose {
                    label: "Network".into(),
                    cells: Cell::new(value.into(), "KB/s", Tone::Text).into_iter().collect(),
                },
            ],
            px: 13.0,
            opacity: 0.85,
            place: Place::Free { at: Some((300, 200)), on_top: true },
        };
        show("test", spec("1"));
        // Only the window of this process: an alkaline running next to it may have its own too.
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
        assert!(until(20, || find().is_some_and(|h| bounds(h).left == 300)), "the window shows up where it was saved");
        let h = find().unwrap();
        let send = |m: u32, x: i32, y: i32| {
            *CURSOR.lock() = Some((x, y));
            unsafe { SendMessageW(h, m, None, None) };
        };
        send(WM_LBUTTONDOWN, 310, 215);
        send(WM_MOUSEMOVE, 710, 515);
        // A new reading during the drag doesn't pull the panel back.
        show("test", spec("2"));
        send(WM_MOUSEMOVE, 730, 535);
        send(WM_LBUTTONUP, 730, 535);
        assert!(until(20, || MOVED.lock().is_some()));
        assert_eq!(*MOVED.lock(), Some(Act::Moved(720, 520)));
        let drawn = || {
            let (seen, wait) = std::sync::mpsc::channel();
            host::post(move || {
                let _ = seen.send(());
            });
            wait.recv_timeout(Duration::from_secs(20)).expect("the last reading has already been drawn");
            (bounds(h).left, bounds(h).top)
        };
        // The old position may still arrive before the new one is saved.
        show("test", spec("3"));
        assert_eq!(drawn(), (720, 520));
        // Dropped with a part outside the monitor, it's pulled back inside: that is the place to remember.
        *MOVED.lock() = None;
        send(WM_LBUTTONDOWN, 730, 530);
        send(WM_MOUSEMOVE, -30, 530);
        send(WM_LBUTTONUP, -30, 530);
        assert!(until(20, || MOVED.lock().is_some()));
        let Some(Act::Moved(x, y)) = MOVED.lock().take() else { panic!("it only moved") };
        show("test", Spec { place: Place::Free { at: Some((x, y)), on_top: true }, ..spec("4") });
        assert_eq!(drawn(), (x, y));
        hide("test");
        assert!(until(20, || find().is_none()));
    }
}
