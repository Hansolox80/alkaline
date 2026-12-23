//! Limite de energia (ou de clock) da placa de vídeo.
//!
//! O driver esquece o limite quando o PC reinicia. Com "manter", o alkaline aplica de novo ao abrir em modo completo.

use crate::core::gpuctl::{self, GpuCtl, Preset};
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
    keep: BTreeMap<String, f64>,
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
    let v = apply(ctx, &a.gpu, a.value)?;
    let mut s = store(ctx);
    match v.filter(|_| a.keep) {
        Some(v) => s.keep.insert(a.gpu, v),
        None => s.keep.remove(&a.gpu),
    };
    write_json(&ctx.paths.file(FILE), &s)?;
    status(ctx, ())
}

/// Troca o limite partindo sempre do original, para o histórico ter uma só linha por placa.
fn apply(ctx: &Ctx, key: &str, value: Option<f64>) -> Res<Option<f64>> {
    let g = gpuctl::find(key)?;
    let l = g.limit.ok_or_else(|| ApiError::unsupported(g.note.unwrap_or_default()))?;
    let v = value.map(|v| l.fit(v)).filter(|v| (v - l.default).abs() >= l.step / 2.0);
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
    Ok(v)
}

/// Reaplica os limites que a pessoa pediu para manter.
pub fn start(ctx: &Arc<Ctx>) {
    // O driver não conta qual é o limite de clock em vigor; o histórico conta.
    let mut seen = vec![];
    for e in ctx.rollback.list().into_iter().filter(Entry::is_active) {
        if let Change::GpuLimit { gpu, after: Some(v), .. } = e.change {
            if !seen.contains(&gpu) {
                gpuctl::remember_clock(&gpu, v);
                seen.push(gpu);
            }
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
        for (gpu, v) in keep {
            if latest(&ctx, &gpu).is_none() {
                if let Err(e) = apply(&ctx, &gpu, Some(v)) {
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
        let e = set(&ctx, SetArgs { gpu: "10de:0000@9".into(), value: Some(100.0), keep: true });
        assert!(e.is_err());
        assert!(store(&ctx).keep.is_empty(), "uma falha não pode ficar gravada para a próxima abertura");
    }
}
