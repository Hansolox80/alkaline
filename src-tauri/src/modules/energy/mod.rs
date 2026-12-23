//! Power draw, estimated cost and battery health.

use crate::core::providers::battery::Battery;
use crate::core::providers::Kind;
use crate::core::telemetry::Power;
use crate::core::{Ctx, Res, SensorValue};
use crate::i18n::Text;
use serde::Serialize;
use std::sync::Arc;

#[derive(Serialize)]
pub struct Component {
    pub name: String,
    pub watts: SensorValue,
}

#[derive(Serialize)]
pub struct Rail {
    pub name: Text,
    pub volts: SensorValue,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Energy {
    pub has_battery: bool,
    pub on_ac: Option<bool>,
    pub power: Power,
    pub components: Vec<Component>,
    /// Power supply voltages (12 V, 5 V, 3.3 V), when the motherboard exposes them.
    pub rails: Vec<Rail>,
    pub batteries: Vec<Battery>,
    /// Power assumed for the parts without a meter, in W.
    pub base_watts: f64,
    pub base_auto: bool,
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Energy> {
    let s = ctx.hub.latest();
    let batteries = ctx.hub.batteries();
    let cfg = ctx.config();
    let mut components = vec![Component { name: s.cpu.name.clone(), watts: s.cpu.power_w.clone() }];
    components.extend(s.gpus.iter().map(|g| Component { name: g.name.clone(), watts: g.power_w.clone() }));
    let rails = ctx
        .hub
        .table
        .lock()
        .list()
        .into_iter()
        .filter(|r| r.reading.kind == Kind::Voltage && is_rail(&r.reading.name.to_string()))
        .map(|r| Rail { name: r.reading.name, volts: r.reading.value })
        .collect();
    Ok(Energy {
        has_battery: !batteries.is_empty() || s.battery_percent.is_some(),
        on_ac: s.on_ac,
        power: s.power.clone(),
        components,
        rails,
        batteries,
        base_watts: cfg.base_watts(),
        base_auto: cfg.other_watts.is_none(),
    })
}

/// Recognizes the main rails in the names given by the sensor ("+12V", "+5V", "3VCC").
fn is_rail(n: &str) -> bool {
    let n = n.to_uppercase().replace([' ', '+'], "").replace(',', ".");
    ["12V", "5V", "3.3V", "3VCC", "AVCC3", "5VSB", "3VSB"].iter().any(|k| n == *k || n.starts_with(&format!("{k}(")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_supply_rails() {
        assert!(is_rail("+12V") && is_rail("+3.3V") && is_rail("3,3 V") && is_rail("5V"));
        assert!(!is_rail("Vcore") && !is_rail("VID 12") && !is_rail("Voltage"));
    }
}
