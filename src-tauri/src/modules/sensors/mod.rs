//! Table of sensors with minimum, maximum and a short history.

use crate::core::providers::ProviderStatus;
use crate::core::telemetry::{SensorRow, Trail};
use crate::core::{Ctx, Res};
use serde::Deserialize;
use std::sync::Arc;

pub fn list(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<SensorRow>> {
    ctx.hub.gpus.lock().look_closely();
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

/// One series per requested sensor, from oldest to newest.
pub fn history(ctx: &Arc<Ctx>, a: HistoryArgs) -> Res<Trail> {
    Ok(ctx.hub.table.lock().history(&a.ids[..a.ids.len().min(16)]))
}

pub fn providers(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<ProviderStatus>> {
    Ok(ctx.hub.statuses())
}
