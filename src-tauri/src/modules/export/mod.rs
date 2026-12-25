//! Complete report. The backend gathers (and anonymizes) the data; the interface builds the HTML and the PNG card.

use crate::core::anonymize::{self, Identity};
use crate::core::branding::brand;
use crate::core::dialogs::{pick, Pick};
use crate::core::win::now_ms;
use crate::core::{b64, ApiError, Ctx, Res};
use crate::i18n::msg;
use crate::modules::{ai, disks, energy, gpu, overview, sensors, system};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
pub struct ReportArgs {
    #[serde(default)]
    anonymize: bool,
}

pub fn report(ctx: &Arc<Ctx>, a: ReportArgs) -> Res<Value> {
    let mut v = json!({
        "brand": brand(),
        "generatedMs": now_ms(),
        "anonymized": a.anonymize,
        "elevated": ctx.elevated,
        "system": part(system::info(ctx, ())),
        "buses": part(system::buses(ctx, ())),
        "gpus": part(gpu::list(ctx, ())),
        "disks": part(disks::list(ctx, Default::default())),
        "energy": part(energy::status(ctx, ())),
        "sensors": part(sensors::list(ctx, ())),
        "audit": part(overview::audit(ctx, Default::default())),
        "ai": part(ai::report(ctx)),
    });
    if a.anonymize {
        anonymize::apply(&mut v, &Identity::current());
    }
    Ok(v)
}

/// A section that fails becomes the explanation of the error, without bringing the whole report down.
fn part<T: Serialize>(r: Res<T>) -> Value {
    match r {
        Ok(v) => serde_json::to_value(v).unwrap_or(Value::Null),
        Err(e) => json!({ "error": e.message }),
    }
}

#[derive(Deserialize)]
pub struct SaveArgs {
    /// "html", "json", "png", "csv", "txt" or "md"
    ext: String,
    name: String,
    /// Text, or base64 when `ext` is "png".
    data: String,
}

#[derive(Serialize)]
pub struct Saved {
    /// `None` when the person cancels the dialog.
    path: Option<String>,
}

pub fn save(_: &Arc<Ctx>, a: SaveArgs) -> Res<Saved> {
    if !["html", "json", "png", "csv", "txt", "md"].contains(&a.ext.as_str()) {
        return Err(ApiError::invalid(msg::export_bad_format()));
    }
    let bytes = if a.ext == "png" {
        b64::decode(&a.data).ok_or_else(|| ApiError::invalid(msg::export_bad_image()))?
    } else {
        a.data.into_bytes()
    };
    let name: String = a.name.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) { '-' } else { c }).collect();
    let Some(p) = pick(Pick::Save { default_name: format!("{name}.{}", a.ext), ext: a.ext })? else {
        return Ok(Saved { path: None });
    };
    std::fs::write(&p, bytes)?;
    Ok(Saved { path: Some(p.to_string_lossy().into_owned()) })
}
