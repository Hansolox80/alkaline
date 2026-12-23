//! Corsair iCUE pela biblioteca oficial (`iCUESDK`, licença MIT), carregada só quando o iCUE está aberto.
//!
//! As cores entram em uma camada acima dos efeitos do iCUE. Uma cor transparente devolve o LED ao iCUE.

use super::color::Rgb;
use super::effect::Look;
use super::{log, Ability, Link, Part, PartZone, Source};
use crate::core::{ApiError, Res};
use libloading::{Library, Symbol};
use std::ffi::{c_char, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

const TEXT: usize = 128;
const MAX_DEVICES: usize = 64;
const MAX_LEDS: usize = 512;
const CONNECTED: u32 = 6;
const REFUSED: u32 = 4;

type Id = [c_char; TEXT];

#[repr(C)]
#[derive(Clone, Copy)]
struct DeviceInfo {
    kind: u32,
    id: Id,
    serial: Id,
    model: Id,
    leds: i32,
    channels: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct LedPosition {
    id: u32,
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct LedColor {
    id: u32,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

/// Versões da biblioteca, do servidor e do iCUE, nesta ordem.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Details([[i32; 3]; 3]);

#[repr(C)]
struct StateChanged {
    state: u32,
    details: Details,
}

type OnState = unsafe extern "C" fn(*mut c_void, *const StateChanged);
type Connect = unsafe extern "C" fn(OnState, *mut c_void) -> u32;
type Disconnect = unsafe extern "C" fn() -> u32;
type GetDetails = unsafe extern "C" fn(*mut Details) -> u32;
type GetDevices = unsafe extern "C" fn(*const i32, i32, *mut DeviceInfo, *mut i32) -> u32;
type GetPositions = unsafe extern "C" fn(*const c_char, i32, *mut LedPosition, *mut i32) -> u32;
type SetColors = unsafe extern "C" fn(*const c_char, i32, *const LedColor) -> u32;

static STATE: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn on_state(_: *mut c_void, e: *const StateChanged) {
    if let Some(e) = e.as_ref() {
        STATE.store(e.state, Ordering::SeqCst);
    }
}

fn explain(code: u32) -> ApiError {
    ApiError::new(match code {
        1 => "O iCUE não está conectado.",
        2 => "Outro programa tem o controle exclusivo deste componente no iCUE.",
        3 => "Esta versão do iCUE não conversa com o alkaline. Atualize o iCUE.",
        6 => "O iCUE não encontra mais este componente.",
        7 => "O iCUE não permitiu a mudança. Ative o SDK nas configurações do iCUE.",
        _ => "O iCUE recusou o comando.",
    })
}

fn check(code: u32) -> Res<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(explain(code))
    }
}

/// Ao lado do app (portátil e instalado) ou nos recursos de desenvolvimento.
fn library() -> Option<PathBuf> {
    const NAME: &str = r"icue\iCUESDK.x64_2019.dll";
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [
        dir.join(NAME),
        dir.join("resources").join(NAME),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources").join(NAME),
    ]
    .into_iter()
    .find(|p| p.exists())
}

struct Device {
    id: Id,
    leds: Vec<u32>,
}

pub struct Icue {
    lib: Library,
    devices: Vec<Device>,
    parts: Vec<Part>,
}

impl Icue {
    /// Devolve também a versão do iCUE.
    pub fn open() -> Res<(Self, String)> {
        let path =
            library().ok_or_else(|| ApiError::new("Falta o arquivo iCUESDK.x64_2019.dll na pasta do alkaline."))?;
        Self::with(path)
    }

    fn with(path: PathBuf) -> Res<(Self, String)> {
        // SAFETY: biblioteca oficial da Corsair, distribuída com o alkaline; as assinaturas seguem o iCUESDK.h 4.
        let lib = unsafe { Library::new(&path) }
            .map_err(|_| ApiError::new("A biblioteca do iCUE não carregou. Reinstale o iCUE, que traz o que falta."))?;
        let mut s = Self { lib, devices: vec![], parts: vec![] };
        STATE.store(0, Ordering::SeqCst);
        unsafe {
            check(s.get::<Connect>(b"CorsairConnect\0")?(on_state, std::ptr::null_mut()))?;
        }
        let t = Instant::now();
        loop {
            match STATE.load(Ordering::SeqCst) {
                CONNECTED => break,
                REFUSED => {
                    return Err(ApiError::new("O iCUE recusou a conexão. Ative o SDK nas configurações do iCUE."));
                }
                _ if t.elapsed() > Duration::from_secs(4) => {
                    return Err(ApiError::new(
                        "O iCUE não respondeu. Confira se o SDK está ativo nas configurações dele.",
                    ));
                }
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        let mut d = Details::default();
        unsafe { check(s.get::<GetDetails>(b"CorsairGetSessionDetails\0")?(&mut d))? };
        let v = d.0[2];
        let version = format!("{}.{}.{}", v[0], v[1], v[2]);
        log::add(Source::Icue, format!("CorsairConnect: iCUE {version}"));
        s.refresh()?;
        Ok((s, version))
    }

    unsafe fn get<T>(&self, name: &[u8]) -> Res<Symbol<'_, T>> {
        self.lib.get(name).map_err(|_| ApiError::new("A biblioteca do iCUE não tem as funções esperadas."))
    }

    fn refresh(&mut self) -> Res<()> {
        let zero = DeviceInfo { kind: 0, id: [0; TEXT], serial: [0; TEXT], model: [0; TEXT], leds: 0, channels: 0 };
        let mut all = vec![zero; MAX_DEVICES];
        let mut n = 0;
        let any = -1i32;
        unsafe {
            let f = self.get::<GetDevices>(b"CorsairGetDevices\0")?;
            check(f(&any, MAX_DEVICES as i32, all.as_mut_ptr(), &mut n))?;
        }
        all.truncate(n.clamp(0, MAX_DEVICES as i32) as usize);
        self.devices.clear();
        self.parts.clear();
        for d in all.iter().filter(|d| d.leds > 0) {
            let mut leds = vec![LedPosition::default(); MAX_LEDS];
            let mut n = 0;
            unsafe {
                let f = self.get::<GetPositions>(b"CorsairGetLedPositions\0")?;
                check(f(d.id.as_ptr(), MAX_LEDS as i32, leds.as_mut_ptr(), &mut n))?;
            }
            leds.truncate(n.clamp(0, MAX_LEDS as i32) as usize);
            let name = text(&d.model);
            log::add(Source::Icue, format!("Componente {}: {name}, {} LEDs", self.parts.len(), leds.len()));
            let (id, serial) = (text(&d.id), text(&d.serial));
            let mut info = vec![("Identificador", id.clone())];
            if !serial.is_empty() {
                info.push(("Série", serial));
            }
            self.parts.push(Part {
                key: format!("icue:{id}"),
                source: Source::Icue,
                zones: vec![PartZone {
                    name: name.clone(),
                    start: 0,
                    count: leds.len(),
                    leds: leds.len() as u32,
                    min: 0,
                    max: 0,
                }],
                name,
                vendor: "Corsair".into(),
                kind: kind(d.kind),
                pos: spread(&leds),
                ability: Ability::PerLed,
                native: vec![],
                info,
            });
            self.devices.push(Device { id: d.id, leds: leds.iter().map(|l| l.id).collect() });
        }
        Ok(())
    }

    fn set(&self, part: usize, colors: impl Iterator<Item = (Rgb, u8)>) -> Res<()> {
        let d = &self.devices[part];
        let leds: Vec<LedColor> =
            d.leds.iter().zip(colors).map(|(id, (c, a))| LedColor { id: *id, r: c.r, g: c.g, b: c.b, a }).collect();
        unsafe {
            check(self.get::<SetColors>(b"CorsairSetLedColors\0")?(d.id.as_ptr(), leds.len() as i32, leds.as_ptr()))
        }
    }
}

fn text(b: &Id) -> String {
    let bytes: Vec<u8> = b.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect();
    String::from_utf8_lossy(&bytes).trim().to_string()
}

/// Posição horizontal de cada LED dentro do componente.
fn spread(leds: &[LedPosition]) -> Vec<f32> {
    let lo = leds.iter().map(|l| l.x).fold(f64::INFINITY, f64::min);
    let hi = leds.iter().map(|l| l.x).fold(f64::NEG_INFINITY, f64::max);
    let width = if hi > lo { hi - lo } else { 1.0 };
    leds.iter().map(|l| ((l.x - lo) / width) as f32).collect()
}

fn kind(k: u32) -> &'static str {
    match k {
        0x0001 => "keyboard",
        0x0002 => "mouse",
        0x0004 => "mousemat",
        0x0008 => "headset",
        0x0010 => "stand",
        0x0020 | 0x0040 => "strip",
        0x0080 => "ram",
        0x0100 => "cooler",
        0x0200 => "motherboard",
        0x0400 => "gpu",
        0x1000 => "gamepad",
        _ => "other",
    }
}

impl Link for Icue {
    fn source(&self) -> Source {
        Source::Icue
    }
    fn parts(&self) -> &[Part] {
        &self.parts
    }
    fn paint(&mut self, part: usize, colors: &[Rgb]) -> Res<()> {
        self.set(part, colors.iter().map(|c| (*c, 255)))
    }
    fn native(&mut self, _: usize, _: &Look) -> Res<bool> {
        Ok(false)
    }
    fn release(&mut self, part: usize) -> Res<()> {
        self.set(part, std::iter::repeat((Rgb::BLACK, 0)))
    }
    fn idle(&mut self) -> Res<bool> {
        if STATE.load(Ordering::SeqCst) == CONNECTED {
            Ok(false)
        } else {
            Err(ApiError::new("O iCUE foi fechado."))
        }
    }
}

impl Drop for Icue {
    fn drop(&mut self) {
        unsafe {
            if let Ok(f) = self.get::<Disconnect>(b"CorsairDisconnect\0") {
                f();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    /// Tamanhos e posições iguais aos do `iCUESDK.h`: um erro aqui derrubaria o app dentro da biblioteca.
    #[test]
    fn estruturas_no_formato_da_corsair() {
        assert_eq!(size_of::<DeviceInfo>(), 4 + 3 * 128 + 8);
        assert_eq!(offset_of!(DeviceInfo, leds), 388);
        assert_eq!((size_of::<LedPosition>(), offset_of!(LedPosition, x)), (24, 8));
        assert_eq!(size_of::<LedColor>(), 8);
        assert_eq!((size_of::<StateChanged>(), offset_of!(StateChanged, details)), (40, 4));
    }

    #[test]
    fn posicao_dos_leds() {
        let at = |x| LedPosition { id: 1, x, y: 0.0 };
        assert_eq!(spread(&[at(10.0), at(20.0), at(30.0)]), vec![0.0, 0.5, 1.0]);
        assert_eq!(spread(&[at(7.0)]), vec![0.0]);
        assert!(spread(&[]).is_empty());
    }
}
