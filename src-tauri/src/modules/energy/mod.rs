//! Power draw, estimated cost and battery health.

use crate::core::providers::battery::Battery;
use crate::core::providers::Kind;
use crate::core::telemetry::{charging_w, Power, Snapshot};
use crate::core::{Ctx, Res, SensorValue};
use crate::i18n::{msg, Text};
use serde::Serialize;
use std::sync::Arc;

#[derive(Serialize)]
pub struct Component {
    pub name: Text,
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
        components: components(&s, &batteries),
        rails,
        batteries,
        base_watts: cfg.base_watts(),
        base_auto: cfg.other_watts.is_none(),
    })
}

/// What has a meter. The draw of integrated graphics is already in the one of the CPU.
fn components(s: &Snapshot, batteries: &[Battery]) -> Vec<Component> {
    let mut out = vec![Component { name: Text::plain(&*s.cpu.name), watts: s.cpu.power_w.clone() }];
    let cards = s.gpus.iter().filter(|g| !g.integrated);
    out.extend(cards.map(|g| Component {
        name: if g.chip_only { msg::energy_only_chip(&*g.name) } else { Text::plain(&*g.name) },
        watts: g.power_w.clone(),
    }));
    let charging = charging_w(batteries);
    if charging > 0.0 {
        out.push(Component { name: msg::energy_charging(), watts: SensorValue::of(charging) });
    }
    out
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
    fn the_measured_parts_add_up_to_what_was_measured() {
        use crate::core::providers::gpu::GpuLive;
        use crate::core::telemetry::estimate_power;
        let gpu = |integrated, w| GpuLive { integrated, power_w: SensorValue::of(w), ..GpuLive::for_test() };
        let mut s = Snapshot { gpus: vec![gpu(true, 9.0), gpu(false, 60.0)], on_ac: Some(true), ..Default::default() };
        s.cpu.power_w = SensorValue::of(35.0);
        let battery = [Battery { rate_w: SensorValue::of(20.0), ..Default::default() }];
        let parts = components(&s, &battery);
        assert_eq!(parts.len(), 3, "the integrated graphics are inside the CPU");
        let sum: f64 = parts.iter().filter_map(|c| c.watts.get()).sum();
        assert_eq!(estimate_power(&s, &battery, &Default::default()).measured_w, SensorValue::of(sum));
        assert_eq!(components(&s, &[]).len(), 2);
        assert_eq!(components(&s, &[])[1].name, Text::plain("Test GPU"));
        s.gpus[1].chip_only = true;
        assert_eq!(components(&s, &[])[1].name, msg::energy_only_chip("Test GPU"));
    }

    #[test]
    fn power_supply_rails() {
        assert!(is_rail("+12V") && is_rail("+3.3V") && is_rail("3,3 V") && is_rail("5V"));
        assert!(!is_rail("Vcore") && !is_rail("VID 12") && !is_rail("Voltage"));
    }
}
