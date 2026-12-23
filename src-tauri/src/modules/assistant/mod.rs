//! Assistente "PC novo": o que conferir depois de montar, comprar ou formatar o PC.
//!
//! Módulo agregador. O estado de cada item vem da auditoria, dos ajustes do Windows e do histórico de testes;
//! só os testes manuais guardam uma marca da pessoa.

use crate::core::load::Kind;
use crate::core::outcome::Outcome;
use crate::core::paths::{read_json, write_json};
use crate::core::sys::power;
use crate::core::sys::tweaks::Tweak;
use crate::core::win::now_ms;
use crate::core::{ApiError, Ctx, Res};
use crate::modules::overview::{self, Action, Finding, Severity};
use crate::modules::{gpu, stress};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

const MODULE: &str = "assistant";
const FILE: &str = "assistant.json";
/// Duração da validação térmica, em segundos.
const THERMAL: u32 = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Group {
    Screen,
    Performance,
    Bios,
    Drivers,
    Devices,
    Thermal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Done,
    Todo,
    /// Este PC não informa.
    Unknown,
}

#[derive(Clone, Debug, Serialize)]
pub struct Step {
    id: String,
    group: Group,
    title: String,
    why: String,
    state: State,
    /// O que foi lido neste PC.
    found: String,
    action: Option<Action>,
    /// Só a pessoa pode dizer se está certo.
    manual: bool,
    /// Quando foi conferido.
    ts: Option<u64>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    /// Testes manuais conferidos e quando.
    marks: BTreeMap<String, u64>,
}

static LOCK: Mutex<()> = Mutex::new(());

fn store(ctx: &Ctx) -> Store {
    read_json(&ctx.paths.file(FILE)).unwrap_or_default()
}

/// (código, título, por que conferir, botão, aba)
const MANUAL: [(&str, &str, &str, &str, &str); 6] = [
    (
        "pixels",
        "Pixels e cores da tela",
        "Pixels mortos e manchas costumam ter prazo curto para troca.",
        "Testar a tela",
        "net.monitor",
    ),
    (
        "keyboard",
        "Todas as teclas respondem",
        "Teclas que falham ou repetem aparecem melhor em um teste do que no uso.",
        "Testar o teclado",
        "net.keyboard",
    ),
    (
        "mouse",
        "Mouse e botões",
        "Confere a taxa de leitura, os botões e cliques duplos involuntários.",
        "Testar o mouse",
        "net.mouse",
    ),
    (
        "audio",
        "Som nos dois lados",
        "Fone ou caixa com canais trocados atrapalha a noção de direção nos jogos.",
        "Testar o som",
        "net.audio",
    ),
    (
        "microphone",
        "Microfone",
        "O Windows pode escolher o microfone errado depois da formatação.",
        "Testar o microfone",
        "net.audio",
    ),
    (
        "gamepad",
        "Controle",
        "Mostra folga nos analógicos (drift) e botões com defeito.",
        "Testar o controle",
        "net.gamepad",
    ),
];

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Args {
    force: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    steps: Vec<Step>,
    notebook: bool,
    /// Ajustes aplicados pelo assistente que ainda podem ser desfeitos.
    changes: usize,
}

pub fn status(ctx: &Arc<Ctx>, a: Args) -> Res<Status> {
    let audit = overview::run_audit(ctx, a.force)?;
    let marks = store(ctx).marks;
    let mut steps: Vec<Step> = audit.findings.iter().filter_map(from_finding).collect();
    steps.extend([Tweak::WindowedOptimizations, Tweak::DisableMouseAccel].into_iter().filter_map(from_tweak));
    steps.extend(rebar(ctx));
    steps.extend(MANUAL.iter().map(|(id, title, why, label, tab)| {
        let ts = marks.get(*id).copied();
        Step {
            id: (*id).into(),
            group: if *id == "pixels" { Group::Screen } else { Group::Devices },
            title: (*title).into(),
            why: (*why).into(),
            state: if ts.is_some() { State::Done } else { State::Todo },
            found: if ts.is_some() { "Conferido por você" } else { "Ainda não conferido" }.into(),
            action: Action::tab(label, tab),
            manual: true,
            ts,
        }
    }));
    steps.push(thermal(&stress::history(ctx, ())?));
    steps.sort_by_key(|s| s.group as u8);
    Ok(Status { steps, notebook: power::status().has_battery, changes: ctx.rollback.active_of(MODULE).len() })
}

/// Só os achados que fazem parte da configuração de um PC novo.
fn from_finding(f: &Finding) -> Option<Step> {
    let group = match f.id.split('.').next()? {
        "monitor" => Group::Screen,
        "tweak" | "power" => Group::Performance,
        "ram" if f.id != "ram.usage" => Group::Bios,
        "pcie" => Group::Bios,
        "drivers" => Group::Drivers,
        _ => return None,
    };
    Some(Step {
        id: f.id.clone(),
        group,
        title: f.title.clone(),
        why: f.impact.clone(),
        state: match f.severity {
            Severity::Ok => State::Done,
            Severity::Unknown => State::Unknown,
            _ => State::Todo,
        },
        found: f.summary.clone(),
        action: f.action.clone(),
        manual: false,
        ts: None,
    })
}

fn from_tweak(t: Tweak) -> Option<Step> {
    let on = t.is_on().ok()?;
    let id = serde_json::to_value(t).ok()?.as_str()?.to_string();
    let (ok, todo) = match t {
        Tweak::DisableMouseAccel => ("Aceleração do mouse desativada", "Aceleração do mouse ativa"),
        _ => ("Otimizações para jogos em janela", "Otimizações para jogos em janela desativadas"),
    };
    Some(Step {
        group: if t == Tweak::DisableMouseAccel { Group::Screen } else { Group::Performance },
        title: if on { ok } else { todo }.into(),
        why: t.detail().into(),
        state: if on { State::Done } else { State::Todo },
        found: if on { "Como recomendado para jogos" } else { "Configuração padrão do Windows" }.into(),
        action: (!on)
            .then(|| {
                Action::fix(if t == Tweak::DisableMouseAccel { "Desativar" } else { "Ativar" }, format!("tweak:{id}"))
            })
            .flatten(),
        id: format!("tweak.{id}"),
        manual: false,
        ts: None,
    })
}

fn rebar(ctx: &Arc<Ctx>) -> Vec<Step> {
    gpu::sheets(ctx, false)
        .into_iter()
        .filter(|g| !g.integrated)
        .filter_map(|g| {
            let on = g.rebar?;
            Some(Step {
                id: format!("rebar.{}", g.id),
                group: Group::Bios,
                title: if on { "Resizable BAR ativo" } else { "Resizable BAR desativado" }.into(),
                why: "Deixa a CPU acessar toda a memória da placa de vídeo de uma vez. O ganho médio é de poucos %, \
                      maior em alguns jogos."
                    .into(),
                state: if on { State::Done } else { State::Todo },
                found: g.name,
                action: (!on).then(|| Action::tab("Ver guia de BIOS", "bench.bios")).flatten(),
                manual: false,
                ts: None,
            })
        })
        .collect()
}

/// O último teste completo de CPU com pelo menos dois minutos.
fn thermal(history: &[stress::Entry]) -> Step {
    let last =
        history.iter().find(|e| e.cpu && (e.end.outcome == Outcome::Failed || e.elapsed + 1.0 >= f64::from(THERMAL)));
    let mut s = Step {
        id: "thermal".into(),
        group: Group::Thermal,
        title: "Validação térmica de 2 minutos".into(),
        why: "CPU e placa de vídeo no máximo ao mesmo tempo. Mostra na hora um cooler mal encaixado ou sem pasta \
              térmica."
            .into(),
        state: State::Todo,
        found: "Ainda não foi feita neste PC".into(),
        action: None,
        manual: false,
        ts: last.map(|e| e.ts),
    };
    if let Some(e) = last {
        let t = |n: &str, v: Option<f64>| v.map(|v| format!("{n} até {v:.0} °C"));
        let temps: Vec<String> = [t("CPU", e.peak.cpu_temp), t("GPU", e.peak.gpu_temp)].into_iter().flatten().collect();
        s.state = if e.end.outcome == Outcome::Failed { State::Todo } else { State::Done };
        s.found = if temps.is_empty() { e.end.title.clone() } else { format!("{}. {}", e.end.title, temps.join(", ")) };
    }
    s
}

#[derive(Deserialize)]
pub struct ApplyArgs {
    /// Alvos no formato da auditoria, ex.: `tweak:game_mode`.
    targets: Vec<String>,
}

#[derive(Serialize)]
pub struct Failure {
    target: String,
    message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    changed: usize,
    needs_reboot: bool,
    failed: Vec<Failure>,
}

/// Aplica várias correções. A falha de uma não impede as outras.
pub fn apply(ctx: &Arc<Ctx>, a: ApplyArgs) -> Res<Applied> {
    let mut out = Applied { changed: 0, needs_reboot: false, failed: vec![] };
    for target in a.targets {
        // A frequência da tela tem uma confirmação própria, com volta automática.
        if !target.starts_with("tweak:") {
            return Err(ApiError::invalid("Correção desconhecida"));
        }
        match overview::apply_fix(ctx, MODULE, &target) {
            Ok(r) => {
                out.changed += r.changed;
                out.needs_reboot |= r.needs_reboot && r.changed > 0;
            }
            Err(e) => out.failed.push(Failure { target, message: e.message }),
        }
    }
    Ok(out)
}

pub fn undo(ctx: &Arc<Ctx>, _: ()) -> Res<usize> {
    let (n, errors) = ctx.rollback.revert_all(Some(MODULE));
    overview::forget();
    errors.into_iter().next().map_or(Ok(n), |e| Err(ApiError::new(e)))
}

#[derive(Deserialize)]
pub struct MarkArgs {
    id: String,
    done: bool,
}

pub fn mark(ctx: &Arc<Ctx>, a: MarkArgs) -> Res<()> {
    if !MANUAL.iter().any(|m| m.0 == a.id) {
        return Err(ApiError::invalid("Teste desconhecido"));
    }
    let _g = LOCK.lock();
    let mut s = store(ctx);
    if a.done {
        s.marks.insert(a.id, now_ms());
    } else {
        s.marks.remove(&a.id);
    }
    write_json(&ctx.paths.file(FILE), &s)?;
    Ok(())
}

/// Dois minutos de CPU e GPU juntas. O andamento sai em `stress.status`.
pub fn validate(ctx: &Arc<Ctx>, _: ()) -> Res<()> {
    let notebook = power::status().has_battery;
    let gpu = ctx.hub.gpus.lock().adapters.iter().any(|a| !a.integrated);
    stress::start(
        ctx,
        stress::StartArgs {
            cpu: true,
            gpu,
            kind: Kind::default(),
            threads: 0,
            seconds: THERMAL,
            // CPUs de notebook trabalham perto de 95 °C por projeto; ali o corte só pega o que passar disso.
            cpu_limit: if notebook { 101.0 } else { 95.0 },
            gpu_limit: 90.0,
            allow_blind: true,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::outcome::End;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::sys::tweaks;

    #[test]
    fn marca_testes_manuais_e_guarda_em_disco() {
        let ctx = Ctx::new(Paths::at(temp_dir("assistente")));
        mark(&ctx, MarkArgs { id: "audio".into(), done: true }).unwrap();
        let s = status(&ctx, Args::default()).unwrap();
        let find = |id: &str| s.steps.iter().find(|x| x.id == id).unwrap();
        assert_eq!((find("audio").state, find("keyboard").state), (State::Done, State::Todo));
        assert!(find("audio").ts.is_some());
        assert_eq!(find("thermal").state, State::Todo);
        // Os grupos saem na ordem em que a pessoa deve seguir.
        assert!(s.steps.windows(2).all(|w| w[0].group as u8 <= w[1].group as u8));
        assert!(mark(&ctx, MarkArgs { id: "x".into(), done: true }).is_err());
    }

    #[test]
    fn aplica_e_desfaz_em_nome_do_assistente() {
        let _g = tweaks::TEST.lock();
        let ctx = Ctx::new(Paths::at(temp_dir("assistente2")));
        let t = Tweak::WindowedOptimizations;
        let before = t.is_on().unwrap();
        // O preparo tem registro próprio: no mesmo histórico, voltar ao valor de fábrica encerraria a alteração.
        let prep = Ctx::new(Paths::at(temp_dir("assistente-preparo")));
        t.set(&prep.rollback, "preparo", false).unwrap();
        let r = apply(&ctx, ApplyArgs { targets: vec!["tweak:windowed_optimizations".into()] }).unwrap();
        assert!(r.failed.is_empty() && t.is_on().unwrap());
        assert_eq!(ctx.rollback.active_of(MODULE).len(), 1);
        undo(&ctx, ()).unwrap();
        assert!(!t.is_on().unwrap() && ctx.rollback.active_of(MODULE).is_empty());
        prep.rollback.revert_all(None);
        assert_eq!(t.is_on().unwrap(), before);
        assert!(apply(&ctx, ApplyArgs { targets: vec!["display:x".into()] }).is_err());
    }

    #[test]
    fn validacao_termica_usa_o_ultimo_teste_completo() {
        let e = |elapsed, outcome, temp| stress::Entry {
            ts: 5,
            cpu: true,
            gpu: true,
            kind: Kind::default(),
            planned: 120,
            elapsed,
            peak: stress::Peak { cpu_temp: Some(temp), gpu_temp: Some(70.0), ..Default::default() },
            end: End::new(outcome, "Teste concluído", ""),
        };
        // Interrompido no começo não conta.
        assert_eq!(thermal(&[e(10.0, Outcome::Stopped, 60.0)]).state, State::Todo);
        let s = thermal(&[e(10.0, Outcome::Stopped, 60.0), e(120.0, Outcome::Passed, 88.4)]);
        assert_eq!((s.state, s.found.as_str()), (State::Done, "Teste concluído. CPU até 88 °C, GPU até 70 °C"));
        // Um corte térmico precisa de atenção mesmo que tenha sido rápido.
        assert_eq!(thermal(&[e(12.0, Outcome::Failed, 101.0)]).state, State::Todo);
    }
}
