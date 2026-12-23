//! Cliente do protocolo OpenRGB SDK (versões 0 a 5) por TCP local.
//!
//! O servidor aceita a versão mais baixa entre os dois lados. A 5 usa índices para os componentes e é entendida por
//! todas as versões publicadas do OpenRGB.

use super::color::Rgb;
use super::effect::{Effect, Look};
use super::{log, Ability, Link, Part, PartZone, Source};
use crate::core::paths::{read_json, write_json};
use crate::core::{ApiError, Res};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

const VERSION: u32 = 5;
const MAX_PACKET: usize = 8 << 20;
const MAGIC: &[u8; 4] = b"ORGB";
const WAIT: Duration = Duration::from_secs(4);

/// Identificadores dos pacotes.
mod id {
    pub const COUNT: u32 = 0;
    pub const DATA: u32 = 1;
    pub const PROTOCOL: u32 = 40;
    pub const CLIENT_NAME: u32 = 50;
    pub const LIST_UPDATED: u32 = 100;
    pub const RESIZE_ZONE: u32 = 1000;
    pub const UPDATE_LEDS: u32 = 1050;
    pub const UPDATE_MODE: u32 = 1101;
}

const HAS_SPEED: u32 = 1;
const HAS_BRIGHTNESS: u32 = 1 << 4;
const HAS_PER_LED: u32 = 1 << 5;
const HAS_MODE_COLOR: u32 = 1 << 6;
const HAS_RANDOM: u32 = 1 << 7;
/// O componente grava o modo na memória a cada mudança.
const SAVES_ALWAYS: u32 = 1 << 9;

const COLOR_PER_LED: u32 = 1;
const COLOR_MODE: u32 = 2;
const COLOR_RANDOM: u32 = 3;

/// A zona aceita vários LEDs só nos efeitos do componente; por LED ela tem uma cor.
const ZONE_EFFECTS_ONLY: u32 = 1;
const NO_LED: u32 = u32::MAX;

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }
    fn u16(&mut self) -> Option<usize> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    /// Texto com o tamanho antes e um zero no fim.
    fn text(&mut self) -> Option<String> {
        let n = self.u16()?;
        let b = self.take(n)?;
        let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
        Some(String::from_utf8_lossy(&b[..end]).trim().to_string())
    }
    fn colors(&mut self) -> Option<Vec<u32>> {
        let n = self.u16()?;
        (0..n).map(|_| self.u32()).collect()
    }
}

fn put(out: &mut Vec<u8>, v: u32) {
    out.extend(v.to_le_bytes());
}

fn put_colors(out: &mut Vec<u8>, colors: impl ExactSizeIterator<Item = u32>) {
    out.extend((colors.len() as u16).to_le_bytes());
    colors.for_each(|c| put(out, c));
}

/// Preenche os quatro primeiros bytes com o tamanho do bloco, que os inclui.
fn sized(mut block: Vec<u8>) -> Vec<u8> {
    let n = block.len() as u32;
    block[..4].copy_from_slice(&n.to_le_bytes());
    block
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mode {
    pub name: String,
    value: u32,
    flags: u32,
    /// Mínimo e máximo. Em alguns componentes o mínimo é o número maior.
    speed_range: (u32, u32),
    brightness_range: (u32, u32),
    colors_range: (u32, u32),
    speed: u32,
    brightness: u32,
    direction: u32,
    color_mode: u32,
    colors: Vec<u32>,
}

impl Mode {
    fn read(r: &mut Reader, version: u32) -> Option<Self> {
        let mut m = Self { name: r.text()?, value: r.u32()?, flags: r.u32()?, ..Default::default() };
        m.speed_range = (r.u32()?, r.u32()?);
        if version >= 3 {
            m.brightness_range = (r.u32()?, r.u32()?);
        }
        m.colors_range = (r.u32()?, r.u32()?);
        m.speed = r.u32()?;
        if version >= 3 {
            m.brightness = r.u32()?;
        }
        m.direction = r.u32()?;
        m.color_mode = r.u32()?;
        m.colors = r.colors()?;
        Some(m)
    }

    fn write(&self, version: u32, out: &mut Vec<u8>) {
        out.extend((self.name.len() as u16 + 1).to_le_bytes());
        out.extend(self.name.as_bytes());
        out.push(0);
        put(out, self.value);
        put(out, self.flags);
        put(out, self.speed_range.0);
        put(out, self.speed_range.1);
        if version >= 3 {
            put(out, self.brightness_range.0);
            put(out, self.brightness_range.1);
        }
        put(out, self.colors_range.0);
        put(out, self.colors_range.1);
        put(out, self.speed);
        if version >= 3 {
            put(out, self.brightness);
        }
        put(out, self.direction);
        put(out, self.color_mode);
        put_colors(out, self.colors.iter().copied());
    }

    fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    fn is(&self, names: &[&str]) -> bool {
        names.iter().any(|n| self.name.eq_ignore_ascii_case(n))
    }

    /// Mesmo modo com as escolhas da pessoa.
    fn dressed(&self, look: &Look) -> Self {
        let pick = |(lo, hi): (u32, u32), pct: u8| {
            (lo as f64 + (hi as f64 - lo as f64) * pct.min(100) as f64 / 100.0).round() as u32
        };
        let mut m = self.clone();
        if m.has(HAS_SPEED) {
            m.speed = pick(m.speed_range, look.speed);
        }
        if m.has(HAS_BRIGHTNESS) {
            m.brightness = pick(m.brightness_range, look.brightness);
        }
        if look.effect == Effect::Rainbow {
            if m.has(HAS_RANDOM) && !m.has(HAS_MODE_COLOR) {
                m.color_mode = COLOR_RANDOM;
            }
        } else if m.has(HAS_MODE_COLOR) {
            m.color_mode = COLOR_MODE;
            let n = m.colors.len().max(m.colors_range.0 as usize).max(1);
            // Sem ajuste próprio de brilho, ele entra na cor.
            let k = if m.has(HAS_BRIGHTNESS) { 1.0 } else { look.brightness as f32 / 100.0 };
            m.colors = vec![look.color.scaled(k).bgr(); n];
        } else if m.has(HAS_PER_LED) {
            m.color_mode = COLOR_PER_LED;
        }
        m
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Zone {
    name: String,
    min: u32,
    max: u32,
    count: u32,
    /// Quantos LEDs aceitam cor individual.
    lit: usize,
    /// Posição horizontal de cada LED, quando a zona é uma matriz (teclados).
    columns: Option<Vec<f32>>,
}

impl Zone {
    fn read(r: &mut Reader, version: u32) -> Option<Self> {
        let mut z = Self { name: r.text()?, ..Default::default() };
        let _kind = r.u32()?;
        (z.min, z.max, z.count) = (r.u32()?, r.u32()?, r.u32()?);
        z.lit = z.count as usize;
        let matrix = r.u16()?;
        if matrix > 0 {
            let map = r.take(matrix)?;
            z.columns = columns(map, z.lit);
        }
        if version >= 4 {
            for _ in 0..r.u16()? {
                r.text()?;
                r.take(12)?;
            }
        }
        if version >= 5 && r.u32()? & ZONE_EFFECTS_ONLY != 0 {
            z.lit = z.lit.min(1);
            z.columns = None;
        }
        Some(z)
    }
}

/// Mapa altura × largura com o número do LED de cada posição.
fn columns(map: &[u8], leds: usize) -> Option<Vec<f32>> {
    let mut r = Reader { b: map, at: 0 };
    let (h, w) = (r.u32()? as usize, r.u32()? as usize);
    let mut out = vec![0.0; leds];
    for i in 0..h.checked_mul(w)? {
        let led = r.u32()?;
        if led != NO_LED {
            if let Some(x) = out.get_mut(led as usize) {
                *x = (i % w) as f32 / (w - 1).max(1) as f32;
            }
        }
    }
    Some(out)
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Controller {
    kind: u32,
    name: String,
    vendor: String,
    description: String,
    version: String,
    serial: String,
    location: String,
    modes: Vec<Mode>,
    active: usize,
    zones: Vec<Zone>,
    colors: Vec<u32>,
}

impl Controller {
    fn read(b: &[u8], version: u32) -> Option<Self> {
        let mut r = Reader { b, at: 4 };
        let mut c = Self { kind: r.u32()?, name: r.text()?, ..Default::default() };
        if version >= 1 {
            c.vendor = r.text()?;
        }
        c.description = r.text()?;
        c.version = r.text()?;
        c.serial = r.text()?;
        c.location = r.text()?;
        let modes = r.u16()?;
        c.active = r.u32()? as usize;
        c.modes = (0..modes).map(|_| Mode::read(&mut r, version)).collect::<Option<_>>()?;
        let zones = r.u16()?;
        c.zones = (0..zones).map(|_| Zone::read(&mut r, version)).collect::<Option<_>>()?;
        for _ in 0..r.u16()? {
            r.text()?;
            r.u32()?;
        }
        c.colors = r.colors()?;
        Some(c)
    }

    /// Modo em que cada LED recebe a sua cor, na mesma ordem de preferência do próprio OpenRGB.
    fn per_led(&self) -> Option<usize> {
        ["Direct", "Custom", "Static"]
            .iter()
            .find_map(|n| self.modes.iter().position(|m| m.has(HAS_PER_LED) && m.is(&[n])))
            .or_else(|| self.modes.iter().position(|m| m.has(HAS_PER_LED) && !m.has(HAS_SPEED)))
    }

    /// Modo que aceita uma cor só para o componente inteiro.
    fn single(&self) -> Option<usize> {
        self.modes.iter().position(|m| m.has(HAS_MODE_COLOR) && m.is(&["Static", "Direct", "Custom", "Solid"]))
    }

    /// Efeito gravado no próprio componente.
    fn native(&self, e: Effect) -> Option<usize> {
        let names: &[&str] = match e {
            Effect::Breathing => &["Breathing", "Breath", "Breathe", "Pulse", "Pulsing"],
            Effect::Rainbow => {
                &["Rainbow Wave", "Rainbow", "Spectrum Wave", "Color Wave", "Spectrum Cycle", "Color Cycle", "Cycle"]
            }
            _ => return None,
        };
        names.iter().find_map(|n| self.modes.iter().position(|m| m.is(&[n])))
    }

    fn ability(&self) -> Ability {
        let Some(m) = self.per_led().or(self.single()).map(|i| &self.modes[i]) else {
            return Ability::None;
        };
        if m.has(SAVES_ALWAYS) {
            Ability::Slow
        } else if m.has(HAS_PER_LED) {
            Ability::PerLed
        } else {
            Ability::Single
        }
    }

    fn part(&self, key: String) -> Part {
        let mut zones = vec![];
        let mut pos = vec![];
        for (i, z) in self.zones.iter().enumerate() {
            zones.push(PartZone {
                name: z.name.clone(),
                start: pos.len(),
                count: z.lit,
                leds: z.count,
                min: z.min,
                max: z.max,
            });
            match &z.columns {
                Some(c) => pos.extend(c),
                // Zonas de um LED só se espalham pela ordem delas.
                None if z.lit == 1 => pos.push(i as f32 / (self.zones.len() - 1).max(1) as f32),
                None => pos.extend((0..z.lit).map(|x| x as f32 / (z.lit - 1).max(1) as f32)),
            }
        }
        pos.resize(self.colors.len(), 0.0);
        let mut info = vec![];
        for (k, v) in [
            ("Descrição", &self.description),
            ("Versão", &self.version),
            ("Série", &self.serial),
            ("Endereço", &self.location),
        ] {
            if !v.is_empty() {
                info.push((k, v.clone()));
            }
        }
        info.push(("Modos", self.modes.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join(", ")));
        Part {
            key,
            source: Source::Openrgb,
            name: self.name.clone(),
            vendor: self.vendor.clone(),
            kind: kind(self.kind),
            zones,
            pos,
            ability: self.ability(),
            native: [Effect::Breathing, Effect::Rainbow].into_iter().filter(|e| self.native(*e).is_some()).collect(),
            info,
        }
    }
}

/// Ordem publicada no `RGBController.h`.
fn kind(k: u32) -> &'static str {
    const KINDS: [&str; 21] = [
        "motherboard",
        "ram",
        "gpu",
        "cooler",
        "strip",
        "keyboard",
        "mouse",
        "mousemat",
        "headset",
        "stand",
        "gamepad",
        "light",
        "speaker",
        "virtual",
        "storage",
        "case",
        "microphone",
        "accessory",
        "keypad",
        "laptop",
        "monitor",
    ];
    KINDS.get(k as usize).copied().unwrap_or("other")
}

struct Client {
    s: TcpStream,
    version: u32,
    list_changed: bool,
}

fn broken(e: std::io::Error) -> ApiError {
    ApiError::new(match e.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => "O OpenRGB não respondeu a tempo.".to_string(),
        ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted => {
            "O OpenRGB fechou a conexão.".to_string()
        }
        _ => format!("A conexão com o OpenRGB falhou: {e}"),
    })
}

impl Client {
    fn connect(port: u16) -> Res<Self> {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let s = TcpStream::connect_timeout(&addr, Duration::from_millis(800)).map_err(broken)?;
        let _ = s.set_nodelay(true);
        s.set_write_timeout(Some(WAIT)).map_err(broken)?;
        let mut c = Self { s, version: 0, list_changed: false };
        c.send(0, id::PROTOCOL, &VERSION.to_le_bytes())?;
        // A versão 0 não conhece a pergunta acima e fica em silêncio. O OpenRGB atende em ordem, então a resposta da
        // contagem encerra a dúvida: um prazo confundiria um PC ocupado com um OpenRGB antigo.
        c.send(0, id::COUNT, &[])?;
        c.receive(id::COUNT, WAIT)?;
        c.send(0, id::CLIENT_NAME, b"alkaline\0")?;
        Ok(c)
    }

    fn send(&mut self, dev: u32, id: u32, data: &[u8]) -> Res<()> {
        let mut p = Vec::with_capacity(16 + data.len());
        p.extend(MAGIC);
        put(&mut p, dev);
        put(&mut p, id);
        put(&mut p, data.len() as u32);
        p.extend(data);
        self.s.write_all(&p).map_err(broken)
    }

    fn packet(&mut self) -> Res<(u32, Vec<u8>)> {
        let mut h = [0u8; 16];
        self.s.read_exact(&mut h).map_err(broken)?;
        let n = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
        let size = n(12) as usize;
        if &h[..4] != MAGIC || size > MAX_PACKET {
            return Err(ApiError::new("O programa nesta porta não fala o protocolo do OpenRGB."));
        }
        let mut data = vec![0; size];
        self.s.read_exact(&mut data).map_err(broken)?;
        match n(8) {
            id::LIST_UPDATED => self.list_changed = true,
            id::PROTOCOL => self.version = Reader { b: &data, at: 0 }.u32().unwrap_or(0).min(VERSION),
            _ => {}
        }
        Ok((n(8), data))
    }

    /// Espera a resposta pedida. Avisos que chegarem antes são anotados.
    fn receive(&mut self, want: u32, wait: Duration) -> Res<Vec<u8>> {
        self.s.set_read_timeout(Some(wait)).map_err(broken)?;
        for _ in 0..200 {
            let (id, data) = self.packet()?;
            if id == want {
                return Ok(data);
            }
        }
        Err(ApiError::new("O OpenRGB não respondeu ao pedido."))
    }

    fn controllers(&mut self) -> Res<Vec<Controller>> {
        self.list_changed = false;
        self.send(0, id::COUNT, &[])?;
        let b = self.receive(id::COUNT, WAIT)?;
        let n = Reader { b: &b, at: 0 }.u32().unwrap_or(0).min(256);
        let ask = self.version.to_le_bytes();
        let mut out = vec![];
        for i in 0..n {
            self.send(i, id::DATA, if self.version == 0 { &[] } else { &ask })?;
            let b = self.receive(id::DATA, WAIT)?;
            out.push(Controller::read(&b, self.version).ok_or_else(|| {
                ApiError::new(format!("O OpenRGB descreveu o componente {i} de um jeito que o alkaline não entende."))
            })?);
        }
        Ok(out)
    }

    fn set_mode(&mut self, dev: usize, index: usize, m: &Mode) -> Res<()> {
        let mut b = vec![0; 4];
        put(&mut b, index as u32);
        m.write(self.version, &mut b);
        self.send(dev as u32, id::UPDATE_MODE, &sized(b))
    }

    fn set_leds(&mut self, dev: usize, colors: impl ExactSizeIterator<Item = u32>) -> Res<()> {
        let mut b = vec![0; 4];
        put_colors(&mut b, colors);
        self.send(dev as u32, id::UPDATE_LEDS, &sized(b))
    }

    /// Lê avisos já recebidos, sem esperar. `true` = a lista de componentes mudou.
    fn poll(&mut self) -> Res<bool> {
        loop {
            self.s.set_nonblocking(true).map_err(broken)?;
            let r = self.s.peek(&mut [0u8; 1]);
            self.s.set_nonblocking(false).map_err(broken)?;
            match r {
                Ok(0) => return Err(ApiError::new("O OpenRGB fechou a conexão.")),
                Ok(_) => {
                    self.s.set_read_timeout(Some(WAIT)).map_err(broken)?;
                    self.packet()?;
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(self.list_changed),
                Err(e) => return Err(broken(e)),
            }
        }
    }
}

/// Como o componente estava antes do alkaline. Fica em disco até o controle ser devolvido.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Original {
    mode: usize,
    data: Mode,
    colors: Vec<u32>,
    /// LEDs de cada zona na época: a pessoa pode ajustar o tamanho de um conector depois.
    zones: Vec<usize>,
}

impl Original {
    /// As cores de antes, encaixadas no tamanho atual de cada zona. LEDs novos ficam apagados.
    fn colors_for(&self, zones: &[Zone], total: usize) -> Vec<u32> {
        let mut out = Vec::with_capacity(total);
        let mut old = self.colors.as_slice();
        for (i, z) in zones.iter().enumerate() {
            let had = self.zones.get(i).copied().unwrap_or(0).min(old.len());
            let (mine, rest) = old.split_at(had);
            out.extend((0..z.lit).map(|x| mine.get(x).copied().unwrap_or(0)));
            old = rest;
        }
        out.resize(total, 0);
        out
    }
}

type Originals = BTreeMap<String, Original>;

/// O que foi enviado por último, para não repetir a troca de modo a cada quadro.
#[derive(Clone, Copy, PartialEq)]
enum Now {
    Untouched,
    PerLed,
    Single,
    Native,
}

pub struct OpenRgb {
    client: Client,
    controllers: Vec<Controller>,
    parts: Vec<Part>,
    now: Vec<Now>,
    originals: Originals,
    file: PathBuf,
}

impl OpenRgb {
    pub fn open(port: u16, file: PathBuf) -> Res<Self> {
        let client = Client::connect(port)?;
        log::add(Source::Openrgb, format!("Conectado na porta {port}, protocolo {}.", client.version));
        let originals = read_json(&file).unwrap_or_default();
        let mut s = Self { client, controllers: vec![], parts: vec![], now: vec![], originals, file };
        s.refresh()?;
        Ok(s)
    }

    pub fn version(&self) -> u32 {
        self.client.version
    }

    /// Número de LEDs de uma zona ajustável, como os conectores ARGB da placa-mãe.
    pub fn resize(&mut self, part: usize, zone: usize, leds: u32) -> Res<()> {
        let z = self.controllers.get(part).and_then(|c| c.zones.get(zone));
        let z = z.ok_or_else(|| ApiError::invalid("Esta zona não existe mais."))?;
        if z.min == z.max || !(z.min..=z.max).contains(&leds) {
            return Err(ApiError::invalid(format!("Esta zona aceita de {} a {} LEDs.", z.min, z.max)));
        }
        log::add(Source::Openrgb, format!("RESIZEZONE {}: zona \"{}\" com {leds} LEDs", self.parts[part].name, z.name));
        let mut b = vec![];
        put(&mut b, zone as u32);
        put(&mut b, leds);
        self.client.send(part as u32, id::RESIZE_ZONE, &b)?;
        self.refresh()
    }

    fn refresh(&mut self) -> Res<()> {
        self.controllers = self.client.controllers()?;
        self.parts = vec![];
        for c in &self.controllers {
            let place = if c.serial.is_empty() { &c.location } else { &c.serial };
            let base = format!("openrgb:{}:{place}", c.name);
            let same = self.parts.iter().filter(|p| p.key == base || p.key.starts_with(&format!("{base}#"))).count();
            let key = if same == 0 { base } else { format!("{base}#{}", same + 1) };
            log::add(
                Source::Openrgb,
                format!(
                    "Componente {}: {}, {} LEDs, {} modos",
                    self.parts.len(),
                    c.name,
                    c.colors.len(),
                    c.modes.len()
                ),
            );
            self.parts.push(c.part(key));
        }
        self.now = vec![Now::Untouched; self.parts.len()];
        Ok(())
    }

    /// Guarda o estado original em disco antes da primeira alteração.
    fn remember(&mut self, part: usize) -> Res<()> {
        let key = &self.parts[part].key;
        let c = &self.controllers[part];
        if self.originals.contains_key(key) {
            return Ok(());
        }
        let Some(data) = c.modes.get(c.active).cloned() else { return Ok(()) };
        let zones = c.zones.iter().map(|z| z.lit).collect();
        self.originals.insert(key.clone(), Original { mode: c.active, data, colors: c.colors.clone(), zones });
        self.save()
    }

    fn save(&self) -> Res<()> {
        let r = if self.originals.is_empty() {
            match std::fs::remove_file(&self.file) {
                Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        } else {
            write_json(&self.file, &self.originals)
        };
        r.map_err(|e| ApiError::from(e).context("O estado original das luzes não foi salvo"))
    }
}

impl Link for OpenRgb {
    fn source(&self) -> Source {
        Source::Openrgb
    }
    fn parts(&self) -> &[Part] {
        &self.parts
    }

    fn paint(&mut self, part: usize, colors: &[Rgb]) -> Res<()> {
        self.remember(part)?;
        let c = &self.controllers[part];
        if let Some(i) = c.per_led() {
            if self.now[part] != Now::PerLed {
                let mut m = c.modes[i].clone();
                m.color_mode = COLOR_PER_LED;
                if m.has(HAS_BRIGHTNESS) {
                    // O brilho escolhido já está nas cores.
                    m.brightness = m.brightness_range.1;
                }
                log::add(Source::Openrgb, format!("UPDATEMODE {}: \"{}\"", self.parts[part].name, m.name));
                self.client.set_mode(part, i, &m)?;
                self.now[part] = Now::PerLed;
            }
            return self.client.set_leds(part, colors.iter().map(|c| c.bgr()));
        }
        let i = c.single().ok_or_else(|| ApiError::unsupported("Este componente não aceita cor pelo OpenRGB."))?;
        let look = Look { color: Rgb::average(colors).unwrap_or_default(), brightness: 100, ..Default::default() };
        let m = c.modes[i].dressed(&look);
        self.client.set_mode(part, i, &m)?;
        self.now[part] = Now::Single;
        Ok(())
    }

    fn native(&mut self, part: usize, look: &Look) -> Res<bool> {
        let Some(i) = self.controllers[part].native(look.effect) else { return Ok(false) };
        self.remember(part)?;
        let m = self.controllers[part].modes[i].dressed(look);
        log::add(Source::Openrgb, format!("UPDATEMODE {}: \"{}\" do componente", self.parts[part].name, m.name));
        self.client.set_mode(part, i, &m)?;
        if m.color_mode == COLOR_PER_LED {
            let n = self.controllers[part].colors.len();
            self.client.set_leds(part, vec![look.color.bgr(); n].into_iter())?;
        }
        self.now[part] = Now::Native;
        Ok(true)
    }

    fn release(&mut self, part: usize) -> Res<()> {
        let key = self.parts[part].key.clone();
        let Some(o) = self.originals.get(&key).cloned() else { return Ok(()) };
        // Uma atualização do OpenRGB pode ter mudado a ordem dos modos.
        let c = &self.controllers[part];
        let i = match c.modes.get(o.mode) {
            Some(m) if m.name == o.data.name => Some(o.mode),
            _ => c.modes.iter().position(|m| m.name == o.data.name),
        };
        if let Some(i) = i {
            log::add(Source::Openrgb, format!("UPDATEMODE {}: de volta a \"{}\"", self.parts[part].name, o.data.name));
            self.client.set_mode(part, i, &o.data)?;
            if o.data.color_mode == COLOR_PER_LED {
                self.client.set_leds(part, o.colors_for(&c.zones, c.colors.len()).into_iter())?;
            }
        }
        self.now[part] = Now::Untouched;
        self.originals.remove(&key);
        self.save()
    }

    fn idle(&mut self) -> Res<bool> {
        if !self.client.poll()? {
            return Ok(false);
        }
        log::add(Source::Openrgb, "DEVICE_LIST_UPDATED: a lista de componentes mudou.");
        self.refresh()?;
        Ok(true)
    }
}
