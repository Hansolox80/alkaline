//! Limite de energia (ou de clock) da placa de vídeo.
//!
//! O driver esquece o limite quando o PC reinicia. Com "manter", o alkaline aplica de novo ao abrir em modo completo.

use crate::core::gpuctl::{self, GpuCtl, Preset, Unit};
use crate::core::paths::{read_json, write_json};
use crate::core::rollback::{Change, Entry};
use crate::core::{ApiError, Ctx, Res};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

const MODULE: &str = "tuning";
const FILE: &str = "tuning.json";
/// Na inicialização do Windows, o driver da placa pode demorar a responder.
const SETTLE: Duration = Duration::from_secs(8);

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    /// Limites que devem voltar a valer depois de reiniciar, por placa.
    keep: BTreeMap<String, Kept>,
}

/// A unidade acompanha o valor: um driver novo pode passar a recusar watts, e 120 W não podem virar 120 MHz.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Kept {
    value: f64,
    unit: Unit,
}

static LOCK: Mutex<()> = Mutex::new(());

fn store(ctx: &Ctx) -> Store {
    read_json(&ctx.paths.file(FILE)).unwrap_or_default()
}

#[derive(Serialize)]
pub struct Level {
    id: Preset,
    /// Valor na unidade da placa. No padrão, o próprio valor de fábrica.
    value: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    #[serde(flatten)]
    ctl: GpuCtl,
    levels: Vec<Level>,
    /// O limite em vigor foi aplicado por esta tela.
    changed: bool,
    keep: bool,
    /// Quem controla o limite agora, quando não é esta tela.
    held_by: Option<&'static str>,
}

fn holder(module: &str) -> Option<&'static str> {
    match module {
        "eco" => Some("O Modo Eco está controlando este limite."),
        "profiles" => Some("O perfil do jogo aberto está controlando este limite."),
        _ => None,
    }
}

/// Alteração mais nova, ainda em vigor, no limite desta placa.
fn latest(ctx: &Ctx, key: &str) -> Option<Entry> {
    ctx.rollback
        .list()
        .into_iter()
        .find(|e| e.is_active() && matches!(&e.change, Change::GpuLimit { gpu, .. } if gpu == key))
}

/// Consulta as placas. Em notebooks híbridos isso acorda a GPU dedicada, por isso só acontece com a tela aberta.
pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Row>> {
    let keep = store(ctx).keep;
    Ok(gpuctl::list()?
        .into_iter()
        .map(|ctl| {
            let top = latest(ctx, &ctl.key);
            let levels = ctl.limit.as_ref().map_or_else(Vec::new, |l| {
                let mut v: Vec<Level> = Preset::ALL
                    .into_iter()
                    .filter(|p| *p == Preset::Standard || p.value(l).is_some())
                    .map(|id| Level { id, value: id.value(l).unwrap_or(l.default) })
                    .collect();
                // Em placas com faixa curta, dois níveis podem cair no mesmo valor.
                v.dedup_by_key(|x| x.value);
                v
            });
            Row {
                levels,
                changed: top.as_ref().is_some_and(|e| e.module == MODULE),
                held_by: top.as_ref().and_then(|e| holder(&e.module)),
                keep: keep.contains_key(&ctl.key),
                ctl,
            }
        })
        .collect())
}

#[derive(Deserialize)]
pub struct SetArgs {
    gpu: String,
    /// `None` devolve o padrão da placa.
    value: Option<f64>,
    /// Unidade do limite mostrado na tela.
    unit: Unit,
    /// Aplicar de novo depois de reiniciar o PC.
    #[serde(default)]
    keep: bool,
}

pub fn set(ctx: &Arc<Ctx>, a: SetArgs) -> Res<Vec<Row>> {
    ctx.require_admin("Mudar o limite da placa de vídeo")?;
    let _g = LOCK.lock();
    if let Some(why) = latest(ctx, &a.gpu).and_then(|e| holder(&e.module)) {
        return Err(ApiError::invalid(why));
    }
    let applied = apply(ctx, &a.gpu, a.value.map(|value| Kept { value, unit: a.unit }))?;
    let mut s = store(ctx);
    match applied.filter(|_| a.keep) {
        Some(v) => s.keep.insert(a.gpu, v),
        None => s.keep.remove(&a.gpu),
    };
    write_json(&ctx.paths.file(FILE), &s)?;
    status(ctx, ())
}

/// Troca o limite partindo sempre do original, para o histórico ter uma só linha por placa.
fn apply(ctx: &Ctx, key: &str, want: Option<Kept>) -> Res<Option<Kept>> {
    let g = gpuctl::find(key)?;
    let l = g.limit.ok_or_else(|| ApiError::unsupported(g.note.unwrap_or_default()))?;
    if want.is_some_and(|w| w.unit != l.unit) {
        return Err(ApiError::invalid("O controle desta placa mudou de unidade. Escolha o limite de novo."));
    }
    let v = want.map(|w| l.fit(w.value)).filter(|v| (v - l.default).abs() >= l.step / 2.0);
    let ours = |e: &Entry| e.module == MODULE && matches!(&e.change, Change::GpuLimit { gpu, .. } if gpu == key);
    if let (_, Some(e)) = {
        let (n, errors) = ctx.rollback.revert_where(ours);
        (n, errors.into_iter().next())
    } {
        return Err(ApiError::new(e));
    }
    let title = match v {
        Some(v) => format!("{} limitada a {}", g.name, l.show(v)),
        None => format!("{} no limite de fábrica", g.name),
    };
    ctx.rollback.apply(MODULE, &title, Change::gpu_limit(key, v)?)?;
    Ok(v.map(|value| Kept { value, unit: l.unit }))
}

/// Reaplica os limites que a pessoa pediu para manter.
pub fn start(ctx: &Arc<Ctx>) {
    // Do mais antigo para o mais novo: vale o último limite aplicado em cada placa.
    for e in ctx.rollback.list().into_iter().rev().filter(Entry::is_active) {
        if let Change::GpuLimit { gpu, after, unit: Unit::Mhz, .. } = e.change {
            gpuctl::remember_clock(&gpu, after);
        }
    }
    let keep = store(ctx).keep;
    if !ctx.elevated || keep.is_empty() {
        return;
    }
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new().name("limite-gpu".into()).spawn(move || {
        std::thread::sleep(SETTLE);
        let _g = LOCK.lock();
        for (gpu, k) in keep {
            if latest(&ctx, &gpu).is_none() {
                if k.unit == Unit::Mhz {
                    gpuctl::remember_clock(&gpu, None);
                }
                if let Err(e) = apply(&ctx, &gpu, Some(k)) {
                    eprintln!("alkaline: o limite de {gpu} não voltou: {e}");
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};

    #[test]
    fn sem_controle_nao_ha_niveis_e_o_ajuste_falha_com_clareza() {
        let ctx = Ctx::new(Paths::at(temp_dir("tuning")));
        assert!(status(&ctx, ())
            .unwrap()
            .iter()
            .all(|r| r.ctl.limit.is_some() || (r.levels.is_empty() && r.ctl.note.is_some())));
        let args = SetArgs { gpu: "10de:0000@9".into(), value: Some(100.0), unit: Unit::Watts, keep: true };
        let e = set(&ctx, args);
        assert!(e.is_err());
        assert!(store(&ctx).keep.is_empty(), "uma falha não pode ficar gravada para a próxima abertura");
    }
}
