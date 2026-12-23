//! RGB lighting through the programs that already talk to the hardware: OpenRGB, Corsair iCUE and Razer Chroma.
//!
//! alkaline doesn't write straight to the LEDs. Before the first change it stores the state of each component on disk,
//! and giving control back returns to that state and releases the connection.

mod chroma;
mod color;
mod effect;
mod engine;
mod icue;
mod log;
mod openrgb;
mod rivals;

use crate::core::cmdline::expand;
use crate::core::dialogs::{pick, Pick};
use crate::core::paths::{read_json, write_json};
use crate::core::win::{process_path, processes, shell_run, ProcEntry};
use crate::core::{ip, ApiError, Ctx, Res};
use crate::i18n::{msg, Key, Text};
use color::Rgb;
use effect::{Effect, Look};
use engine::{LinkState, Plan};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const FILE: &str = "rgb.json";
const PORT: u16 = 6742;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Openrgb,
    Icue,
    Chroma,
}

impl Source {
    fn id(self) -> &'static str {
        match self {
            Self::Openrgb => "openrgb",
            Self::Icue => "icue",
            Self::Chroma => "chroma",
        }
    }
}

/// What the component accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ability {
    /// One color per LED, without wearing out its memory.
    PerLed,
    /// One color for the whole component.
    Single,
    /// Each change is written to the component's memory: no animations from alkaline.
    Slow,
    /// It only shows in the list.
    None,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PartZone {
    pub name: String,
    #[serde(skip)]
    pub start: usize,
    /// How many LEDs get their own color.
    #[serde(skip)]
    pub count: usize,
    pub leds: u32,
    /// Range of LEDs that the zone accepts. Equal = fixed size.
    pub min: u32,
    pub max: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct Part {
    pub key: String,
    pub source: Source,
    pub name: Text,
    pub vendor: String,
    pub kind: &'static str,
    pub zones: Vec<PartZone>,
    /// Horizontal position of each LED, from 0 to 1.
    #[serde(skip)]
    pub pos: Vec<f32>,
    pub ability: Ability,
    /// Effects that the component itself knows how to do.
    pub native: Vec<Effect>,
    /// Technical data for the console.
    pub info: Vec<(Key, String)>,
}

/// A connected lighting program.
pub trait Link: Send {
    fn source(&self) -> Source;
    fn parts(&self) -> &[Part];
    /// Sends the color of each LED. An `unsupported` error is only about the component; the others drop the connection.
    fn paint(&mut self, part: usize, colors: &[Rgb]) -> Res<()>;
    /// Uses the effect stored in the component. `false` = it doesn't have that effect.
    fn native(&mut self, part: usize, look: &Look) -> Res<bool>;
    /// Returns a component to the state it was in.
    fn release(&mut self, part: usize) -> Res<()>;
    /// Keeps the connection alive and reads notices. `true` = the list of components changed.
    fn idle(&mut self) -> Res<bool>;
    /// Minimum interval between two frames.
    fn pace(&self) -> Duration {
        Duration::from_millis(40)
    }
    /// Gives everything back before closing the connection.
    fn close(&mut self) {
        for i in 0..self.parts().len() {
            if let Err(e) = self.release(i) {
                log::add(self.source(), e.message);
            }
        }
    }
}

/// Effect of a component and of the zones that have an effect of their own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    look: Look,
    zones: BTreeMap<usize, Look>,
}

impl Choice {
    fn looks(&self) -> impl Iterator<Item = &Look> {
        self.zones.values().chain(std::iter::once(&self.look))
    }
    fn period(&self) -> Option<Duration> {
        self.looks().filter_map(Look::period).min()
    }
}

type Looks = BTreeMap<String, Choice>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Preset {
    id: u64,
    name: String,
    looks: Looks,
}

/// What was in effect before a game profile changed the lights.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    on: bool,
    looks: Looks,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Store {
    on: bool,
    restore_on_start: bool,
    hardware: bool,
    port: u16,
    openrgb: String,
    looks: Looks,
    presets: Vec<Preset>,
    kept: Option<Kept>,
}

impl Default for Store {
    fn default() -> Self {
        Self {
            on: false,
            restore_on_start: true,
            hardware: false,
            port: PORT,
            openrgb: String::new(),
            looks: Looks::new(),
            presets: vec![],
            kept: None,
        }
    }
}

impl Store {
    fn plan(&self) -> Plan {
        Plan { port: self.port, hardware: self.hardware, looks: self.looks.clone() }
    }
}

static STORE: Mutex<Option<(PathBuf, Store)>> = Mutex::new(None);

/// Reads and changes the data. Only writes to disk when something changed.
fn with<R>(ctx: &Ctx, f: impl FnOnce(&mut Store) -> R) -> Res<R> {
    let path = ctx.paths.file(FILE);
    let mut g = STORE.lock();
    if g.as_ref().is_none_or(|(p, _)| *p != path) {
        *g = Some((path.clone(), read_json(&path).unwrap_or_default()));
    }
    let s = &mut g.as_mut().expect("filled in above").1;
    let before = s.clone();
    let r = f(s);
    if *s != before {
        write_json(&path, s).map_err(|e| ApiError::from(e).context(msg::rgb_not_saved()))?;
    }
    Ok(r)
}

/// Applies what is stored to the engine.
fn sync(ctx: &Arc<Ctx>) -> Res<()> {
    let (on, plan) = with(ctx, |s| (s.on, s.plan()))?;
    if on {
        engine::start(ctx, plan)
    } else {
        engine::stop();
        Ok(())
    }
}

pub fn start(ctx: &Arc<Ctx>) {
    let on = with(ctx, |s| {
        s.on &= s.restore_on_start;
        s.on
    });
    if on.unwrap_or(false) {
        let _ = sync(ctx);
    }
}

/// On exit, the lights go back to the original program.
pub fn stop() {
    engine::stop();
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Program {
    Open,
    Installed,
    Missing,
}

#[derive(Serialize)]
struct SourceInfo {
    id: Source,
    /// State of the program on this PC.
    program: Program,
    /// Its server is responding.
    serving: bool,
    state: LinkState,
    version: Option<Text>,
    error: Option<Text>,
}

#[derive(Serialize)]
struct Component {
    #[serde(flatten)]
    part: Part,
    choice: Option<Choice>,
    /// Last color sent.
    now: Option<Rgb>,
    error: Option<Text>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PresetName {
    id: u64,
    name: String,
}

#[derive(Serialize)]
pub struct PresetInfo {
    id: u64,
    name: String,
    components: usize,
    /// It's exactly what is in effect.
    current: bool,
}

/// Readings that the temperature effects use.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Readings {
    cpu_temp: bool,
    gpu_temp: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    on: bool,
    restore_on_start: bool,
    hardware: bool,
    port: u16,
    sources: Vec<SourceInfo>,
    rivals: Vec<rivals::Rival>,
    components: Vec<Component>,
    presets: Vec<PresetInfo>,
    readings: Readings,
    /// A game profile chose the lights; when the game closes, the previous ones come back.
    held: bool,
    fps: u32,
}

/// Known install paths of each program.
fn installed(source: Source) -> Option<PathBuf> {
    let paths: &[&str] = match source {
        Source::Openrgb => &[r"%ProgramFiles%\OpenRGB\OpenRGB.exe", r"%LOCALAPPDATA%\Programs\OpenRGB\OpenRGB.exe"],
        Source::Icue => &[
            r"%ProgramFiles%\Corsair\Corsair iCUE5 Software\iCUE.exe",
            r"%ProgramFiles%\Corsair\CORSAIR iCUE 4 Software\iCUE.exe",
            r"%ProgramFiles(x86)%\Corsair\CORSAIR iCUE Software\iCUE.exe",
        ],
        Source::Chroma => &[
            r"%ProgramFiles%\Razer\RazerAppEngine\RazerAppEngine.exe",
            r"%ProgramFiles(x86)%\Razer\Synapse3\WPFUI\Framework\Razer Synapse 3 Host\Razer Synapse 3.exe",
            r"%ProgramFiles(x86)%\Razer Chroma SDK\bin\RzSDKServer.exe",
            r"%ProgramFiles%\Razer Chroma SDK\bin\RzSDKServer.exe",
        ],
    };
    paths.iter().map(|p| PathBuf::from(expand(p))).find(|p| p.is_file())
}

fn running(source: Source, procs: &[ProcEntry]) -> Option<&ProcEntry> {
    let names: &[&str] = match source {
        Source::Openrgb => &["OpenRGB.exe"],
        Source::Icue => &["iCUE.exe"],
        Source::Chroma => &["RazerAppEngine.exe", "Razer Synapse 3.exe", "RzSDKServer.exe"],
    };
    procs.iter().find(|p| names.iter().any(|n| p.name.eq_ignore_ascii_case(n)))
}

/// Where OpenRGB is: the one already open, the one chosen by the person or the installed one.
fn openrgb_exe(chosen: &str, procs: &[ProcEntry]) -> Option<PathBuf> {
    running(Source::Openrgb, procs)
        .and_then(|p| process_path(p.pid))
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(chosen)).filter(|p| p.is_file()))
        .or_else(|| installed(Source::Openrgb))
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let s = with(ctx, |s| s.clone())?;
    let mut live = engine::shared();
    let procs = processes();
    let sources = [Source::Openrgb, Source::Icue, Source::Chroma].map(|id| {
        let link = live.links.remove(&id).unwrap_or_default();
        let found = match id {
            Source::Openrgb => openrgb_exe(&s.openrgb, &procs).is_some(),
            _ => installed(id).is_some(),
        };
        SourceInfo {
            id,
            program: match (running(id, &procs), found) {
                (Some(_), _) => Program::Open,
                (None, true) => Program::Installed,
                _ => Program::Missing,
            },
            serving: match id {
                Source::Openrgb => ip::is_listening(s.port),
                Source::Chroma => chroma::is_up(),
                Source::Icue => running(id, &procs).is_some(),
            },
            state: link.state,
            version: link.version,
            error: link.error,
        }
    });
    // A connected iCUE or Chroma isn't a competitor: the colors go through it.
    let connected = |id: Source| sources.iter().any(|x| x.id == id && x.state == LinkState::Connected);
    let rivals = rivals::open_now(&procs)
        .into_iter()
        .filter(|r| match r.source() {
            Some(id) => !connected(id),
            None => true,
        })
        .collect();
    let components = live.parts.into_iter().map(|part| Component {
        choice: s.looks.get(&part.key).cloned(),
        now: live.now.get(&part.key).copied(),
        error: live.errors.get(&part.key).cloned(),
        part,
    });
    let latest = ctx.hub.latest();
    Ok(Status {
        on: s.on,
        restore_on_start: s.restore_on_start,
        hardware: s.hardware,
        port: s.port,
        rivals,
        components: components.collect(),
        presets: s
            .presets
            .iter()
            .map(|p| PresetInfo {
                id: p.id,
                name: p.name.clone(),
                components: p.looks.len(),
                current: s.on && p.looks == s.looks,
            })
            .collect(),
        readings: Readings {
            cpu_temp: latest.cpu.temp.is_available(),
            gpu_temp: latest.gpu().is_some_and(|g| g.temp.is_available()),
        },
        sources: sources.into(),
        held: s.kept.is_some(),
        fps: live.fps,
    })
}

#[derive(Deserialize)]
pub struct EnableArgs {
    on: bool,
}

/// Turning off gives control back to the original program of each component.
pub fn enable(ctx: &Arc<Ctx>, a: EnableArgs) -> Res<Status> {
    with(ctx, |s| {
        s.on = a.on;
        if !a.on {
            s.kept = None;
        }
    })?;
    sync(ctx)?;
    engine::settle();
    status(ctx, ())
}

#[derive(Deserialize)]
pub struct SetArgs {
    /// Missing = every connected component.
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    zone: Option<usize>,
    /// Missing = give the component back (or return the zone to the component's effect).
    #[serde(default)]
    look: Option<Look>,
}

/// Does the component accept this effect without wearing out its own memory?
fn accepts(p: &Part, look: &Look) -> bool {
    match p.ability {
        Ability::PerLed | Ability::Single => true,
        Ability::Slow => !look.animated() || p.native.contains(&look.effect),
        Ability::None => p.native.contains(&look.effect),
    }
}

pub fn set(ctx: &Arc<Ctx>, a: SetArgs) -> Res<Status> {
    let parts = engine::shared().parts;
    let look = a.look.map(Look::sane);
    match (&a.key, look) {
        (None, Some(look)) => {
            with(ctx, |s| {
                for p in parts.iter().filter(|p| accepts(p, &look)) {
                    s.looks.insert(p.key.clone(), Choice { look, zones: BTreeMap::new() });
                }
            })?;
        }
        (None, None) => with(ctx, |s| s.looks.clear())?,
        (Some(key), look) => {
            if let (Some(l), Some(p)) = (&look, parts.iter().find(|p| p.key == *key)) {
                if !accepts(p, l) {
                    return Err(ApiError::unsupported(msg::rgb_slow()));
                }
                if a.zone.is_some_and(|z| z >= p.zones.len() || p.ability != Ability::PerLed) {
                    return Err(ApiError::invalid(msg::rgb_zone_color()));
                }
            }
            with(ctx, |s| match (a.zone, look) {
                (None, Some(l)) => s.looks.entry(key.clone()).or_default().look = l,
                (None, None) => drop(s.looks.remove(key)),
                (Some(z), Some(l)) => drop(s.looks.entry(key.clone()).or_default().zones.insert(z, l)),
                (Some(z), None) => {
                    if let Some(c) = s.looks.get_mut(key) {
                        c.zones.remove(&z);
                    }
                }
            })?;
        }
    }
    engine::update(with(ctx, |s| s.plan())?);
    status(ctx, ())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigArgs {
    #[serde(default)]
    port: Option<u16>,
    #[serde(default)]
    restore_on_start: Option<bool>,
    #[serde(default)]
    hardware: Option<bool>,
}

pub fn config(ctx: &Arc<Ctx>, a: ConfigArgs) -> Res<Status> {
    if a.port.is_some_and(|p| p < 1024) {
        return Err(ApiError::invalid(msg::remote_bad_port()));
    }
    let plan = with(ctx, |s| {
        s.port = a.port.unwrap_or(s.port);
        s.restore_on_start = a.restore_on_start.unwrap_or(s.restore_on_start);
        s.hardware = a.hardware.unwrap_or(s.hardware);
        s.plan()
    })?;
    engine::update(plan);
    status(ctx, ())
}

#[derive(Deserialize)]
pub struct SourceArgs {
    source: Source,
}

/// Opens the lighting program. OpenRGB opens with the server already on and minimized.
pub fn open(ctx: &Arc<Ctx>, a: SourceArgs) -> Res<()> {
    let procs = processes();
    let missing = || ApiError::new(msg::rgb_no_program());
    if a.source != Source::Openrgb {
        return shell_run(&installed(a.source).ok_or_else(missing)?.to_string_lossy(), "");
    }
    let (port, chosen) = with(ctx, |s| (s.port, s.openrgb.clone()))?;
    let exe = openrgb_exe(&chosen, &procs).ok_or_else(missing)?;
    if running(Source::Openrgb, &procs).is_some() && !ip::is_listening(port) {
        return Err(ApiError::new(msg::openrgb_no_server()));
    }
    let port = if port == PORT { String::new() } else { format!(" --server-port {port}") };
    shell_run(&exe.to_string_lossy(), &format!("--server --startminimized{port}"))
}

/// For those who use OpenRGB without installing it.
pub fn choose(ctx: &Arc<Ctx>, _: ()) -> Res<Option<Status>> {
    let Some(p) = pick(Pick::Open { label: Text::plain("OpenRGB"), pattern: "OpenRGB*.exe".into() })? else {
        return Ok(None);
    };
    if !is_openrgb(&p) {
        return Err(ApiError::invalid(msg::openrgb_choose()));
    }
    with(ctx, |s| s.openrgb = p.to_string_lossy().into_owned())?;
    status(ctx, ()).map(Some)
}

fn is_openrgb(p: &Path) -> bool {
    let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    name.starts_with("openrgb") && name.ends_with(".exe")
}

/// Looks for programs and components now, without waiting for the next attempt.
pub fn refresh(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    engine::refresh()?;
    status(ctx, ())
}

#[derive(Deserialize)]
pub struct ResizeArgs {
    key: String,
    zone: usize,
    leds: u32,
}

/// How many LEDs there are on an ARGB header. OpenRGB stores this number.
pub fn resize(ctx: &Arc<Ctx>, a: ResizeArgs) -> Res<Status> {
    engine::resize(a.key, a.zone, a.leds)?;
    status(ctx, ())
}

#[derive(Deserialize)]
pub struct NameArgs {
    name: String,
}

pub fn save_preset(ctx: &Arc<Ctx>, a: NameArgs) -> Res<Status> {
    let name = a.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 40 {
        return Err(ApiError::invalid(msg::rgb_preset_name()));
    }
    with(ctx, |s| {
        if s.looks.is_empty() {
            return Err(ApiError::invalid(msg::rgb_preset_empty()));
        }
        let looks = s.looks.clone();
        match s.presets.iter_mut().find(|p| p.name.eq_ignore_ascii_case(&name)) {
            Some(p) => p.looks = looks,
            None => {
                let id = s.presets.iter().map(|p| p.id).max().unwrap_or(0) + 1;
                s.presets.push(Preset { id, name, looks });
            }
        }
        Ok(())
    })??;
    status(ctx, ())
}

#[derive(Deserialize)]
pub struct IdArgs {
    id: u64,
}

pub fn apply_preset(ctx: &Arc<Ctx>, a: IdArgs) -> Res<Status> {
    with(ctx, |s| {
        s.looks = s.presets.iter().find(|p| p.id == a.id)?.looks.clone();
        s.on = true;
        Some(())
    })?
    .ok_or_else(|| ApiError::invalid(msg::rgb_preset_gone()))?;
    sync(ctx)?;
    engine::settle();
    status(ctx, ())
}

pub fn delete_preset(ctx: &Arc<Ctx>, a: IdArgs) -> Res<Status> {
    with(ctx, |s| s.presets.retain(|p| p.id != a.id))?;
    status(ctx, ())
}

pub fn console(_: &Arc<Ctx>, _: ()) -> Res<Vec<log::Line>> {
    Ok(log::all())
}

pub fn clear_console(_: &Arc<Ctx>, _: ()) -> Res<()> {
    log::clear();
    Ok(())
}

/// Presets that a game profile can choose.
pub fn preset_names(ctx: &Ctx) -> Vec<PresetName> {
    with(ctx, |s| s.presets.iter().map(|p| PresetName { id: p.id, name: p.name.clone() }).collect()).unwrap_or_default()
}

/// Changes the lights during a game and stores what was in effect before. Returns the name of the preset and how many
/// of its components are connected now.
pub fn hold(ctx: &Arc<Ctx>, id: u64) -> Res<(String, usize)> {
    let preset = with(ctx, |s| {
        let p = s.presets.iter().find(|p| p.id == id)?.clone();
        // If another profile didn't get to give them back, the oldest state is the one that counts.
        if s.kept.is_none() {
            s.kept = Some(Kept { on: s.on, looks: s.looks.clone() });
        }
        s.looks = p.looks.clone();
        s.on = true;
        Some(p)
    })?
    .ok_or_else(|| ApiError::invalid(msg::profile_preset_gone()))?;
    sync(ctx)?;
    engine::settle();
    let reached = engine::shared().parts.iter().filter(|p| preset.looks.contains_key(&p.key)).count();
    Ok((preset.name, reached))
}

/// Returns to what was in effect before [`hold`]. Returns `false` when there was nothing to give back.
pub fn unhold(ctx: &Arc<Ctx>) -> Res<bool> {
    let had = with(ctx, |s| {
        let k = s.kept.take()?;
        s.on = k.on;
        s.looks = k.looks;
        Some(())
    })?;
    if had.is_some() {
        sync(ctx)?;
    }
    Ok(had.is_some())
}

#[cfg(test)]
mod tests;
