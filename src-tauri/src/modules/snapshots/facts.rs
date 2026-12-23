//! O que um snapshot guarda: fatos com identificador estável, para que dois snapshots possam ser comparados linha a linha.

use crate::core::sys::devices::{self, Device};
use crate::core::sys::display::Mode;
use crate::core::sys::power::{self, PowerMode};
use crate::core::sys::tweaks;
use crate::core::win::local_date;
use crate::core::Ctx;
use crate::modules::{bench, gpu, stress, system};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use windows::Win32::Devices::DeviceAndDriverInstallation::{GUID_DEVCLASS_MEDIA, GUID_DEVCLASS_NET};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Group {
    #[default]
    Hardware,
    Versions,
    Settings,
    Idle,
    Load,
    Scores,
}

/// Sentido da melhora. Consumo e uso não têm: gastar menos pode ser bom ou ruim.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Better {
    Lower,
    Higher,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Fact {
    /// Igual em todo snapshot que mede a mesma coisa do mesmo jeito.
    pub id: String,
    pub group: Group,
    /// Subtítulo dentro do grupo: qual teste e com que opções.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub better: Option<Better>,
}

impl Fact {
    pub fn text(group: Group, id: impl Into<String>, label: impl Into<String>, text: impl Into<String>) -> Self {
        Self { group, id: id.into(), label: label.into(), text: Some(text.into()), ..Default::default() }
    }
    pub fn value(group: Group, id: impl Into<String>, label: impl Into<String>, value: f64, unit: &str) -> Self {
        let value = Some((value * 1000.0).round() / 1000.0);
        Self { group, id: id.into(), label: label.into(), value, unit: Some(unit.into()), ..Default::default() }
    }
    fn better(self, b: Better) -> Self {
        Self { better: Some(b), ..self }
    }
    fn section(self, s: &str) -> Self {
        Self { section: Some(s.into()), ..self }
    }
}

fn gib(bytes: u64) -> String {
    format!("{} GB", (bytes as f64 / (1u64 << 30) as f64).round())
}

/// 0 e 1 Hz significam "padrão do driver" para o Windows.
fn resolution(m: Mode) -> String {
    let hz = if m.hz > 1 { format!(" a {} Hz", m.hz) } else { String::new() };
    format!("{}×{}{hz}", m.width, m.height)
}

fn on_off(v: bool) -> &'static str {
    if v {
        "Ligado"
    } else {
        "Desligado"
    }
}

pub fn hardware(ctx: &Arc<Ctx>) -> Vec<Fact> {
    use Group::*;
    let mut out = vec![];
    let Ok(s) = system::info(ctx, ()) else { return out };
    let sheets = gpu::list(ctx, ()).unwrap_or_default();
    let t = &s.cpu.topology;
    out.push(Fact::text(
        Hardware,
        "cpu",
        "Processador",
        format!("{} ({} núcleos, {} threads)", s.cpu.name, t.cores, t.threads),
    ));
    // As dedicadas vêm primeiro, para que uma troca de placa apareça na mesma linha.
    let mut gpus: Vec<_> = sheets.iter().collect();
    gpus.sort_by_key(|g| g.integrated);
    for (i, g) in gpus.iter().enumerate() {
        let vram = if g.integrated { "integrada".to_string() } else { gib(g.vram_bytes) };
        out.push(Fact::text(Hardware, format!("gpu.{i}"), "Placa de vídeo", format!("{} ({vram})", g.name)));
    }
    let m = &s.memory;
    if m.installed > 0 {
        let sticks = s.smbios.memory.iter().filter(|m| m.size.is_some()).count();
        let kind = m.kind.unwrap_or("");
        out.push(Fact::text(
            Hardware,
            "ram",
            "Memória RAM",
            format!("{} {kind} em {sticks} {}", gib(m.installed), if sticks == 1 { "módulo" } else { "módulos" })
                .replace("  ", " "),
        ));
    }
    let board = system::board_name(&s.smbios);
    if !board.is_empty() {
        out.push(Fact::text(Hardware, "board", "Placa-mãe", board));
    }
    for d in s.disks.iter().filter(|d| !d.removable) {
        out.push(Fact::text(
            Hardware,
            format!("disk.{}", d.index),
            "Disco",
            format!("{} ({} GB)", d.model, d.size / 1_000_000_000),
        ));
    }

    let os = &s.os;
    out.push(Fact::text(
        Versions,
        "windows",
        "Windows",
        format!("{} {} ({})", os.name, os.version.as_deref().unwrap_or(""), os.build).replace("  ", " "),
    ));
    if let Some(v) = &s.smbios.bios_version {
        let br = |d: &String| format!(" ({})", d.split('-').rev().collect::<Vec<_>>().join("/"));
        let date = s.smbios.bios_date.as_ref().map(br).unwrap_or_default();
        out.push(Fact::text(Versions, "bios", "BIOS", format!("{v}{date}")));
    }
    if let Some(v) = &s.cpu.microcode {
        out.push(Fact::text(Versions, "microcode", "Microcódigo da CPU", v.clone()));
    }
    for (i, g) in gpus.iter().enumerate() {
        if let Some(v) = g.driver_public.as_ref().or(g.driver_version.as_ref()) {
            let date = g.driver_date_ms.map(|d| format!(" ({})", local_date(d))).unwrap_or_default();
            out.push(Fact::text(
                Versions,
                format!("gpu.{i}.driver"),
                format!("Driver {}", short_gpu(&g.name)),
                format!("{v}{date}"),
            ));
        }
        if let Some(v) = &g.vbios {
            out.push(Fact::text(Versions, format!("gpu.{i}.vbios"), format!("BIOS {}", short_gpu(&g.name)), v.clone()));
        }
    }
    for class in [GUID_DEVCLASS_NET, GUID_DEVCLASS_MEDIA] {
        let list = devices::instance_ids(None, Some(&class), true);
        out.extend(list.iter().filter_map(|id| devices::describe(id)).filter_map(|d| driver(&d)));
    }

    if let Some(v) = m.configured {
        out.push(Fact::value(Settings, "ram.speed", "Velocidade da RAM", v as f64, "MT/s").better(Better::Higher));
    }
    if let Some(n) = m.channels {
        let name = match n {
            1 => "Canal único".into(),
            2 => "Canal duplo".into(),
            n => format!("{n} canais"),
        };
        out.push(Fact::text(Settings, "ram.channels", "Canais da RAM", name));
    }
    let active = power::active().ok();
    if let Some(p) = power::list().into_iter().find(|p| Some(&p.guid) == active.as_ref()) {
        out.push(Fact::text(Settings, "power.plan", "Plano de energia", p.name));
    }
    if let Some(p) = power::mode() {
        let name = match p {
            PowerMode::Efficiency => "Eficiência",
            PowerMode::Balanced => "Equilibrado",
            PowerMode::Performance => "Desempenho",
        };
        out.push(Fact::text(Settings, "power.mode", "Modo de energia", name));
    }
    if let Some(ac) = power::status().on_ac.filter(|_| power::status().has_battery) {
        out.push(Fact::text(Settings, "power.source", "Alimentação", if ac { "Tomada" } else { "Bateria" }));
    }
    for t in tweaks::ALL.into_iter().filter(|t| *t != tweaks::Tweak::HighPerformance) {
        if let Ok(on) = t.is_on() {
            let id = serde_json::to_value(t).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
            out.push(Fact::text(Settings, format!("tweak.{id}"), t.title(), if on { "Sim" } else { "Não" }));
        }
    }
    for (i, g) in gpus.iter().enumerate().filter(|(_, g)| !g.integrated) {
        if let Some(v) = g.rebar {
            out.push(Fact::text(Settings, format!("gpu.{i}.rebar"), "Resizable BAR", on_off(v)));
        }
        if let Some(l) = &g.limits {
            out.push(Fact::value(Settings, format!("gpu.{i}.limit"), "Limite de energia da GPU", l.current_w, "W"));
        }
    }
    if let Some(v) = os.hvci {
        out.push(Fact::text(Settings, "hvci", "Integridade de memória", on_off(v)));
    }
    for (i, m) in s.monitors.iter().enumerate() {
        let c = m.current;
        out.push(Fact::text(Settings, format!("monitor.{i}"), m.name.clone(), resolution(c)));
    }
    out
}

/// "NVIDIA GeForce RTX 3060 Laptop GPU" → "RTX 3060 Laptop"
fn short_gpu(name: &str) -> String {
    let drop = ["NVIDIA", "GeForce", "AMD", "Radeon(TM)", "Intel(R)", "Graphics", "GPU", "(TM)"];
    let v: Vec<&str> = name.split_whitespace().filter(|w| !drop.contains(w)).collect();
    if v.is_empty() {
        name.into()
    } else {
        v.join(" ")
    }
}

/// Só dispositivos de fabricante: os genéricos do Windows mudam junto com o próprio Windows.
fn driver(d: &Device) -> Option<Fact> {
    let bus = d.instance_id.split('\\').next()?;
    if !["PCI", "HDAUDIO", "INTELAUDIO", "USB"].contains(&bus) || d.manufacturer.as_deref() == Some("Microsoft") {
        return None;
    }
    // VEN/DEV identificam o modelo; o resto muda quando o dispositivo troca de slot.
    let model: String = d.instance_id.split('\\').nth(1)?.split('&').take(4).collect::<Vec<_>>().join("&");
    Some(Fact::text(
        Group::Versions,
        format!("driver.{bus}.{model}"),
        format!("Driver {}", d.name),
        d.driver_version.clone()?,
    ))
}

/// Médias do PC parado.
#[derive(Clone, Debug, Default)]
pub struct Idle {
    seconds: u32,
    samples: Vec<[Option<f64>; 6]>,
    gpu_asleep: u32,
}

const IDLE: [(&str, &str, &str, Option<Better>); 6] = [
    ("cpu.temp", "Temperatura da CPU", "°C", Some(Better::Lower)),
    ("gpu.temp", "Temperatura da GPU", "°C", Some(Better::Lower)),
    ("cpu.w", "Consumo da CPU", "W", None),
    ("gpu.w", "Consumo da GPU", "W", None),
    ("cpu.load", "Uso da CPU", "%", None),
    ("ram", "RAM em uso", "GB", None),
];

impl Idle {
    pub fn new(seconds: u32) -> Self {
        Self { seconds, ..Default::default() }
    }
    pub fn push(&mut self, s: &crate::core::telemetry::Snapshot) {
        let g = s.gpu();
        self.gpu_asleep += g.is_some_and(|g| g.asleep) as u32;
        self.samples.push([
            s.cpu.temp.get(),
            g.and_then(|g| g.temp.get()),
            s.cpu.power_w.get(),
            g.and_then(|g| g.power_w.get()),
            s.cpu.load.get(),
            Some(s.ram.used / (1u64 << 30) as f64).filter(|v| *v > 0.0),
        ]);
    }
    pub fn mean(&self, i: usize) -> Option<f64> {
        mean(self.samples.iter().filter_map(|s| s[i]))
    }
    pub fn facts(&self) -> Vec<Fact> {
        let section = format!("Média de {}", crate::core::outcome::span(self.seconds as f64));
        let mut out: Vec<Fact> = IDLE
            .iter()
            .enumerate()
            .filter_map(|(i, (id, label, unit, better))| {
                let f = Fact::value(Group::Idle, format!("idle.{id}"), *label, self.mean(i)?, unit).section(&section);
                Some(Fact { better: *better, ..f })
            })
            .collect();
        if self.mean(1).is_none() && self.gpu_asleep > 0 {
            let f =
                Fact::text(Group::Idle, "idle.gpu.temp", "Temperatura da GPU", "GPU desligada para economizar energia");
            out.insert(out.len().min(1), f.section(&section));
        }
        out
    }
}

fn mean(v: impl Iterator<Item = f64>) -> Option<f64> {
    let (n, sum) = v.fold((0u32, 0.0), |(n, s), x| (n + 1, s + x));
    (n > 0).then(|| sum / n as f64)
}

/// Segunda metade do teste: a temperatura já está perto do valor final.
fn settled(v: &[Option<f32>]) -> Option<f64> {
    mean(v[v.len() / 2..].iter().flatten().map(|x| *x as f64))
}

pub fn load(s: &stress::State, what: (bool, bool), seconds: u32) -> Vec<Fact> {
    use Better::*;
    let (key, name) = match what {
        (true, true) => ("both", "CPU e GPU"),
        (true, false) => ("cpu", "CPU"),
        _ => ("gpu", "GPU"),
    };
    let section = format!("{name} por {}", crate::core::outcome::span(seconds as f64));
    let c = &s.series;
    let p = &s.peak;
    let mut out = vec![];
    let mut add = |on: bool, id: &str, label: &str, v: Option<f64>, unit: &str, better: Option<Better>| {
        if let Some(v) = v.filter(|_| on) {
            let f = Fact::value(Group::Load, format!("load.{key}.{seconds}.{id}"), label, v, unit).section(&section);
            out.push(Fact { better, ..f });
        }
    };
    add(what.0, "cpu.temp", "Temperatura da CPU", settled(&c.cpu_temp), "°C", Some(Lower));
    add(what.0, "cpu.peak", "Pico da CPU", p.cpu_temp, "°C", Some(Lower));
    add(what.0, "cpu.mhz", "Clock da CPU", settled(&c.cpu_mhz), "MHz", Some(Higher));
    add(what.0, "cpu.w", "Consumo da CPU", settled(&c.cpu_w), "W", None);
    add(what.1, "gpu.temp", "Temperatura da GPU", settled(&c.gpu_temp), "°C", Some(Lower));
    add(what.1, "gpu.peak", "Pico da GPU", p.gpu_temp, "°C", Some(Lower));
    add(what.1, "gpu.hotspot", "Pico no ponto mais quente da GPU", p.gpu_hotspot, "°C", Some(Lower));
    add(what.1, "gpu.mhz", "Clock da GPU", settled(&c.gpu_mhz), "MHz", Some(Higher));
    add(what.1, "gpu.w", "Consumo da GPU", settled(&c.gpu_w), "W", None);
    if let Some(e) = &s.end {
        out.push(
            Fact::text(Group::Load, format!("load.{key}.{seconds}.end"), "Resultado", e.title.clone())
                .section(&section),
        );
    }
    out
}

pub fn score(e: &bench::Entry) -> Vec<Fact> {
    let section = format!("{} · {}", e.id.title(), e.config);
    let mut out = vec![];
    // Nos testes de CPU a pontuação já é a primeira medida.
    if let Some(v) = e.score.filter(|v| !e.metrics.iter().any(|m| m.value.round() == *v)) {
        out.push(Fact::value(Group::Scores, format!("{}|score", e.key), "Pontuação", v, "pts").better(Better::Higher));
    }
    out.extend(e.metrics.iter().map(|m| {
        let f = Fact::value(Group::Scores, format!("{}|{}", e.key, m.id), m.label.clone(), m.value, &m.unit);
        f.better(if m.lower { Better::Lower } else { Better::Higher })
    }));
    out.into_iter().map(|f| f.section(&section)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::telemetry::Snapshot;
    use crate::core::SensorValue;

    #[test]
    fn repouso_usa_a_media_e_ignora_leituras_ausentes() {
        let mut i = Idle::new(30);
        for t in [40.0, 42.0, 44.0] {
            let mut s = Snapshot::default();
            s.cpu.temp = SensorValue::of(t);
            i.push(&s);
        }
        i.push(&Snapshot::default());
        let f = i.facts();
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!((f[0].id.as_str(), f[0].value, f[0].better), ("idle.cpu.temp", Some(42.0), Some(Better::Lower)));
        assert_eq!(f[0].section.as_deref(), Some("Média de 30 s"));
    }

    #[test]
    fn carga_usa_a_segunda_metade() {
        let v: Vec<Option<f32>> = [50.0, 60.0, 80.0, 82.0].map(Some).to_vec();
        assert_eq!(settled(&v), Some(81.0));
        assert_eq!(settled(&[]), None);
        assert_eq!(settled(&[None, None]), None);
    }

    #[test]
    fn pontuacao_nao_se_repete() {
        let e = |score| bench::Entry {
            key: "render|both|15".into(),
            config: "Todos e um núcleo · 15 s".into(),
            score: Some(score),
            metrics: vec![bench::Metric::new("multi", "Multi-core", 1492.3, "pts")],
            ..Default::default()
        };
        assert_eq!(score(&e(1492.0)).len(), 1);
        let v = score(&e(9000.0));
        assert_eq!(
            v.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(),
            ["render|both|15|score", "render|both|15|multi"]
        );
        assert_eq!(v[0].section.as_deref(), Some("Render CPU · Todos e um núcleo · 15 s"));
    }

    #[test]
    fn nome_curto_da_gpu() {
        assert_eq!(short_gpu("NVIDIA GeForce RTX 3060 Laptop GPU"), "RTX 3060 Laptop");
        assert_eq!(short_gpu("Intel(R) UHD Graphics"), "UHD");
        assert_eq!(short_gpu("NVIDIA GPU"), "NVIDIA GPU");
    }

    #[test]
    fn driver_generico_fica_de_fora() {
        let d = |id: &str, maker: &str| Device {
            instance_id: id.into(),
            name: "Placa".into(),
            class: String::new(),
            manufacturer: Some(maker.into()),
            present: true,
            problem: 0,
            driver_version: Some("1.2".into()),
            driver_date_ms: None,
            last_arrival_ms: None,
        };
        let f = driver(&d(r"PCI\VEN_8086&DEV_2725&SUBSYS_0024&REV_1A\4&1a", "Intel")).unwrap();
        assert_eq!(f.id, "driver.PCI.VEN_8086&DEV_2725&SUBSYS_0024&REV_1A");
        assert!(driver(&d(r"ROOT\KDNIC\0000", "Microsoft")).is_none());
        assert!(driver(&d(r"PCI\VEN_1&DEV_2\3", "Microsoft")).is_none());
    }
}
