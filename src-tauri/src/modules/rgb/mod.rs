//! Iluminação RGB pelos programas que já falam com o hardware: OpenRGB, Corsair iCUE e Razer Chroma.
//!
//! O alkaline não escreve direto nos LEDs. Antes da primeira mudança guarda o estado de cada componente em disco, e
//! devolver o controle volta a ele e solta a conexão.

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

/// O que o componente aceita.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ability {
    /// Uma cor por LED, sem gastar a memória dele.
    PerLed,
    /// Uma cor para o componente inteiro.
    Single,
    /// Cada mudança é gravada na memória do componente: sem animações do alkaline.
    Slow,
    /// Só aparece na lista.
    None,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PartZone {
    pub name: String,
    #[serde(skip)]
    pub start: usize,
    /// Quantos LEDs recebem cor própria.
    #[serde(skip)]
    pub count: usize,
    pub leds: u32,
    /// Faixa de LEDs que a zona aceita. Iguais = tamanho fixo.
    pub min: u32,
    pub max: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct Part {
    pub key: String,
    pub source: Source,
    pub name: String,
    pub vendor: String,
    pub kind: &'static str,
    pub zones: Vec<PartZone>,
    /// Posição horizontal de cada LED, de 0 a 1.
    #[serde(skip)]
    pub pos: Vec<f32>,
    pub ability: Ability,
    /// Efeitos que o próprio componente sabe fazer.
    pub native: Vec<Effect>,
    /// Dados técnicos para o console.
    pub info: Vec<(&'static str, String)>,
}

/// Programa de iluminação conectado.
pub trait Link: Send {
    fn source(&self) -> Source;
    fn parts(&self) -> &[Part];
    /// Envia a cor de cada LED. Erro `unsupported` vale só para o componente; os outros derrubam a conexão.
    fn paint(&mut self, part: usize, colors: &[Rgb]) -> Res<()>;
    /// Usa o efeito gravado no componente. `false` = ele não tem esse efeito.
    fn native(&mut self, part: usize, look: &Look) -> Res<bool>;
    /// Devolve um componente ao estado em que estava.
    fn release(&mut self, part: usize) -> Res<()>;
    /// Mantém a conexão viva e lê avisos. `true` = a lista de componentes mudou.
    fn idle(&mut self) -> Res<bool>;
    /// Intervalo mínimo entre dois quadros.
    fn pace(&self) -> Duration {
        Duration::from_millis(40)
    }
    /// Devolve tudo antes de fechar a conexão.
    fn close(&mut self) {
        for i in 0..self.parts().len() {
            if let Err(e) = self.release(i) {
                log::add(self.source(), e.message);
            }
        }
    }
}

/// Efeito de um componente e das zonas que têm um efeito próprio.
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

/// O que valia antes de um perfil de jogo trocar as luzes.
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

/// Lê e altera os dados. Só grava em disco quando algo mudou.
fn with<R>(ctx: &Ctx, f: impl FnOnce(&mut Store) -> R) -> Res<R> {
    let path = ctx.paths.file(FILE);
    let mut g = STORE.lock();
    if g.as_ref().is_none_or(|(p, _)| *p != path) {
        *g = Some((path.clone(), read_json(&path).unwrap_or_default()));
    }
    let s = &mut g.as_mut().expect("preenchido acima").1;
    let before = s.clone();
    let r = f(s);
    if *s != before {
        write_json(&path, s).map_err(|e| ApiError::from(e).context("As luzes não foram salvas"))?;
    }
    Ok(r)
}

/// Aplica ao motor o que está guardado.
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

/// Ao sair, as luzes voltam ao programa original.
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
    /// Situação do programa neste PC.
    program: Program,
    /// O servidor dele está respondendo.
    serving: bool,
    state: LinkState,
    version: Option<String>,
    error: Option<String>,
}

#[derive(Serialize)]
struct Component {
    #[serde(flatten)]
    part: Part,
    choice: Option<Choice>,
    /// Cor enviada por último.
    now: Option<Rgb>,
    error: Option<String>,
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
    /// É exatamente o que está valendo.
    current: bool,
}

/// Leituras que os efeitos de temperatura usam.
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
    /// Um perfil de jogo escolheu as luzes; ao fechar o jogo voltam as de antes.
    held: bool,
    fps: u32,
}

/// Caminhos de instalação conhecidos de cada programa.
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

/// Onde está o OpenRGB: o que já está aberto, o escolhido pela pessoa ou o instalado.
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
    // iCUE e Chroma conectados não são concorrentes: é por eles que as cores passam.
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

/// Desligar devolve o controle ao programa original de cada componente.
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
    /// Ausente = todos os componentes conectados.
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    zone: Option<usize>,
    /// Ausente = devolver o componente (ou voltar a zona ao efeito dele).
    #[serde(default)]
    look: Option<Look>,
}

/// O componente aceita este efeito sem gastar a própria memória?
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
                    return Err(ApiError::unsupported(
                        "Este componente grava cada cor na própria memória. Animações o gastariam; use uma cor fixa.",
                    ));
                }
                if a.zone.is_some_and(|z| z >= p.zones.len() || p.ability != Ability::PerLed) {
                    return Err(ApiError::invalid("Esta zona não aceita uma cor separada."));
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
        return Err(ApiError::invalid("Use uma porta de 1024 a 65535."));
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

/// Abre o programa de iluminação. O OpenRGB já abre com o servidor ligado e minimizado.
pub fn open(ctx: &Arc<Ctx>, a: SourceArgs) -> Res<()> {
    let procs = processes();
    let missing = || ApiError::new("O programa não foi encontrado neste PC.");
    if a.source != Source::Openrgb {
        return shell_run(&installed(a.source).ok_or_else(missing)?.to_string_lossy(), "");
    }
    let (port, chosen) = with(ctx, |s| (s.port, s.openrgb.clone()))?;
    let exe = openrgb_exe(&chosen, &procs).ok_or_else(missing)?;
    if running(Source::Openrgb, &procs).is_some() && !ip::is_listening(port) {
        return Err(ApiError::new(
            "O OpenRGB já está aberto sem o servidor. Nele, abra a aba SDK Server e clique em Start Server.",
        ));
    }
    let port = if port == PORT { String::new() } else { format!(" --server-port {port}") };
    shell_run(&exe.to_string_lossy(), &format!("--server --startminimized{port}"))
}

/// Para quem usa o OpenRGB sem instalar.
pub fn choose(ctx: &Arc<Ctx>, _: ()) -> Res<Option<Status>> {
    let Some(p) = pick(Pick::Open { label: "OpenRGB".into(), pattern: "OpenRGB*.exe".into() })? else {
        return Ok(None);
    };
    if !is_openrgb(&p) {
        return Err(ApiError::invalid("Escolha o arquivo OpenRGB.exe."));
    }
    with(ctx, |s| s.openrgb = p.to_string_lossy().into_owned())?;
    status(ctx, ()).map(Some)
}

fn is_openrgb(p: &Path) -> bool {
    let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    name.starts_with("openrgb") && name.ends_with(".exe")
}

/// Procura programas e componentes agora, sem esperar a próxima tentativa.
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

/// Quantos LEDs há em um conector ARGB. O OpenRGB guarda esse número.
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
        return Err(ApiError::invalid("Dê um nome de até 40 letras."));
    }
    with(ctx, |s| {
        if s.looks.is_empty() {
            return Err(ApiError::invalid("Escolha o efeito de pelo menos um componente antes de salvar."));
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
    .ok_or_else(|| ApiError::invalid("Esta predefinição não existe mais."))?;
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

/// Predefinições que um perfil de jogo pode escolher.
pub fn preset_names(ctx: &Ctx) -> Vec<PresetName> {
    with(ctx, |s| s.presets.iter().map(|p| PresetName { id: p.id, name: p.name.clone() }).collect()).unwrap_or_default()
}

/// Troca as luzes durante um jogo e guarda o que valia antes. Devolve o nome da predefinição e quantos componentes
/// dela estão conectados agora.
pub fn hold(ctx: &Arc<Ctx>, id: u64) -> Res<(String, usize)> {
    let preset = with(ctx, |s| {
        let p = s.presets.iter().find(|p| p.id == id)?.clone();
        // Se outro perfil não chegou a devolver, vale o estado mais antigo.
        if s.kept.is_none() {
            s.kept = Some(Kept { on: s.on, looks: s.looks.clone() });
        }
        s.looks = p.looks.clone();
        s.on = true;
        Some(p)
    })?
    .ok_or_else(|| ApiError::invalid("a predefinição escolhida não existe mais"))?;
    sync(ctx)?;
    engine::settle();
    let reached = engine::shared().parts.iter().filter(|p| preset.looks.contains_key(&p.key)).count();
    Ok((preset.name, reached))
}

/// Volta ao que valia antes de [`hold`]. Devolve `false` quando não havia nada a devolver.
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
