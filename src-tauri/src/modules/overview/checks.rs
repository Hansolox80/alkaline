//! Regras da auditoria. Funções puras: recebem leituras e devolvem achados, o que permite testá-las.

use super::{Action, Finding, Severity};
use crate::core::error::Res;
use crate::core::eventlog::{self, Event};
use crate::core::providers::battery::Battery;
use crate::core::smbios::Smbios;
use crate::core::sys::display::Monitor;
use crate::core::sys::power::{self, PowerMode};
use crate::core::sys::storage::{Health, Volume};
use crate::core::sys::tweaks::Tweak;
use crate::core::telemetry::Point;
use crate::core::win::{local_day, now_ms};
use crate::modules::disks::DiskReport;
use crate::modules::gpu::Sheet;
use Severity::*;

pub fn ram(s: &Smbios, notebook: bool) -> Vec<Finding> {
    let sticks: Vec<_> = s.memory.iter().filter(|m| m.size.is_some()).collect();
    let mut out = vec![];
    let why = "Memória abaixo da velocidade do kit limita principalmente a CPU: afeta a fluidez (1% low) em jogos e o \
               tempo de compactação e renderização.";
    match s.ram_speed() {
        Some((cur, rated)) => {
            if (cur as f64) < rated as f64 * 0.97 {
                let how = if notebook {
                    "Em notebooks a BIOS costuma fixar esse limite; procure por XMP nela antes de trocar os módulos."
                } else {
                    "Ative o perfil XMP ou EXPO na BIOS."
                };
                out.push(
                    Finding::new(
                        "ram.speed",
                        if notebook { Info } else { Warn },
                        format!("RAM a {cur} MT/s"),
                        format!("Os módulos suportam {rated} MT/s. {how}"),
                    )
                    .why(why)
                    .act(Action::tab("Ver guia de BIOS", "bench.bios")),
                );
            } else {
                out.push(Finding::new("ram.speed", Ok, "RAM na velocidade do kit", format!("{cur} MT/s")).why(why));
            }
        }
        None => out.push(Finding::new(
            "ram.speed",
            Unknown,
            "Velocidade da RAM não informada",
            "A BIOS deste PC não publica a velocidade dos módulos.",
        )),
    }
    let channels: std::collections::BTreeSet<_> = sticks.iter().filter_map(|m| m.channel).collect();
    let one =
        sticks.len() == 1 || (sticks.len() > 1 && channels.len() == 1 && sticks.iter().all(|m| m.channel.is_some()));
    if one {
        out.push(
            Finding::new(
                "ram.channel",
                Warn,
                "RAM em canal único",
                if sticks.len() == 1 {
                    "Há só um módulo instalado. Um segundo módulo igual ativa o canal duplo."
                } else {
                    "Os módulos estão no mesmo canal. Confira no manual da placa-mãe quais slots usar."
                },
            )
            .why("O canal duplo dobra a largura de banda da memória. O ganho é maior com vídeo integrado.")
            .act(Action::tab("Ver módulos", "hw.system")),
        );
    }
    out
}

pub fn monitors(list: &[Monitor]) -> Vec<Finding> {
    let why = "O Windows pode manter o monitor em 60 Hz depois de instalar o driver, trocar o cabo ou formatar o PC.";
    list.iter()
        .map(|m| {
            // 0 e 1 significam "padrão do driver", comum em acesso remoto e máquinas virtuais.
            if m.current.hz <= 1 {
                return Finding::new(
                    format!("monitor.{}", m.device),
                    Unknown,
                    format!("{} sem taxa informada", m.name),
                    "O driver de vídeo não informa a frequência atual desta tela.",
                );
            }
            // 59,94 Hz aparece como 59; diferença de 1 Hz não é problema.
            if m.current.hz + 1 < m.max_hz {
                Finding::new(
                    format!("monitor.{}", m.device),
                    Warn,
                    format!("{} a {} Hz", m.name, m.current.hz),
                    format!("A tela aceita {} Hz em {}×{}.", m.max_hz, m.current.width, m.current.height),
                )
                .why(why)
                .act(Action::fix(&format!("Usar {} Hz", m.max_hz), format!("display:{}", m.device)))
            } else {
                Finding::new(
                    format!("monitor.{}", m.device),
                    Ok,
                    format!("{} na taxa máxima", m.name),
                    format!("{} Hz em {}×{}", m.current.hz, m.current.width, m.current.height),
                )
                .why(why)
            }
        })
        .collect()
}

pub fn pcie(gpus: &[Sheet], notebook: bool) -> Vec<Finding> {
    let why = "Menos pistas PCIe reduzem a troca de dados entre CPU e GPU. O efeito é maior em placas com pouca VRAM.";
    gpus.iter()
        .filter(|g| !g.integrated)
        .filter_map(|g| {
            let l = g.link?;
            // A geração cai sozinha com a GPU em repouso; só a largura indica um problema de conexão.
            let text = format!("PCIe x{} de um máximo de x{}", l.width, l.max_width);
            Some(if l.width < l.max_width && notebook {
                Finding::new(
                    format!("pcie.{}", g.id),
                    Ok,
                    format!("{} com {} pistas PCIe", g.name, l.width),
                    format!("{text}. É uma característica do projeto deste notebook."),
                )
                .why(why)
            } else if l.width < l.max_width {
                Finding::new(
                    format!("pcie.{}", g.id),
                    Warn,
                    format!("{} com {} pistas PCIe", g.name, l.width),
                    format!("{text}. Confira se a placa está no primeiro slot x16 e bem encaixada."),
                )
                .why(why)
                .act(Action::tab("Ver barramentos", "hw.buses"))
            } else {
                Finding::new(format!("pcie.{}", g.id), Ok, format!("{} com todas as pistas PCIe", g.name), text)
                    .why(why)
            })
        })
        .collect()
}

pub fn volumes(v: &[Volume]) -> Vec<Finding> {
    // Base 1024, como o Explorer.
    let gb = |b: u64| format!("{:.0} GB livres", b as f64 / 1_073_741_824.0);
    let why =
        "SSDs quase cheios gravam mais devagar e se desgastam mais, porque sobra pouco espaço para reorganizar blocos.";
    let mut out: Vec<Finding> = v
        .iter()
        .filter(|v| v.kind == "fixed" && v.total > 4 << 30)
        .filter_map(|v| {
            let p = v.used_pct();
            (p >= 90.0).then(|| {
                Finding::new(
                    format!("space.{}", v.letter),
                    if p >= 97.0 && v.system { Critical } else { Warn },
                    format!("{} com {p:.0}% ocupado", v.letter),
                    gb(v.free),
                )
                .why(why)
                .act(Action::tab("Liberar espaço", "tools.cleaner"))
            })
        })
        .collect();
    if out.is_empty() {
        if let Some(s) = v.iter().find(|v| v.system && v.total > 0) {
            out.push(
                Finding::new("space", Ok, "Espaço livre suficiente", format!("{} com {}", s.letter, gb(s.free)))
                    .why(why),
            );
        }
    }
    out
}

pub fn disks(d: &[DiskReport]) -> Vec<Finding> {
    let mut out = vec![];
    for r in d.iter().filter(|r| !r.disk.removable) {
        let sev = match r.smart.status {
            Health::Critical => Critical,
            Health::Warning => Warn,
            _ => continue,
        };
        out.push(
            Finding::new(
                format!("disk.{}", r.disk.index),
                sev,
                format!("{} precisa de atenção", r.disk.model),
                r.smart.reasons.join("; "),
            )
            .why("Problemas no S.M.A.R.T. costumam anteceder a perda de dados. Faça backup antes de qualquer outra coisa.")
            .act(Action::tab("Ver disco", "hw.disks")),
        );
    }
    let known: Vec<_> = d.iter().filter(|r| r.smart.status == Health::Healthy).collect();
    if out.is_empty() && !known.is_empty() {
        let s =
            if known.len() == 1 { "1 disco saudável".into() } else { format!("{} discos saudáveis", known.len()) };
        out.push(Finding::new("disk", Ok, "Saúde dos discos", s));
    }
    out
}

pub fn tweak(t: Tweak, on: Res<bool>) -> Vec<Finding> {
    let name = serde_json::to_value(t).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    let id = format!("tweak.{name}");
    let short = match t {
        Tweak::GameMode => "Modo de Jogo",
        Tweak::Hags => "HAGS",
        Tweak::DisableGameDvr => "Gravação em segundo plano",
        _ => t.title(),
    };
    match on {
        // Recurso ausente no hardware não é um problema a corrigir.
        Err(_) => vec![],
        Result::Ok(true) => {
            let s = if t == Tweak::DisableGameDvr { "Desativada" } else { "Ativo" };
            vec![Finding::new(id, Ok, short, s).why(t.detail())]
        }
        Result::Ok(false) => {
            let (title, label) = if t == Tweak::DisableGameDvr {
                ("Gravação em segundo plano ativa".to_string(), "Desativar")
            } else {
                (format!("{short} desativado"), "Ativar")
            };
            let mut a = Action::fix(label, format!("tweak:{name}"));
            if let Some(a) = a.as_mut() {
                a.needs_admin = t.needs_admin();
                a.needs_reboot = t.needs_reboot();
            }
            let note = match t {
                Tweak::GameMode => "O Windows não está priorizando o jogo aberto.",
                Tweak::DisableGameDvr => "A captura contínua ocupa GPU e disco durante o jogo.",
                Tweak::Hags => "Sua GPU oferece o recurso, mas ele está desligado.",
                _ => t.detail(),
            };
            vec![Finding::new(id, Info, title, note).why(t.detail()).act(a)]
        }
    }
}

pub struct PlanState {
    pub guid: String,
    pub name: String,
    pub max_ac: Option<u32>,
    pub mode: Option<PowerMode>,
    pub on_ac: Option<bool>,
}

impl PlanState {
    pub fn read() -> Self {
        let guid = power::active().unwrap_or_default();
        Self {
            name: power::list().into_iter().find(|s| s.active).map(|s| s.name).unwrap_or_default(),
            max_ac: power::read_setting(&guid, power::SUB_PROCESSOR, power::PROC_MAX_STATE).ok().map(|v| v.0),
            mode: power::mode(),
            on_ac: power::status().on_ac,
            guid,
        }
    }
}

pub fn power_plan(p: &PlanState, notebook: bool) -> Vec<Finding> {
    if p.guid.is_empty() {
        return vec![];
    }
    let why = "Planos restritivos seguram o clock da CPU mesmo com temperatura e energia de sobra.";
    let sev = if notebook { Info } else { Warn };
    let act = Action::tab("Ajustar energia", "tools.optimizer");
    if p.guid == power::POWER_SAVER {
        return vec![Finding::new("power.plan", sev, "Plano de energia econômico ativo", p.name.clone())
            .why(why)
            .act(act)];
    }
    if let Some(m) = p.max_ac.filter(|m| *m < 100) {
        let s = format!("O plano \"{}\" limita o estado máximo do processador na tomada.", p.name);
        return vec![Finding::new("power.plan", sev, format!("CPU limitada a {m}%"), s).why(why).act(act)];
    }
    if p.mode == Some(PowerMode::Efficiency) && p.on_ac != Some(false) {
        let s = "O modo de energia do Windows está em \"Melhor eficiência\".";
        let uri = Action {
            label: "Abrir configurações".into(),
            kind: "uri",
            target: "ms-settings:powersleep".into(),
            needs_admin: false,
            needs_reboot: false,
        };
        return vec![Finding::new("power.plan", Info, "Modo de energia econômico", s).why(why).act(Some(uri))];
    }
    vec![Finding::new("power.plan", Ok, "Plano de energia sem restrições", p.name.clone()).why(why)]
}

/// Temperatura e carga lidas no mesmo instante.
type TempLoad = (Option<f32>, Option<f32>);

/// Só julga temperatura em repouso com pelo menos 30 s de baixa carga medida.
pub fn temperatures(h: &[Point], notebook: bool) -> Vec<Finding> {
    let tail = &h[h.len().saturating_sub(120)..];
    let (cpu_max, gpu_max) = if notebook { (72.0, 68.0) } else { (62.0, 58.0) };
    let mut out = vec![];
    let mut check = |id: &str, name: &str, limit: f32, pick: fn(&Point) -> TempLoad| {
        let v: Vec<f32> = tail
            .iter()
            .filter_map(|p| match pick(p) {
                (Some(t), Some(l)) if l < 15.0 => Some(t),
                _ => None,
            })
            .collect();
        if v.len() < 30 {
            return;
        }
        let avg = v.iter().sum::<f32>() / v.len() as f32;
        out.push(if avg > limit {
            Finding::new(
                format!("temp.{id}"),
                if avg > limit + 12.0 { Critical } else { Warn },
                format!("{name} a {avg:.0} °C em repouso"),
                format!("O esperado neste tipo de PC é até {limit:.0} °C com pouca carga."),
            )
            .why("Temperatura alta sem carga indica poeira, pasta térmica seca, ventoinha parada ou processo oculto.")
            .act(Action::tab("Ver sensores", "hw.sensors"))
        } else {
            Finding::new(format!("temp.{id}"), Ok, format!("{name} fria em repouso"), format!("{avg:.0} °C em média"))
        });
    };
    check("cpu", "CPU", cpu_max, |p| (p.cpu_temp, p.cpu_load));
    check("gpu", "GPU", gpu_max, |p| (p.gpu_temp, p.gpu_load));
    out
}

const BUGCHECK: &str = "Microsoft-Windows-WER-SystemErrorReporting";
const KERNEL_POWER: &str = "Microsoft-Windows-Kernel-Power";
const WHEA: &str = "Microsoft-Windows-WHEA-Logger";

pub fn recent_events() -> Option<Vec<Event>> {
    let x = eventlog::xpath(&[(BUGCHECK, &[1001]), (KERNEL_POWER, &[41]), (WHEA, &[])], 30);
    eventlog::query("System", &x, 300).ok()
}

pub fn events(ev: &Option<Vec<Event>>) -> Vec<Finding> {
    let Some(ev) = ev else {
        return vec![Finding::new(
            "crash",
            Unknown,
            "Histórico de falhas indisponível",
            "O Visualizador de Eventos não respondeu.",
        )];
    };
    let mut out = vec![];
    let age = |e: &Event| (local_day(now_ms()) - local_day(e.ts)).max(0) as u64;
    let when = |d: u64| match d {
        0 => "hoje".to_string(),
        1 => "ontem".to_string(),
        n => format!("há {n} dias"),
    };
    let plural = |n: usize, one: &str, many: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {many}") };
    let bsod: Vec<_> = ev.iter().filter(|e| e.provider == BUGCHECK).collect();
    let lost: Vec<_> = ev
        .iter()
        .filter(|e| e.provider == KERNEL_POWER && e.data.get("BugcheckCode").is_none_or(|c| c == "0"))
        .collect();
    let whea: Vec<_> = ev.iter().filter(|e| e.provider == WHEA).collect();
    if let Some(e) = bsod.first() {
        out.push(
            Finding::new(
                "crash.bsod",
                if age(e) <= 7 { Critical } else { Warn },
                plural(bsod.len(), "tela azul em 30 dias", "telas azuis em 30 dias"),
                format!("A mais recente foi {}.", when(age(e))),
            )
            .why("Telas azuis repetidas indicam driver com defeito, RAM instável ou hardware falhando.")
            .act(Action::tab("Traduzir falha", "hw.crashes")),
        );
    }
    if let Some(e) = lost.first() {
        out.push(
            Finding::new(
                "crash.power",
                if lost.len() >= 3 { Warn } else { Info },
                plural(lost.len(), "desligamento inesperado", "desligamentos inesperados"),
                format!("O mais recente foi {}. Também conta quando o botão de energia é segurado.", when(age(e))),
            )
            .why("Sem tela azul, a causa costuma ser queda de energia, fonte com defeito ou superaquecimento.")
            .act(Action::tab("Ver eventos", "hw.crashes")),
        );
    }
    if !whea.is_empty() {
        let fatal = whea.iter().any(|e| e.level <= 2);
        out.push(
            Finding::new(
                "crash.whea",
                if fatal { Critical } else { Warn },
                plural(whea.len(), "erro de hardware (WHEA)", "erros de hardware (WHEA)"),
                "Registrados pelo Windows nos últimos 30 dias.",
            )
            .why("O WHEA registra erros informados pelo próprio hardware: CPU, RAM ou PCIe. Overclock instável é causa comum.")
            .act(Action::tab("Ver eventos", "hw.crashes")),
        );
    }
    if out.is_empty() {
        out.push(Finding::new(
            "crash",
            Ok,
            "Sem falhas em 30 dias",
            "Nenhuma tela azul, desligamento inesperado ou erro WHEA.",
        ));
    }
    out
}

pub fn batteries(b: &[Battery]) -> Vec<Finding> {
    b.iter()
        .filter_map(|b| {
            let w = b.wear_pct.get()?;
            let keep = 100.0 - w;
            Some(if w >= 40.0 {
                Finding::new(
                    format!("battery.{}", b.name),
                    if w >= 60.0 { Warn } else { Info },
                    format!("Bateria com {keep:.0}% da capacidade original"),
                    "A autonomia caiu na mesma proporção.",
                )
                .why("Baterias gastas também limitam o pico de consumo em alguns notebooks, mesmo na tomada.")
                .act(Action::tab("Ver bateria", "hw.energy"))
            } else {
                Finding::new(
                    format!("battery.{}", b.name),
                    Ok,
                    "Bateria saudável",
                    format!("{keep:.0}% da capacidade original"),
                )
            })
        })
        .collect()
}

/// `failing`: dispositivos com erro e se foram criados por um programa.
/// `old`: placas de vídeo com versão mais nova na última consulta, com a instalada e a disponível.
pub fn drivers(failing: &[(String, bool)], old: &[(String, String, String)]) -> Vec<Finding> {
    let open = || Action::tab("Ver drivers", "tools.drivers");
    let mut out: Vec<Finding> = old
        .iter()
        .map(|(name, now, latest)| {
            let text = format!("{name}: {now} instalado, {latest} disponível.");
            Finding::new(format!("drivers.gpu.{name}"), Info, "Há um driver de vídeo mais novo", text)
                .why("Versões novas trazem ajustes para jogos recentes e correções de travamentos.")
                .act(open())
        })
        .collect();
    let list = |software: bool| {
        let names: Vec<&str> = failing.iter().filter(|f| f.1 == software).map(|f| f.0.as_str()).collect();
        let more = if names.len() > 3 { format!(" e mais {}", names.len() - 3) } else { String::new() };
        (names.len(), format!("{}{more}", names[..names.len().min(3)].join(", ")))
    };
    let (parts, names) = list(false);
    out.push(if parts == 0 {
        Finding::new("drivers", Ok, "Drivers funcionando", "Nenhuma peça do PC com erro no Windows.")
    } else {
        let title = if parts == 1 { "1 dispositivo com erro".into() } else { format!("{parts} dispositivos com erro") };
        Finding::new("drivers", Warn, title, names)
            .why("Sem driver correto o dispositivo não funciona ou trabalha em modo básico.")
            .act(open())
    });
    let (virtuals, names) = list(true);
    if virtuals > 0 {
        let title = if virtuals == 1 {
            "1 dispositivo virtual com erro".into()
        } else {
            format!("{virtuals} dispositivos virtuais com erro")
        };
        out.push(
            Finding::new("drivers.software", Info, title, names)
                .why("São criados por programas. Não atrapalham o PC, mas o programa que os criou pode falhar.")
                .act(open()),
        );
    }
    out
}

pub fn ram_pressure(load: f64, total: f64) -> Vec<Finding> {
    if load < 90.0 || total == 0.0 {
        return vec![];
    }
    vec![Finding::new(
        "ram.usage",
        Warn,
        format!("RAM com {load:.0}% em uso"),
        "Feche programas que não estiver usando.",
    )
    .why("Com a RAM cheia o Windows passa a usar o disco como memória, o que causa travadas.")
    .act(Action::tab("Ver processos", "tools.optimizer"))]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::smbios::Dimm;
    use crate::core::sys::display::Mode;

    #[test]
    fn drivers_com_erro_e_desatualizados() {
        let ok = drivers(&[], &[]);
        assert!(ok.len() == 1 && ok[0].severity == Ok);
        let old = [("RTX 3060".to_string(), "610.47".to_string(), "621.47".to_string())];
        let names = ["A", "B", "C", "D"].map(|n| (n.to_string(), false));
        let f = drivers(&names, &old);
        assert_eq!((f[0].severity, f[0].summary.as_str()), (Info, "RTX 3060: 610.47 instalado, 621.47 disponível."));
        assert_eq!((f[1].title.as_str(), f[1].summary.as_str()), ("4 dispositivos com erro", "A, B, C e mais 1"));
        let f = drivers(&[("Microfone virtual".into(), true)], &[]);
        assert_eq!((f[0].severity, f[1].severity, f[1].title.as_str()), (Ok, Info, "1 dispositivo virtual com erro"));
    }

    fn dimm(ch: char, speed: u32, conf: u32, part: &str) -> Dimm {
        Dimm {
            size: Some(8 << 30),
            channel: Some(ch),
            speed: Some(speed),
            configured: Some(conf),
            part: Some(part.into()),
            ..Default::default()
        }
    }
    fn sm(m: Vec<Dimm>) -> Smbios {
        Smbios { memory: m, ..Default::default() }
    }
    fn sev<'a>(f: &'a [Finding], id: &str) -> Option<&'a Severity> {
        f.iter().find(|x| x.id == id).map(|x| &x.severity)
    }

    #[test]
    fn ram_sem_xmp() {
        let kit = "CMK16GX4M2B3200C16";
        let s = sm(vec![dimm('A', 2133, 2133, kit), dimm('B', 2133, 2133, kit)]);
        assert_eq!(sev(&ram(&s, false), "ram.speed"), Some(&Warn));
        assert_eq!(sev(&ram(&s, true), "ram.speed"), Some(&Info));
        assert_eq!(sev(&ram(&s, false), "ram.channel"), None);
    }

    #[test]
    fn ram_correta_e_bios_que_informa_mhz() {
        let s = sm(vec![dimm('A', 3200, 3200, ""), dimm('B', 3200, 3200, "")]);
        assert_eq!(sev(&ram(&s, false), "ram.speed"), Some(&Ok));
        let s = sm(vec![dimm('A', 3200, 1600, ""), dimm('B', 3200, 1600, "")]);
        assert_eq!(sev(&ram(&s, false), "ram.speed"), Some(&Ok));
        assert_eq!(sev(&ram(&sm(vec![]), false), "ram.speed"), Some(&Unknown));
    }

    #[test]
    fn ram_em_canal_unico() {
        assert_eq!(sev(&ram(&sm(vec![dimm('A', 3200, 3200, "")]), false), "ram.channel"), Some(&Warn));
        let s = sm(vec![dimm('A', 3200, 3200, ""), dimm('A', 3200, 3200, "")]);
        assert_eq!(sev(&ram(&s, false), "ram.channel"), Some(&Warn));
    }

    #[test]
    fn monitor_abaixo_do_maximo_tem_correcao() {
        let m = |hz, max| Monitor {
            device: r"\\.\DISPLAY1".into(),
            name: "Tela".into(),
            adapter: String::new(),
            primary: true,
            current: Mode { width: 1920, height: 1080, hz, bpp: 32 },
            max_hz: max,
            native: None,
            rates: vec![],
            hdr: None,
        };
        let f = monitors(&[m(60, 165)]);
        assert_eq!(f[0].severity, Warn);
        assert_eq!(f[0].action.as_ref().unwrap().target, r"display:\\.\DISPLAY1");
        assert_eq!(monitors(&[m(59, 60)])[0].severity, Ok);
    }

    #[test]
    fn espaco_em_disco() {
        let v = |used: u64, system| Volume {
            letter: "C:".into(),
            total: 100 << 30,
            free: (100 - used) << 30,
            kind: "fixed",
            system,
            ..Default::default()
        };
        assert_eq!(volumes(&[v(50, true)])[0].severity, Ok);
        assert_eq!(volumes(&[v(92, true)])[0].severity, Warn);
        assert_eq!(volumes(&[v(98, true)])[0].severity, Critical);
        assert_eq!(volumes(&[v(98, false)])[0].severity, Warn);
    }

    #[test]
    fn plano_de_energia() {
        let p = |guid: &str, max, mode| PlanState {
            guid: guid.into(),
            name: "P".into(),
            max_ac: Some(max),
            mode: Some(mode),
            on_ac: Some(true),
        };
        let s = |p: PlanState, nb| power_plan(&p, nb)[0].severity;
        assert_eq!(s(p(power::POWER_SAVER, 100, PowerMode::Balanced), false), Warn);
        assert_eq!(s(p(power::BALANCED, 99, PowerMode::Balanced), true), Info);
        assert_eq!(s(p(power::BALANCED, 100, PowerMode::Efficiency), false), Info);
        assert_eq!(s(p(power::BALANCED, 100, PowerMode::Balanced), false), Ok);
    }

    #[test]
    fn temperatura_so_com_carga_baixa_e_dados_suficientes() {
        let pt = |t, l| Point { cpu_temp: Some(t), cpu_load: Some(l), ..Default::default() };
        assert!(temperatures(&vec![pt(90.0, 5.0); 10], false).is_empty());
        assert!(temperatures(&vec![pt(90.0, 80.0); 100], false).is_empty());
        assert_eq!(temperatures(&vec![pt(65.0, 5.0); 100], false)[0].severity, Warn);
        assert_eq!(temperatures(&vec![pt(65.0, 5.0); 100], true)[0].severity, Ok);
        assert_eq!(temperatures(&vec![pt(90.0, 5.0); 100], false)[0].severity, Critical);
    }

    #[test]
    fn eventos_de_falha() {
        let e = |p: &str, level, code: &str| Event {
            provider: p.into(),
            level,
            ts: now_ms(),
            data: [("BugcheckCode".to_string(), code.to_string())].into(),
            ..Default::default()
        };
        assert_eq!(events(&None)[0].severity, Unknown);
        assert_eq!(events(&Some(vec![]))[0].severity, Ok);
        let f =
            events(&Some(vec![e(BUGCHECK, 2, ""), e(KERNEL_POWER, 1, "159"), e(KERNEL_POWER, 1, "0"), e(WHEA, 3, "")]));
        assert_eq!(sev(&f, "crash.bsod"), Some(&Critical));
        // O evento 41 com código é a mesma tela azul e não conta de novo.
        assert!(f.iter().any(|x| x.id == "crash.power" && x.title.starts_with("1 ")));
        assert_eq!(sev(&f, "crash.whea"), Some(&Warn));
    }
}
