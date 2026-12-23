//! Auditoria automática de saúde. Módulo agregador: consulta os outros e aponta para as correções.

mod checks;

use crate::core::sys::tweaks::{records_background, Tweak};
use crate::core::sys::{devices, display, power};
use crate::core::{rollback::Change, ApiError, Ctx, Res};
use crate::modules::{disks, gpu, system};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Critical,
    Warn,
    Info,
    /// Sem dados suficientes para julgar. Não altera a pontuação.
    Unknown,
    Ok,
}

impl Severity {
    fn weight(self) -> i32 {
        match self {
            Self::Critical => 20,
            Self::Warn => 8,
            Self::Info => 2,
            Self::Unknown | Self::Ok => 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    pub label: String,
    /// `fix` (aplica com rollback), `tab` (abre uma aba do app) ou `uri` (abre no Windows).
    pub kind: &'static str,
    pub target: String,
    pub needs_admin: bool,
    pub needs_reboot: bool,
}

impl Action {
    pub fn tab(label: &str, tab: &str) -> Option<Self> {
        Some(Self { label: label.into(), kind: "tab", target: tab.into(), needs_admin: false, needs_reboot: false })
    }
    pub fn fix(label: &str, target: String) -> Option<Self> {
        Some(Self { label: label.into(), kind: "fix", target, needs_admin: false, needs_reboot: false })
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Finding {
    pub id: String,
    pub severity: Severity,
    pub title: String,
    pub summary: String,
    /// Por que isso importa para desempenho, estabilidade ou vida útil.
    pub impact: String,
    pub action: Option<Action>,
}

impl Finding {
    fn new(id: impl Into<String>, severity: Severity, title: impl Into<String>, summary: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            severity,
            title: title.into(),
            summary: summary.into(),
            impact: String::new(),
            action: None,
        }
    }
    fn why(mut self, s: &str) -> Self {
        self.impact = s.into();
        self
    }
    fn act(mut self, a: Option<Action>) -> Self {
        self.action = a;
        self
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Audit {
    pub ts: u64,
    pub score: i32,
    pub findings: Vec<Finding>,
}

fn score(f: &[Finding]) -> i32 {
    (100 - f.iter().map(|x| x.severity.weight()).sum::<i32>()).max(0)
}

static LAST: Mutex<Option<Audit>> = Mutex::new(None);

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Args {
    force: bool,
}

pub fn audit(ctx: &Arc<Ctx>, a: Args) -> Res<Audit> {
    run_audit(ctx, a.force)
}

pub fn run_audit(ctx: &Arc<Ctx>, force: bool) -> Res<Audit> {
    let mut last = LAST.lock();
    if let Some(x) = last.as_ref() {
        // Reabrir a tela não precisa repetir consultas de alguns segundos atrás.
        if !force && crate::core::win::now_ms().saturating_sub(x.ts) < 60_000 {
            return Ok(x.clone());
        }
    }
    let r = run(ctx);
    *last = Some(r.clone());
    Ok(r)
}

fn run(ctx: &Arc<Ctx>) -> Audit {
    let (sm, _) = system::static_info();
    let snap = ctx.hub.latest();
    let ps = power::status();
    let notebook = sm.is_portable || ps.has_battery;
    let mut f = vec![];
    f.extend(checks::events(&checks::recent_events()));
    f.extend(checks::ram(sm, notebook));
    f.extend(checks::monitors(&display::monitors()));
    f.extend(checks::pcie(&gpu::sheets(ctx, false), notebook));
    if let Ok(d) = disks::list(ctx, Default::default()) {
        f.extend(checks::volumes(&d.volumes));
        f.extend(checks::disks(&d.disks));
    }
    for t in [Tweak::GameMode, Tweak::Hags, Tweak::DisableGameDvr] {
        // A gravação só custa desempenho quando a captura contínua está ligada, não por estar disponível.
        let on = if t == Tweak::DisableGameDvr { Ok(!records_background()) } else { t.is_on() };
        f.extend(checks::tweak(t, on));
    }
    f.extend(checks::power_plan(&checks::PlanState::read(), notebook));
    f.extend(checks::temperatures(&ctx.hub.history(), notebook));
    f.extend(checks::batteries(&ctx.hub.batteries()));
    f.extend(checks::drivers(&problem_devices()));
    f.extend(checks::ram_pressure(snap.ram.load, snap.ram.total));
    // Mais graves primeiro; a ordem interna de cada nível é preservada.
    f.sort_by_key(|x| x.severity);
    Audit { ts: crate::core::win::now_ms(), score: score(&f), findings: f }
}

fn problem_devices() -> Vec<devices::Device> {
    devices::instance_ids(None, None, true)
        .into_iter()
        .filter_map(|id| {
            let (_, problem) = devices::status(devices::locate(&id, false)?)?;
            // 22 = desativado de propósito; 45 = desconectado.
            (problem != 0 && problem != 22 && problem != 45).then(|| devices::describe(&id)).flatten()
        })
        .collect()
}

#[derive(Deserialize)]
pub struct FixArgs {
    target: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fixed {
    pub changed: usize,
    pub needs_reboot: bool,
}

/// Aplica uma correção de 1 clique. Todas passam pelo rollback.
pub fn fix(ctx: &Arc<Ctx>, a: FixArgs) -> Res<Fixed> {
    apply_fix(ctx, "overview", &a.target)
}

/// `module` é quem aparece no histórico como autor da alteração.
pub fn apply_fix(ctx: &Arc<Ctx>, module: &str, target: &str) -> Res<Fixed> {
    let bad = || ApiError::invalid("Correção desconhecida");
    let (kind, arg) = target.split_once(':').ok_or_else(bad)?;
    let r = match kind {
        "display" => {
            let m = display::monitors().into_iter().find(|m| m.device == arg).ok_or_else(bad)?;
            let mode = display::Mode { hz: m.max_hz, ..m.current };
            let title = format!("{} a {} Hz", m.name, m.max_hz);
            let id = ctx.rollback.apply(module, &title, Change::display(arg, mode)?)?;
            Fixed { changed: id.is_some() as usize, needs_reboot: false }
        }
        "tweak" => {
            let t: Tweak = serde_json::from_value(arg.into()).map_err(|_| bad())?;
            if t.needs_admin() {
                ctx.require_admin("Este ajuste")?;
            }
            Fixed { changed: t.set(&ctx.rollback, module, true)?, needs_reboot: t.needs_reboot() }
        }
        _ => return Err(bad()),
    };
    *LAST.lock() = None;
    Ok(r)
}

/// A próxima auditoria lê tudo de novo.
pub fn forget() {
    *LAST.lock() = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pontuacao_soma_pesos_e_nao_fica_negativa() {
        let f = |s| Finding::new("x", s, "", "");
        assert_eq!(score(&[f(Severity::Ok), f(Severity::Unknown)]), 100);
        assert_eq!(score(&[f(Severity::Critical), f(Severity::Warn), f(Severity::Info)]), 70);
        assert_eq!(score(&vec![f(Severity::Critical); 9]), 0);
    }

    #[test]
    fn graves_vem_primeiro() {
        let mut v = [Severity::Ok, Severity::Unknown, Severity::Info, Severity::Critical, Severity::Warn];
        v.sort();
        assert_eq!(v, [Severity::Critical, Severity::Warn, Severity::Info, Severity::Unknown, Severity::Ok]);
    }
}
