//! Controles das placas de vídeo: limite de energia (ou de clock) e ventoinhas.
//!
//! NVIDIA usa a NVML e AMD a ADLX, ambas carregadas só quando alguém abre uma tela de ajuste.
//! Em muitos notebooks o fabricante bloqueia o limite em watts; ali o controle possível é o de clock.

use super::error::{ApiError, Res};
use super::lease::Leased;
use super::providers::adlx::{Adlx, FanState};
use super::providers::gpu::{enumerate, Adapter, Vendor};
use super::providers::nvml::{clock, Nvml};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    /// Consumo máximo da placa.
    Watts,
    /// Variação sobre o limite de fábrica (AMD).
    Percent,
    /// Clock máximo do núcleo.
    Mhz,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Limit {
    pub unit: Unit,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    /// Valor em vigor.
    pub current: f64,
    pub step: f64,
}

impl Limit {
    /// Valor que corresponde a uma fração do limite de fábrica (0,7 = 70%).
    pub fn at(&self, fraction: f64) -> f64 {
        let v = match self.unit {
            Unit::Watts | Unit::Mhz => self.default * fraction,
            Unit::Percent => (fraction - 1.0) * 100.0,
        };
        self.fit(v)
    }

    /// Encaixa na faixa e no passo aceitos pela placa.
    pub fn fit(&self, v: f64) -> f64 {
        (self.min + ((v - self.min) / self.step).round() * self.step).clamp(self.min, self.max)
    }

    fn is_default(&self) -> bool {
        (self.current - self.default).abs() < self.step.max(1.0) * 0.6
    }

    /// "120 W", "+5%" ou "1470 MHz".
    pub fn show(&self, v: f64) -> String {
        match self.unit {
            Unit::Watts => format!("{v:.0} W"),
            Unit::Percent => format!("{v:+.0}%"),
            Unit::Mhz => format!("{v:.0} MHz"),
        }
    }
}

/// Níveis prontos, iguais na tela de ajuste e nos perfis de jogos.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    Silent,
    Balanced,
    Standard,
    Max,
}

impl Preset {
    pub const ALL: [Self; 4] = [Self::Silent, Self::Balanced, Self::Standard, Self::Max];

    /// `None` = padrão da placa.
    pub fn value(self, l: &Limit) -> Option<f64> {
        match self {
            Self::Silent => Some(l.at(0.7)),
            Self::Balanced => Some(l.at(0.85)),
            Self::Standard => None,
            Self::Max => (l.max > l.default).then_some(l.max),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuCtl {
    /// Continua igual depois de reiniciar o PC.
    pub key: String,
    pub name: String,
    pub vendor: Vendor,
    pub limit: Option<Limit>,
    /// Limite de energia em vigor, quando a placa só permite consultar.
    pub enforced_w: Option<f64>,
    /// Por que o controle, ou parte dele, não está disponível.
    pub note: Option<String>,
}

impl GpuCtl {
    /// Valor fora do padrão que está valendo.
    pub fn applied(&self) -> Option<f64> {
        self.limit.as_ref().filter(|l| !l.is_default()).map(|l| l.current)
    }
}

/// Ventoinha da própria placa de vídeo.
#[derive(Clone, Debug, PartialEq)]
pub struct GpuFan {
    pub gpu: String,
    pub index: u32,
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub percent: Option<f64>,
}

struct Libs {
    adapters: Vec<Adapter>,
    nvml: Option<Nvml>,
    adlx: Option<Adlx>,
}

static LIBS: Leased<Libs> = Leased::new(Duration::from_secs(30));
/// A NVML não informa o limite de clock em vigor; vale o último que o alkaline aplicou.
static CLOCKS: Mutex<Option<HashMap<String, f64>>> = Mutex::new(None);

fn libs() -> Res<Arc<Libs>> {
    LIBS.get(|| {
        let mut adapters = enumerate();
        adapters.retain(|a| !a.integrated && matches!(a.vendor, Vendor::Nvidia | Vendor::Amd));
        let has = |v| adapters.iter().any(|a| a.vendor == v);
        let nvml = has(Vendor::Nvidia).then(Nvml::load).flatten();
        let adlx = has(Vendor::Amd).then(Adlx::load).flatten();
        for a in &mut adapters {
            a.nvml = a.pci.and_then(|p| nvml.as_ref()?.index_by_bus(p.0));
            a.adl = a.instance_id.as_deref().and_then(|i| adlx.as_ref()?.index_of(i));
        }
        Ok(Libs { adapters, nvml, adlx })
    })
}

fn key(a: &Adapter) -> String {
    format!("{:04x}:{:04x}@{}", a.vendor_id, a.device_id, a.pci.map_or(0, |p| p.0))
}

/// Placas dedicadas e o que dá para ajustar em cada uma. Acorda a GPU de notebooks híbridos.
pub fn list() -> Res<Vec<GpuCtl>> {
    let l = libs()?;
    Ok(l.adapters.iter().map(|a| describe(&l, a)).collect())
}

pub fn find(k: &str) -> Res<GpuCtl> {
    list()?.into_iter().find(|g| g.key == k).ok_or_else(missing)
}

fn missing() -> ApiError {
    ApiError::new("Esta placa de vídeo não está mais no PC.")
}

/// Alguns notebooks informam 1 W como mínimo, valor em que a placa quase para. Abaixo de 40% do padrão não há ganho.
fn watts_floor(min: f64, default: f64) -> f64 {
    min.max((default * 0.4).round())
}

fn describe(l: &Libs, a: &Adapter) -> GpuCtl {
    let mut g =
        GpuCtl { key: key(a), name: a.name.clone(), vendor: a.vendor, limit: None, enforced_w: None, note: None };
    if let (Some(n), Some(i)) = (&l.nvml, a.nvml) {
        let p = n.power_limits(i);
        g.enforced_w = n.enforced_limit_w(i);
        let ranged = p.and_then(|p| Some((p, p.range_w.filter(|r| r.1 > r.0)?)));
        if let Some((p, (min, max))) = ranged {
            let default = p.default_w.unwrap_or(max);
            let min = watts_floor(min, default);
            g.limit = Some(Limit { unit: Unit::Watts, min, max, default, current: p.current_w, step: 1.0 });
        } else if let Some(max) = n.max_clock(i, clock::GRAPHICS).filter(|m| *m > 600.0 && n.can_limit_clock()) {
            let current = CLOCKS.lock().as_ref().and_then(|c| c.get(&g.key).copied()).unwrap_or(max);
            g.limit = Some(Limit { unit: Unit::Mhz, min: 300.0, max, default: max, current, step: 15.0 });
            g.note = Some(
                "O fabricante controla o limite em watts desta placa. O alkaline limita o clock, que também reduz \
                 consumo, calor e ruído."
                    .into(),
            );
        } else {
            g.note = Some("O driver não permite ajustar o limite desta placa.".into());
        }
    } else if let (Some(n), Some(i)) = (&l.adlx, a.adl) {
        match n.power_limit(i) {
            Ok((min, max, current, default)) => {
                g.limit = Some(Limit { unit: Unit::Percent, min, max, default, current, step: 1.0 });
            }
            Err(e) => g.note = Some(e.message),
        }
    } else {
        g.note = Some("O driver da placa não respondeu. Reinstale o driver oficial.".into());
    }
    g
}

/// Aplica um limite; `None` devolve o padrão da placa.
pub fn set_limit(k: &str, value: Option<f64>) -> Res<()> {
    let l = libs()?;
    let a = l.adapters.iter().find(|a| key(a) == k).ok_or_else(missing)?;
    let g = describe(&l, a);
    let limit = g.limit.ok_or_else(|| ApiError::unsupported(g.note.unwrap_or_default()))?;
    let v = value.map_or(limit.default, |v| limit.fit(v));
    match (limit.unit, &l.nvml, &l.adlx) {
        (Unit::Watts, Some(n), _) => n.set_power_limit(a.nvml.ok_or_else(missing)?, v),
        (Unit::Percent, _, Some(n)) => n.set_power_limit(a.adl.ok_or_else(missing)?, v),
        (Unit::Mhz, Some(n), _) => {
            let i = a.nvml.ok_or_else(missing)?;
            let full = v >= limit.default;
            if full {
                n.unlock_clocks(i)?;
            } else {
                n.limit_clock(i, v)?;
            }
            let mut c = CLOCKS.lock();
            let c = c.get_or_insert_default();
            if full {
                c.remove(k);
            } else {
                c.insert(k.into(), v);
            }
            Ok(())
        }
        _ => Err(missing()),
    }
}

/// Informa o clock que já estava limitado quando o app abriu (o driver não conta).
pub fn remember_clock(k: &str, mhz: f64) {
    CLOCKS.lock().get_or_insert_default().insert(k.into(), mhz);
}

pub fn fans() -> Res<Vec<GpuFan>> {
    let l = libs()?;
    let mut out = vec![];
    for a in &l.adapters {
        if let (Some(n), Some(i)) = (&l.nvml, a.nvml) {
            let count = if n.can_set_fan() { n.fan_count(i) } else { 0 };
            for f in 0..count {
                let (min, max) = n.fan_range(i).unwrap_or((0.0, 100.0));
                out.push(GpuFan {
                    gpu: key(a),
                    index: f,
                    name: if count > 1 { format!("{} · ventoinha {}", a.name, f + 1) } else { a.name.clone() },
                    min,
                    max,
                    percent: n.fan_percent(i, f),
                });
            }
        } else if let (Some(n), Some(i)) = (&l.adlx, a.adl) {
            if let Some((min, max)) = n.fan_range(i) {
                out.push(GpuFan { gpu: key(a), index: 0, name: a.name.clone(), min, max, percent: None });
            }
        }
    }
    Ok(out)
}

/// Assume a ventoinha. Devolve o estado original das placas AMD, que precisa ser guardado para a devolução.
pub fn take_fan(k: &str) -> Res<Option<FanState>> {
    let l = libs()?;
    let a = l.adapters.iter().find(|a| key(a) == k).ok_or_else(missing)?;
    match (&l.adlx, a.adl) {
        (Some(n), Some(i)) => n.fan_state(i).map(Some),
        _ => Ok(None),
    }
}

pub fn set_fan(k: &str, fan: u32, percent: f64) -> Res<()> {
    let l = libs()?;
    let a = l.adapters.iter().find(|a| key(a) == k).ok_or_else(missing)?;
    match (&l.nvml, a.nvml, &l.adlx, a.adl) {
        (Some(n), Some(i), _, _) => {
            let (lo, hi) = n.fan_range(i).unwrap_or((0.0, 100.0));
            n.set_fan(i, fan, percent.clamp(lo, hi))
        }
        (_, _, Some(n), Some(i)) => n.set_fan(i, percent),
        _ => Err(missing()),
    }
}

/// Devolve a ventoinha ao controle automático do driver.
pub fn release_fan(k: &str, fan: u32, original: Option<&FanState>) -> Res<()> {
    let l = libs()?;
    let a = l.adapters.iter().find(|a| key(a) == k).ok_or_else(missing)?;
    match (&l.nvml, a.nvml, &l.adlx, a.adl) {
        (Some(n), Some(i), _, _) => n.reset_fan(i, fan),
        (_, _, Some(n), Some(i)) => original.map_or(Ok(()), |s| n.restore_fan(i, s)),
        _ => Err(missing()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn piso_seguro_em_watts() {
        assert_eq!(watts_floor(1.0, 115.0), 46.0);
        assert_eq!(watts_floor(100.0, 200.0), 100.0);
    }

    fn limit(unit: Unit, min: f64, max: f64, default: f64, step: f64) -> Limit {
        Limit { unit, min, max, default, current: default, step }
    }

    #[test]
    fn fracoes_respeitam_a_faixa_da_placa() {
        let w = limit(Unit::Watts, 100.0, 200.0, 170.0, 1.0);
        assert_eq!(w.at(0.7), 119.0);
        assert_eq!(w.at(0.3), 100.0);
        assert_eq!(w.at(9.0), 200.0);
        let p = limit(Unit::Percent, -10.0, 15.0, 0.0, 1.0);
        assert_eq!((p.at(1.0), p.at(0.95), p.at(0.7)), (0.0, -5.0, -10.0));
        let m = limit(Unit::Mhz, 300.0, 2100.0, 2100.0, 15.0);
        assert_eq!(m.at(0.7), 1470.0);
        assert_eq!(m.fit(1473.0), 1470.0);
    }

    #[test]
    fn niveis_prontos() {
        let w = limit(Unit::Watts, 100.0, 200.0, 170.0, 1.0);
        let v = Preset::ALL.map(|p| p.value(&w));
        assert_eq!(v, [Some(119.0), Some(145.0), None, Some(200.0)]);
        // Sem folga acima do padrão, o máximo é o próprio padrão.
        assert_eq!(Preset::Max.value(&limit(Unit::Mhz, 300.0, 2100.0, 2100.0, 15.0)), None);
        assert_eq!(
            (w.show(145.0), limit(Unit::Percent, -10.0, 15.0, 0.0, 1.0).show(5.0)),
            ("145 W".into(), "+5%".into())
        );
    }

    #[test]
    fn valor_padrao_nao_conta_como_aplicado() {
        let mut g = GpuCtl {
            key: "k".into(),
            name: "n".into(),
            vendor: Vendor::Nvidia,
            limit: Some(limit(Unit::Watts, 100.0, 200.0, 170.0, 1.0)),
            enforced_w: None,
            note: None,
        };
        assert_eq!(g.applied(), None);
        g.limit.as_mut().unwrap().current = 120.0;
        assert_eq!(g.applied(), Some(120.0));
    }

    #[test]
    fn placa_ausente_gera_erro_claro() {
        assert!(find("10de:0000@9").is_err());
        assert!(set_limit("10de:0000@9", None).is_err());
        assert!(fans().unwrap().is_empty());
    }
}
