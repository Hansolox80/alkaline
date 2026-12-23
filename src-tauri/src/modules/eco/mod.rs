//! Modo Eco: limita o clock da CPU pelo plano de energia e o consumo da GPU pelo driver. Desligar devolve tudo.

use crate::core::gpuctl;
use crate::core::paths::{read_json, write_json};
use crate::core::rollback::Change;
use crate::core::sys::power::{self, PROC_MAX_STATES, SUB_PROCESSOR};
use crate::core::win::{boot_id, boot_time_ms, now_ms};
use crate::core::{ApiError, Ctx, Res};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const MODULE: &str = "eco";
const FILE: &str = "eco.json";
const SETTLE: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Light,
    #[default]
    Quiet,
    Minimum,
}

impl Level {
    /// Estado máximo do processador, em %. Abaixo de 100 o turbo já não é usado.
    fn cpu(self) -> u32 {
        match self {
            Self::Light => 99,
            Self::Quiet => 80,
            Self::Minimum => 50,
        }
    }
    /// Fração do consumo de fábrica da placa de vídeo.
    fn gpu(self) -> f64 {
        match self {
            Self::Light => 0.85,
            Self::Quiet => 0.7,
            Self::Minimum => 0.5,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    on: bool,
    level: Level,
    since: u64,
    /// Alterações registradas no histórico. Vazio = o PC já estava dentro dos limites do nível.
    entries: Vec<u64>,
    /// Plano de energia em que o limite foi aplicado.
    plan: String,
    /// Por que uma placa ficou de fora. O limite da CPU vale mesmo assim.
    gpu_error: Option<String>,
}

static LOCK: Mutex<()> = Mutex::new(());
/// O menu da bandeja consulta o estado a cada segundo; o disco só é lido na primeira vez.
static CACHE: Mutex<Option<(PathBuf, Store)>> = Mutex::new(None);

fn read(ctx: &Ctx) -> Store {
    let path = ctx.paths.file(FILE);
    let mut c = CACHE.lock();
    match c.as_ref() {
        Some((p, s)) if *p == path => s.clone(),
        _ => {
            let s: Store = read_json(&path).unwrap_or_default();
            *c = Some((path, s.clone()));
            s
        }
    }
}

fn write(ctx: &Ctx, s: &Store) -> Res<()> {
    let path = ctx.paths.file(FILE);
    write_json(&path, s).map_err(|e| ApiError::from(e).context("O Modo Eco não foi salvo"))?;
    *CACHE.lock() = Some((path, s.clone()));
    Ok(())
}

/// Também vale desfazer pelo histórico: sem alterações ativas, o modo está desligado.
fn is_active(ctx: &Ctx, s: &Store) -> bool {
    s.on && (s.entries.is_empty() || !ctx.rollback.active_of(MODULE).is_empty())
}

pub fn is_on(ctx: &Ctx) -> bool {
    is_active(ctx, &read(ctx))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cut {
    level: Level,
    cpu_percent: u32,
    gpu_percent: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limited {
    name: String,
    /// Limite pedido pelo Modo Eco, já com a unidade.
    value: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    on: bool,
    level: Level,
    since: Option<u64>,
    levels: Vec<Cut>,
    /// Estado máximo do processador em vigor agora: (tomada, bateria), em %.
    cpu: Option<(u32, u32)>,
    /// O plano de energia mudou depois que o modo foi ligado; o limite da CPU ficou no plano anterior.
    other_plan: bool,
    /// Placas limitadas pelo modo.
    gpus: Vec<Limited>,
    /// O limite da GPU exige o modo completo do alkaline.
    gpu_needs_admin: bool,
    gpu_error: Option<String>,
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let s = read(ctx);
    let on = is_active(ctx, &s);
    let plan = power::active().unwrap_or_default();
    let cpu = power::read_setting(&plan, SUB_PROCESSOR, power::PROC_MAX_STATE).ok();
    let gpus = ctx.rollback.active_of(MODULE).into_iter().filter_map(|e| match e.change {
        // O título guarda o valor com a unidade certa sem precisar acordar a placa.
        Change::GpuLimit { name, .. } => {
            Some(Limited { name, value: e.title.rsplit_once(" até ").map(|x| x.1.to_string()).unwrap_or_default() })
        }
        _ => None,
    });
    Ok(Status {
        level: s.level,
        since: on.then_some(s.since),
        levels: [Level::Light, Level::Quiet, Level::Minimum]
            .map(|level| Cut { level, cpu_percent: level.cpu(), gpu_percent: (level.gpu() * 100.0).round() as u32 })
            .into(),
        cpu,
        other_plan: on && !s.plan.is_empty() && s.plan != plan,
        gpus: gpus.collect(),
        gpu_needs_admin: !ctx.elevated,
        gpu_error: s.gpu_error.filter(|_| on),
        on,
    })
}

#[derive(Deserialize)]
pub struct SetArgs {
    on: bool,
    /// Ausente = o último nível usado.
    #[serde(default)]
    level: Option<Level>,
}

pub fn set(ctx: &Arc<Ctx>, a: SetArgs) -> Res<Status> {
    let _g = LOCK.lock();
    let mut s = read(ctx);
    let level = a.level.unwrap_or(s.level);
    // Trocar de nível parte sempre dos valores originais.
    let was_on = is_active(ctx, &s);
    undo(ctx)?;
    let since = if was_on { s.since } else { now_ms() };
    s = Store { level, ..Default::default() };
    if a.on {
        match apply(ctx, level) {
            Ok(done) => s = Store { on: true, level, since, ..done },
            Err(e) => {
                let _ = undo(ctx);
                write(ctx, &s)?;
                return Err(e);
            }
        }
    }
    write(ctx, &s)?;
    status(ctx, ())
}

/// Alterna com o último nível usado. É o que o menu da bandeja chama.
pub fn toggle(ctx: &Arc<Ctx>) -> Res<Status> {
    set(ctx, SetArgs { on: !is_on(ctx), level: None })
}

fn undo(ctx: &Ctx) -> Res<()> {
    match ctx.rollback.revert_all(Some(MODULE)).1.into_iter().next() {
        Some(e) => Err(ApiError::new(e)),
        None => Ok(()),
    }
}

/// Devolve o plano usado e as alterações feitas. Nunca aumenta um limite que já é menor.
fn apply(ctx: &Ctx, level: Level) -> Res<Store> {
    let plan = power::active()?;
    let max = level.cpu();
    let mut s = Store::default();
    for setting in PROC_MAX_STATES {
        let Ok((ac, dc)) = power::read_setting(&plan, SUB_PROCESSOR, setting) else { continue };
        let c = Change::power_setting(&plan, SUB_PROCESSOR, setting, (ac.min(max), dc.min(max)))?;
        s.entries.extend(ctx.rollback.apply(MODULE, &format!("Modo Eco: CPU até {max}%"), c)?);
    }
    s.plan = plan;
    if ctx.elevated {
        limit_gpus(ctx, level, &mut s);
    }
    Ok(s)
}

/// Uma placa que recusa o limite não impede o modo: a CPU e as outras placas continuam limitadas, e a tela avisa.
fn limit_gpus(ctx: &Ctx, level: Level, s: &mut Store) {
    s.gpu_error = None;
    for g in gpuctl::list().unwrap_or_default().into_iter().filter(|g| g.limit.is_some()) {
        let limited = gpuctl::or_by_clock(|| {
            let g = gpuctl::find(&g.key)?;
            let l = g.limit.ok_or_else(|| ApiError::unsupported(g.note.unwrap_or_default()))?;
            let v = l.at(level.gpu()).min(l.current);
            let title = format!("Modo Eco: {} até {}", g.name, l.show(v));
            ctx.rollback.apply(MODULE, &title, Change::gpu_limit(&g.key, Some(v))?)
        });
        match limited {
            Ok(id) => s.entries.extend(id),
            Err(e) => s.gpu_error = Some(format!("A {} não aceitou o limite. {}", g.name, e.message)),
        }
    }
}

/// O limite da CPU sobrevive a reiniciar o PC; o da GPU não. Com o modo ligado, ele volta aqui.
pub fn start(ctx: &Arc<Ctx>) {
    if !ctx.elevated || !needs_gpu(ctx, &read(ctx)) {
        return;
    }
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new().name("modo-eco".into()).spawn(move || {
        std::thread::sleep(SETTLE);
        let _g = LOCK.lock();
        let mut s = read(&ctx);
        if !needs_gpu(&ctx, &s) {
            return;
        }
        let level = s.level;
        limit_gpus(&ctx, level, &mut s);
        let _ = write(&ctx, &s);
    });
}

/// O modo está ligado e a placa de vídeo está sem limite porque o PC reiniciou ou porque faltava o modo completo.
fn needs_gpu(ctx: &Ctx, s: &Store) -> bool {
    let gpu: Vec<_> = ctx
        .rollback
        .list()
        .into_iter()
        .filter(|e| s.entries.contains(&e.id) && matches!(e.change, Change::GpuLimit { .. }))
        .collect();
    // Desfeito antes do último boot = desfeito pela pessoa. Isso é respeitado.
    let boot = boot_time_ms().saturating_sub(60_000);
    let expired =
        !gpu.is_empty() && gpu.iter().all(|e| e.reverted_ts.is_some_and(|t| t >= boot && e.boot != Some(boot_id())));
    s.on && (expired || (gpu.is_empty() && is_active(ctx, s)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};

    #[test]
    fn niveis_ficam_mais_fortes_em_ordem() {
        let l = [Level::Light, Level::Quiet, Level::Minimum];
        assert!(l.windows(2).all(|w| w[0].cpu() > w[1].cpu() && w[0].gpu() > w[1].gpu()));
        // Qualquer nível desliga o turbo.
        assert!(l.iter().all(|l| l.cpu() < 100));
    }

    #[test]
    fn desfazer_pelo_historico_desliga_o_modo() {
        let ctx = Ctx::new(Paths::at(temp_dir("eco")));
        assert!(!is_on(&ctx));
        // O PC já estava dentro do limite: nada a desfazer, mas o modo está ligado.
        write(&ctx, &Store { on: true, ..Default::default() }).unwrap();
        assert!(is_on(&ctx));
        // As alterações registradas não valem mais.
        write(&ctx, &Store { on: true, entries: vec![7], ..Default::default() }).unwrap();
        assert!(!is_on(&ctx));
        let s = status(&ctx, ()).unwrap();
        assert!(!s.on && s.since.is_none() && s.levels.len() == 3);
    }
}
