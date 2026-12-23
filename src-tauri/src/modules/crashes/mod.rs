//! Tradutor de falhas: telas azuis, desligamentos, erros de hardware, travamentos de vídeo e de programas.

mod codes;
mod dump;

use crate::core::eventlog::{self, Event};
use crate::core::folders;
use crate::core::sys::devices;
use crate::core::{Ctx, Res};
use codes::Group;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

const DAYS: u32 = 90;
const BUGCHECK: &str = "Microsoft-Windows-WER-SystemErrorReporting";
const KERNEL_POWER: &str = "Microsoft-Windows-Kernel-Power";
const WHEA: &str = "Microsoft-Windows-WHEA-Logger";
/// Eventos da mesma queda são gravados na inicialização seguinte, com poucos minutos de diferença.
const SAME_CRASH_MS: u64 = 15 * 60_000;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Bugcheck,
    Power,
    Whea,
    Video,
}

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    id: String,
    ts: u64,
    kind: Kind,
    /// "critical", "warn" ou "info"
    severity: &'static str,
    title: String,
    what: String,
    /// Código técnico, para pesquisar ou mandar ao suporte.
    code: Option<String>,
    name: Option<String>,
    driver: Option<String>,
    /// Drivers de terceiros na pilha da falha.
    stack: Vec<String>,
    causes: Vec<String>,
    steps: Vec<String>,
    details: Vec<(String, String)>,
    /// Quantos registros iguais este item resume.
    count: usize,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct AppCrash {
    app: String,
    module: Option<String>,
    code: Option<String>,
    what: &'static str,
    hint: Option<&'static str>,
    count: usize,
    last: u64,
    hang: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DumpAccess {
    Read,
    RequiresAdmin,
    None,
}

#[derive(Serialize)]
pub struct Report {
    days: u32,
    /// Situação da pasta de minidumps, que mostra o driver responsável.
    dumps: DumpAccess,
    items: Vec<Item>,
    apps: Vec<AppCrash>,
}

fn own(s: &[&str]) -> Vec<String> {
    s.iter().map(|x| x.to_string()).collect()
}

struct DumpFile {
    name: String,
    ts: u64,
    dump: dump::Dump,
}

pub fn list(_: &Arc<Ctx>, _: ()) -> Res<Report> {
    let x = eventlog::xpath(
        &[(BUGCHECK, &[1001]), (KERNEL_POWER, &[41]), (WHEA, &[]), ("Display", &[4101]), ("nvlddmkm", &[13, 14, 153])],
        DAYS,
    );
    let events =
        eventlog::query("System", &x, 2000).map_err(|e| e.context("Não foi possível ler o Visualizador de Eventos"))?;
    let live = eventlog::query(
        "Application",
        &format!(
            "{} and *[EventData[Data='LiveKernelEvent']]",
            eventlog::xpath(&[("Windows Error Reporting", &[1001])], DAYS)
        ),
        200,
    )
    .unwrap_or_default();
    let apps = eventlog::query(
        "Application",
        &eventlog::xpath(&[("Application Error", &[1000]), ("Application Hang", &[1002])], DAYS),
        1000,
    )
    .unwrap_or_default();
    let (files, dumps) = read_dumps(&minidump_dir());
    let mut items = system_items(&events, &live, files);
    items.sort_by_key(|i| std::cmp::Reverse(i.ts));
    Ok(Report { days: DAYS, dumps, items, apps: group_apps(&apps) })
}

fn minidump_dir() -> PathBuf {
    folders::windows().unwrap_or_else(|| r"C:\Windows".into()).join("Minidump")
}

fn read_dumps(dir: &Path) -> (Vec<DumpFile>, DumpAccess) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return (vec![], DumpAccess::RequiresAdmin),
        Err(_) => return (vec![], DumpAccess::None),
    };
    let (mut out, mut denied) = (vec![], false);
    for f in entries.flatten() {
        let p = f.path();
        let size = f.metadata().map(|m| m.len()).unwrap_or(0);
        if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dmp")) || size > 64 << 20 {
            continue;
        }
        match std::fs::read(&p) {
            Ok(b) => {
                if let Some(dump) = dump::parse(&b) {
                    let ts = f.metadata().and_then(|m| m.modified()).ok();
                    let ts = ts.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
                    out.push(DumpFile { name: f.file_name().to_string_lossy().to_lowercase(), ts, dump });
                }
            }
            Err(e) => denied |= e.kind() == std::io::ErrorKind::PermissionDenied,
        }
    }
    let access = match (out.is_empty(), denied) {
        (true, true) => DumpAccess::RequiresAdmin,
        (true, false) => DumpAccess::None,
        _ => DumpAccess::Read,
    };
    (out, access)
}

fn system_items(events: &[Event], live: &[Event], mut files: Vec<DumpFile>) -> Vec<Item> {
    let mut out = vec![];
    for e in events.iter().filter(|e| e.provider == BUGCHECK) {
        let Some((code, params)) = e.data.get("param1").and_then(|p| parse_bugcheck(p)) else {
            continue;
        };
        let file = e.data.get("param2").and_then(|p| p.rsplit('\\').next()).map(str::to_lowercase);
        let i = files.iter().position(|f| Some(&f.name) == file.as_ref());
        let d = i.map(|i| files.swap_remove(i).dump);
        out.push(bugcheck(e.ts, code, params, d, file));
    }
    // Minidumps cujo evento já saiu do log.
    for f in files {
        out.push(bugcheck(f.ts, f.dump.code, f.dump.params, Some(f.dump), Some(f.name)));
    }
    for e in events.iter().filter(|e| e.provider == KERNEL_POWER) {
        let code = e.data.get("BugcheckCode").and_then(|c| c.parse::<u32>().ok()).unwrap_or(0);
        if code == 0 {
            out.push(power_loss(e));
        } else if !out.iter().any(|i| i.kind == Kind::Bugcheck && i.ts.abs_diff(e.ts) < SAME_CRASH_MS) {
            let p = |n: u32| {
                let v = e.data.get(&format!("BugcheckParameter{n}"));
                v.and_then(|v| u64::from_str_radix(v.trim_start_matches("0x"), 16).ok()).unwrap_or(0)
            };
            out.push(bugcheck(e.ts, code, [p(1), p(2), p(3), p(4)], None, None));
        }
    }
    out.extend(whea(events));
    out.extend(video(events, live));
    out
}

/// `"0x0000009f (0x..., 0x..., 0x..., 0x...)"`
fn parse_bugcheck(s: &str) -> Option<(u32, [u64; 4])> {
    let hex = |t: &str| u64::from_str_radix(t.trim().trim_start_matches("0x"), 16).ok();
    let (code, rest) = s.split_once('(')?;
    let mut p = [0u64; 4];
    for (i, t) in rest.trim_end_matches(')').split(',').take(4).enumerate() {
        p[i] = hex(t)?;
    }
    Some((hex(code)? as u32, p))
}

fn bugcheck(ts: u64, code: u32, params: [u64; 4], d: Option<dump::Dump>, file: Option<String>) -> Item {
    let info = codes::lookup(code);
    let group = info.map_or(Group::System, |c| c.group);
    let (driver, stack) = d.map(|d| (d.culprit, d.stack)).unwrap_or_default();
    let suspect = driver.clone().or_else(|| stack.first().cloned());
    let mut steps = own(group.steps());
    if let Some(s) = &suspect {
        steps.insert(0, format!("Comece por {s}: atualize ou reverta o programa ou dispositivo que o instala"));
    }
    let mut details: Vec<(String, String)> =
        params.iter().enumerate().map(|(i, p)| (format!("Parâmetro {}", i + 1), format!("0x{p:016X}"))).collect();
    if let Some(f) = file {
        details.push(("Arquivo de despejo".into(), f));
    }
    Item {
        id: format!("bsod-{ts}"),
        ts,
        kind: Kind::Bugcheck,
        severity: "critical",
        title: info.map_or("Tela azul", |c| c.what).to_string(),
        what: match &suspect {
            Some(s) => format!("Tela azul do Windows. O driver {s} aparece envolvido na falha."),
            None => "Tela azul do Windows.".into(),
        },
        code: Some(format!("0x{code:08X}")),
        name: info.map(|c| c.name.to_string()),
        driver,
        stack,
        causes: own(group.causes()),
        steps,
        details,
        count: 1,
    }
}

fn power_loss(e: &Event) -> Item {
    let on = |k: &str| e.data.get(k).is_some_and(|v| v != "0" && v != "false" && !v.is_empty());
    let held = on("PowerButtonTimestamp") || on("LongPowerButtonPressDetected");
    let asleep = on("SleepInProgress") || on("ConnectedStandbyInProgress");
    let (title, causes, steps): (_, &[&str], &[&str]) = if held {
        (
            "Desligado pelo botão de energia",
            &["O botão foi segurado, em geral porque o PC travou"],
            &["Se o PC estava travado, veja a gravação da Caixa-Preta e rode o Stress Test"],
        )
    } else if asleep {
        (
            "O PC não voltou da suspensão",
            &["Driver ou BIOS com problema ao suspender", "Queda de energia com o PC suspenso"],
            Group::Power.steps(),
        )
    } else {
        (
            "O PC desligou sem aviso",
            &[
                "Queda de energia ou cabo solto",
                "Fonte de alimentação no limite ou com defeito",
                "Superaquecimento: a proteção corta a energia sem tela azul",
                "Travamento total causado por overclock instável",
            ],
            &[
                "Abra a Caixa-Preta e veja temperatura e consumo antes da queda",
                "Rode o Stress Test de CPU e GPU para reproduzir o problema",
                "Teste outra tomada e outro cabo. Em PC de mesa, confira também a potência da fonte",
            ],
        )
    };
    Item {
        id: format!("power-{}", e.ts),
        ts: e.ts,
        kind: Kind::Power,
        severity: if held { "info" } else { "warn" },
        title: title.into(),
        what: "O Windows iniciou sem ter sido encerrado corretamente e não registrou tela azul.".into(),
        code: Some("Kernel-Power 41".into()),
        name: None,
        driver: None,
        stack: vec![],
        causes: own(causes),
        steps: own(steps),
        details: vec![],
        count: 1,
    }
}

/// Significado do código MCA (bits 0 a 15 de MCi_STATUS), comum a Intel e AMD.
fn mca_text(status: u64) -> &'static str {
    match status & 0xFFFF {
        0x0005 => "erro de paridade interna",
        0x0400 => "tempo esgotado em um núcleo",
        c if c & 0xFF00 == 0x0100 => "erro no cache da CPU",
        c if c & 0xF800 == 0x0800 => "erro de barramento ou interconexão",
        c if c & 0xFFF0 == 0x0010 => "erro na tradução de endereços (TLB)",
        c if c & 0xFF80 == 0x0080 => "erro no controlador de memória",
        _ => "erro interno da CPU",
    }
}

fn whea(events: &[Event]) -> Vec<Item> {
    // Erros corrigidos podem vir aos milhares: um item por dia e por origem.
    let mut by: BTreeMap<(u64, String), Item> = BTreeMap::new();
    for e in events.iter().filter(|e| e.provider == WHEA) {
        let num = |k: &str| -> Option<u64> {
            let v = e.data.get(k)?;
            v.strip_prefix("0x").map_or_else(|| v.parse().ok(), |h| u64::from_str_radix(h, 16).ok())
        };
        let fatal = e.level == 1 || e.level == 2;
        let mut details = vec![];
        let (origin, group, title) = if let (Some(b), Some(d), Some(f)) = (num("Bus"), num("Device"), num("Function")) {
            let place = format!("{b}:{d}:{f}");
            let (ven, dev) = (num("VendorID"), num("DeviceID"));
            let name = ven.zip(dev).and_then(|(v, d)| pci_name(v as u32, d as u32));
            details.push(("Endereço PCIe".into(), place.clone()));
            let what = name.unwrap_or_else(|| "um dispositivo PCIe".into());
            (format!("pcie{place}"), Group::Hardware, format!("Erro PCIe em {what}"))
        } else if let Some(s) = num("MciStat") {
            details.push(("MCi_STATUS".into(), format!("0x{s:016X}")));
            if let Some(b) = num("MCABank") {
                details.push(("Banco MCA".into(), b.to_string()));
            }
            if let Some(a) = num("ApicId") {
                details.push(("Núcleo (APIC)".into(), a.to_string()));
            }
            let t = mca_text(s);
            let g = if t.contains("memória") { Group::Memory } else { Group::Hardware };
            (format!("mca{t}"), g, format!("CPU: {t}"))
        } else if matches!(e.id, 46 | 47) {
            ("mem".into(), Group::Memory, "Erro de memória informado pelo hardware".into())
        } else {
            (format!("id{}", e.id), Group::Hardware, "Erro de hardware informado pelo Windows".into())
        };
        let key = (e.ts / 86_400_000, origin.clone());
        let item = by.entry(key).or_insert_with(|| Item {
            id: format!("whea-{}-{origin}", e.ts),
            ts: e.ts,
            kind: Kind::Whea,
            severity: if fatal { "critical" } else { "warn" },
            title,
            what: if fatal {
                "O hardware registrou um erro que não pôde ser corrigido (WHEA).".into()
            } else {
                "O hardware corrigiu o erro sozinho (WHEA). Repetição frequente é sinal de instabilidade.".into()
            },
            code: Some(format!("WHEA-Logger {}", e.id)),
            name: None,
            driver: None,
            stack: vec![],
            causes: own(group.causes()),
            steps: own(group.steps()),
            details,
            count: 0,
        });
        item.count += 1;
        item.ts = item.ts.max(e.ts);
    }
    by.into_values().collect()
}

fn pci_name(ven: u32, dev: u32) -> Option<String> {
    let id = format!("PCI\\VEN_{ven:04X}&DEV_{dev:04X}");
    devices::instance_ids(Some("PCI"), None, true)
        .into_iter()
        .find(|i| i.to_uppercase().starts_with(&id))
        .and_then(|i| devices::describe(&i))
        .map(|d| d.name)
}

const RESET: &str =
    "O driver de vídeo parou de responder e foi reiniciado pelo Windows. O jogo costuma fechar ou congelar.";

fn video(events: &[Event], live: &[Event]) -> Vec<Item> {
    let mut out: Vec<Item> = vec![];
    let mut add = |ts: u64, title: String, what: &str, code: String, driver: Option<String>| {
        // Um único travamento gera vários registros em sequência, às vezes por alguns minutos.
        if let Some(i) = out.iter_mut().find(|i| i.ts.abs_diff(ts) < 600_000) {
            i.count += 1;
            i.driver = i.driver.take().or(driver);
            return;
        }
        out.push(Item {
            id: format!("video-{ts}"),
            ts,
            kind: Kind::Video,
            severity: "warn",
            title,
            what: what.into(),
            code: Some(code),
            name: None,
            driver,
            stack: vec![],
            causes: own(Group::Video.causes()),
            steps: own(Group::Video.steps()),
            details: vec![],
            count: 1,
        });
    };
    for e in events.iter().filter(|e| e.provider == "Display") {
        let driver = e.data.get("0").or_else(|| e.data.values().next()).filter(|d| !d.is_empty()).cloned();
        add(e.ts, "A placa de vídeo travou e se recuperou".into(), RESET, "Display 4101 (TDR)".into(), driver);
    }
    for e in live {
        let code = e.data.get("P1").or_else(|| e.data.get("5")).cloned().unwrap_or_default();
        // 117, 141 e 193: travamentos de vídeo registrados sem derrubar o Windows.
        if matches!(code.as_str(), "117" | "141" | "193") {
            let what = codes::lookup(u32::from_str_radix(&code, 16).unwrap_or(0)).map_or("Falha de vídeo", |c| c.what);
            add(e.ts, what.into(), RESET, format!("LiveKernelEvent {code}"), None);
        }
    }
    for e in events.iter().filter(|e| e.provider == "nvlddmkm") {
        let (title, what) = if e.id == 153 {
            ("A placa NVIDIA travou e foi reiniciada", RESET)
        } else {
            (
                "O driver NVIDIA registrou um erro na GPU",
                "Um programa provocou um erro dentro da GPU. O driver registrou o problema; se nada travou nesse horário, não há o que corrigir.",
            )
        };
        add(e.ts, title.into(), what, format!("Evento {}", e.id), Some("nvlddmkm".into()));
    }
    out
}

fn exception_text(code: &str) -> &'static str {
    match code.trim_start_matches("0x").to_lowercase().as_str() {
        "c0000005" => "Acesso inválido à memória",
        "c0000409" => "O programa detectou dados corrompidos e se encerrou",
        "c0000374" => "Memória dinâmica corrompida",
        "c000001d" => "Instrução que a CPU não reconhece",
        "c00000fd" => "Estouro de pilha",
        "c0000094" => "Divisão por zero",
        "80000003" => "Parada proposital do programa",
        "e06d7363" => "Erro interno em C++ não tratado",
        "e0434352" => "Erro interno em .NET não tratado",
        "c0000142" => "Falha ao iniciar uma biblioteca",
        "c0000135" => "Falta uma biblioteca necessária",
        "887a0005" | "887a0006" | "887a0020" => "A placa de vídeo parou de responder ao programa",
        _ => "O programa fechou com erro",
    }
}

fn module_hint(m: &str) -> Option<&'static str> {
    let m = m.to_lowercase();
    let any = |l: &[&str]| l.iter().any(|x| m.starts_with(x));
    if any(&["nvwgf2", "nvd3d", "nvoglv", "nvopencl", "nvcuda", "nvgpucomp"]) {
        Some("Driver NVIDIA: reinstale com a opção de instalação limpa.")
    } else if any(&["atidx", "amdxx", "amdxc", "amdvlk", "atio"]) {
        Some("Driver AMD: reinstale com a opção de instalação limpa.")
    } else if any(&["gameoverlay", "discordhook", "rtsshooks", "nvspcap", "medal", "overwolf", "obs-"]) {
        Some("Sobreposição de outro programa: desative-a para testar.")
    } else if any(&["easyanticheat", "beclient", "bedaisy", "faceit"]) {
        Some("Anti-cheat: verifique os arquivos do jogo e reinstale o anti-cheat.")
    } else if any(&["d3d", "dxgi", "dxcore"]) {
        Some("DirectX: atualize o driver de vídeo e o Windows.")
    } else if any(&["ucrtbase", "msvcp", "vcruntime"]) {
        Some("Repare o Visual C++ Redistributable e os arquivos do programa.")
    } else {
        None
    }
}

fn group_apps(events: &[Event]) -> Vec<AppCrash> {
    let mut out: Vec<AppCrash> = vec![];
    for e in events {
        // Versões antigas do Windows gravam os campos sem nome, na mesma ordem.
        let get = |name: &str, i: &str| e.data.get(name).or_else(|| e.data.get(i)).filter(|v| !v.is_empty()).cloned();
        let Some(app) = get("AppName", "0") else { continue };
        let hang = e.id == 1002;
        let module = if hang { None } else { get("ModuleName", "3").filter(|m| m != "unknown") };
        let code = if hang { None } else { get("ExceptionCode", "6") };
        if let Some(x) = out.iter_mut().find(|x| x.app == app && x.module == module && x.code == code && x.hang == hang)
        {
            x.count += 1;
            x.last = x.last.max(e.ts);
            continue;
        }
        out.push(AppCrash {
            what: match &code {
                _ if hang => "O programa parou de responder",
                Some(c) => exception_text(c),
                None => "O programa fechou com erro",
            },
            hint: module.as_deref().and_then(module_hint),
            app,
            module,
            code,
            count: 1,
            last: e.ts,
            hang,
        });
    }
    out.sort_by(|a, b| b.count.cmp(&a.count).then(b.last.cmp(&a.last)));
    out.truncate(100);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(provider: &str, id: u32, ts: u64, level: u8, data: &[(&str, &str)]) -> Event {
        Event {
            record: ts,
            ts,
            provider: provider.into(),
            id,
            level,
            data: data.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        }
    }

    const T: u64 = 1_700_000_000_000;

    #[test]
    fn tela_azul_nao_duplica_com_evento_41() {
        let p1 = "0x0000009f (0x0000000000000003, 0xffffa58c, 0xfffff806, 0xffffa58d)";
        let e = [
            ev(BUGCHECK, 1001, T, 2, &[("param1", p1), ("param2", r"C:\WINDOWS\Minidump\A.dmp")]),
            ev(KERNEL_POWER, 41, T - 5000, 1, &[("BugcheckCode", "159")]),
            ev(KERNEL_POWER, 41, T - 86_400_000, 1, &[("BugcheckCode", "278"), ("BugcheckParameter1", "0x1a")]),
            ev(KERNEL_POWER, 41, T - 2 * 86_400_000, 1, &[("BugcheckCode", "0"), ("PowerButtonTimestamp", "0")]),
        ];
        let d = dump::parse(&dump::tests::fake(
            0x9F,
            [3, 0, 0, 0],
            0x90,
            &[("rt640x64.sys", 0xFFFF_F800_2000_0000)],
            &[0xFFFF_F800_2000_0001],
        ));
        let files = vec![DumpFile { name: "a.dmp".into(), ts: T, dump: d.unwrap() }];
        let i = system_items(&e, &[], files);
        assert_eq!(i.iter().filter(|x| x.kind == Kind::Bugcheck).count(), 2);
        assert_eq!(i[0].name.as_deref(), Some("DRIVER_POWER_STATE_FAILURE"));
        assert_eq!(i[0].stack, vec!["rt640x64.sys"]);
        assert!(i[0].steps[0].contains("rt640x64.sys"));
        assert_eq!(i[1].code.as_deref(), Some("0x00000116"));
        assert_eq!(i[2].kind, Kind::Power);
        assert_eq!(i[2].title, "O PC desligou sem aviso");
    }

    #[test]
    fn whea_agrupa_e_traduz() {
        let mk = |t| ev(WHEA, 19, t, 3, &[("MciStat", "0x9820000000000136"), ("MCABank", "1"), ("ApicId", "4")]);
        let i = whea(&[mk(T), mk(T + 1000), mk(T + 2000), ev(WHEA, 18, T, 2, &[("MciStat", "0xbe00000000800400")])]);
        assert_eq!(i.len(), 2);
        let c = i.iter().find(|x| x.count == 3).unwrap();
        assert_eq!((c.title.as_str(), c.severity), ("CPU: erro no cache da CPU", "warn"));
        assert!(i.iter().any(|x| x.severity == "critical" && x.title.contains("tempo esgotado")));
    }

    #[test]
    fn video_junta_registros_do_mesmo_travamento() {
        let i = video(
            &[ev("Display", 4101, T, 3, &[("0", "nvlddmkm")]), ev("nvlddmkm", 153, T + 100, 2, &[])],
            &[
                ev("Windows Error Reporting", 1001, T + 300, 4, &[("5", "141")]),
                ev("x", 1001, T + 9e6 as u64, 4, &[("P1", "1a8")]),
            ],
        );
        assert_eq!((i.len(), i[0].count, i[0].driver.as_deref()), (1, 3, Some("nvlddmkm")));
    }

    #[test]
    fn programas_com_e_sem_nome_de_campo() {
        let named = [("AppName", "jogo.exe"), ("ModuleName", "nvwgf2umx.dll"), ("ExceptionCode", "c0000005")];
        let old = [("0", "jogo.exe"), ("3", "nvwgf2umx.dll"), ("6", "c0000005")];
        let a = group_apps(&[
            ev("Application Error", 1000, T, 2, &named),
            ev("Application Error", 1000, T + 5, 2, &old),
            ev("Application Hang", 1002, T, 2, &[("0", "x.exe")]),
        ]);
        assert_eq!((a[0].count, a[0].last, a[0].what), (2, T + 5, "Acesso inválido à memória"));
        assert!(a[0].hint.unwrap().contains("NVIDIA"));
        assert!(a[1].hang && a[1].module.is_none());
    }

    #[test]
    fn interpreta_texto_do_bugcheck() {
        assert_eq!(
            parse_bugcheck("0x00000133 (0x1, 0x1e00, 0xfffff80, 0x0)"),
            Some((0x133, [1, 0x1e00, 0xfffff80, 0]))
        );
        assert_eq!(parse_bugcheck("sem código"), None);
    }
}
