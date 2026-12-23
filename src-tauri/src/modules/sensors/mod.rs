//! Tabela de sensores com mínimo, máximo e histórico curto.

use crate::core::providers::ProviderStatus;
use crate::core::telemetry::SensorRow;
use crate::core::{Ctx, Res};
use serde::Deserialize;
use std::sync::Arc;

pub fn list(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<SensorRow>> {
    Ok(ctx.hub.table.lock().list())
}

pub fn reset(ctx: &Arc<Ctx>, _: ()) -> Res<()> {
    ctx.hub.table.lock().reset();
    Ok(())
}

#[derive(Deserialize)]
pub struct HistoryArgs {
    ids: Vec<String>,
}

/// Uma série por sensor pedido, do mais antigo ao mais recente.
pub fn history(ctx: &Arc<Ctx>, a: HistoryArgs) -> Res<Vec<Vec<Option<f32>>>> {
    let t = ctx.hub.table.lock();
    Ok(a.ids.iter().take(16).map(|id| t.history(id)).collect())
}

pub fn providers(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<ProviderStatus>> {
    Ok(ctx.hub.statuses())
}
