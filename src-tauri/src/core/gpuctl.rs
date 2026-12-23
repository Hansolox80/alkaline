//! Controles das placas de vídeo: limite de energia (ou de clock) e ventoinhas.
//!
//! NVIDIA usa a NVML e AMD a ADLX, ambas carregadas só quando alguém abre uma tela de ajuste.
//! Em muitos notebooks o fabricante bloqueia o limite em watts; ali o controle possível é o de clock. Alguns drivers só
//! contam isso na hora de mudar, e por isso cada valor guardado leva junto a sua unidade.

use super::error::{ApiError, Res};
use super::lease::Leased;
use super::providers::adlx::{Adlx, FanState};
use super::providers::gpu::{enumerate, Adapter, Vendor};
use super::providers::nvml::{clock, Nvml, PowerLimits};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    /// Consumo máximo da placa.
    #[default]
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
    /// Valor que corresponde a uma fração do consumo de fábrica (0,7 = 70%).
    pub fn at(&self, fraction: f64) -> f64 {
        let v = match self.unit {
            Unit::Watts => self.default * fraction,
            Unit::Percent => (fraction - 1.0) * 100.0,
            // Estimativa: com carga total uma placa trabalha perto de 79% do clock máximo, e o consumo acompanha o cubo
            // do clock. Uma fração simples do máximo daria níveis que a placa nem alcança.
            Unit::Mhz => self.default * 0.79 * fraction.cbrt(),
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
/// Menor clock que o alkaline aceita como limite.
const MIN_MHZ: f64 = 300.0;

/// O que a NVML só conta na hora de mudar.
#[derive(Clone, Copy, PartialEq)]
enum Known {
    /// Recusa watts e aceita o clock, com este limite em vigor.
    ByClock(Option<f64>),
    /// Recusa os dois.
    Locked,
}

static KNOWN: Mutex<BTreeMap<String, Known>> = Mutex::new(BTreeMap::new());

/// Uma placa NVIDIA. Separada da NVML para que as recusas possam ser testadas sem a placa.
trait Board {
    fn power_limits(&self) -> Option<PowerLimits>;
    /// Maior clock do núcleo; `None` quando o driver não tem o controle de clock.
    fn top_clock(&self) -> Option<f64>;
    fn set_watts(&self, watts: f64) -> Res<()>;
    /// `None` libera o clock.
    fn set_clock(&self, mhz: Option<f64>) -> Res<()>;
}

struct Card<'a>(&'a Nvml, usize);

impl Board for Card<'_> {
    fn power_limits(&self) -> Option<PowerLimits> {
        self.0.power_limits(self.1)
    }
    fn top_clock(&self) -> Option<f64> {
        self.0.max_clock(self.1, clock::GRAPHICS).filter(|m| *m > 600.0 && self.0.can_limit_clock())
    }
    fn set_watts(&self, watts: f64) -> Res<()> {
        self.0.set_power_limit(self.1, watts)
    }
    fn set_clock(&self, mhz: Option<f64>) -> Res<()> {
        mhz.map_or_else(|| self.0.unlock_clocks(self.1), |v| self.0.limit_clock(self.1, v))
    }
}

fn nvidia_limit(b: &dyn Board, key: &str) -> Option<Limit> {
    let known = KNOWN.lock().get(key).copied();
    let watts = b.power_limits().filter(|_| known.is_none());
    if let Some((p, (min, max))) = watts.and_then(|p| Some((p, p.range_w?))) {
        let default = p.default_w.unwrap_or(max);
        let min = watts_floor(min, default);
        return Some(Limit { unit: Unit::Watts, min, max, default, current: p.current_w, step: 1.0 });
    }
    let applied = match known {
        Some(Known::Locked) => return None,
        Some(Known::ByClock(v)) => v,
        None => None,
    };
    let max = b.top_clock()?;
    let current = applied.filter(|v| (MIN_MHZ..=max).contains(v)).unwrap_or(max);
    Some(Limit { unit: Unit::Mhz, min: MIN_MHZ, max, default: max, current, step: 15.0 })
}

/// `limit` é o que [`nvidia_limit`] acabou de responder.
fn set_nvidia(b: &dyn Board, key: &str, limit: &Limit, v: f64) -> Res<()> {
    let learn = |k| KNOWN.lock().insert(key.into(), k);
    if limit.unit == Unit::Watts {
        // Sem o piso de segurança: um limite menor, posto por outro programa, volta exatamente como estava.
        let (min, max) = b.power_limits().and_then(|p| p.range_w).unwrap_or((limit.min, limit.max));
        let r = b.set_watts(v.clamp(min, max));
        if b.top_clock().is_some() && r.as_ref().is_err_and(is_refusal) {
            learn(Known::ByClock(None));
            return Err(ApiError::unsupported(
                "O fabricante bloqueou o limite em watts desta placa. O controle agora é pelo clock máximo: escolha o \
                 valor de novo.",
            ));
        }
        return r;
    }
    let v = Some(limit.fit(v)).filter(|v| *v < limit.default);
    let r = b.set_clock(v);
    match &r {
        Ok(()) => learn(Known::ByClock(v)),
        Err(e) if is_refusal(e) => learn(Known::Locked),
        Err(_) => None,
    };
    r
}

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
        g.enforced_w = n.enforced_limit_w(i);
        g.limit = nvidia_limit(&Card(n, i), &g.key);
        g.note = match g.limit.as_ref().map(|l| l.unit) {
            Some(Unit::Mhz) => Some(
                "O fabricante controla o limite em watts desta placa. O alkaline limita o clock, que também reduz \
                 consumo, calor e ruído."
                    .into(),
            ),
            Some(_) => None,
            None => Some("O driver não permite ajustar o limite desta placa.".into()),
        };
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

/// Valor que a placa pode receber. O que foi guardado em outra unidade não serve: 120 W não podem virar 120 MHz.
fn usable(l: &Limit, value: Option<f64>, unit: Unit) -> f64 {
    value.filter(|_| l.unit == unit).unwrap_or(l.default)
}

/// Aplica um limite; `None` devolve o padrão da placa.
pub fn set_limit(k: &str, value: Option<f64>, unit: Unit) -> Res<()> {
    if unit == Unit::Mhz {
        KNOWN.lock().entry(k.into()).or_insert(Known::ByClock(None));
    }
    let l = libs()?;
    let a = l.adapters.iter().find(|a| key(a) == k).ok_or_else(missing)?;
    let g = describe(&l, a);
    let limit = g.limit.ok_or_else(|| ApiError::unsupported(g.note.unwrap_or_default()))?;
    let v = usable(&limit, value, unit);
    match (&l.nvml, a.nvml, &l.adlx, a.adl) {
        (Some(n), Some(i), _, _) => set_nvidia(&Card(n, i), k, &limit, v),
        (_, _, Some(n), Some(i)) => n.set_power_limit(i, limit.fit(v)),
        _ => Err(missing()),
    }
}

fn is_refusal(e: &ApiError) -> bool {
    e.code == "unsupported"
}

/// Tenta de novo quando a placa recusa watts: a partir da recusa, o mesmo pedido passa a ser feito pelo clock.
pub fn or_by_clock<T>(f: impl Fn() -> Res<T>) -> Res<T> {
    f().or_else(|e| if is_refusal(&e) { f() } else { Err(e) })
}

/// O histórico e os ajustes salvos sabem o que o driver não conta: que a placa é controlada pelo clock e com que limite.
pub fn remember_clock(k: &str, mhz: Option<f64>) {
    KNOWN.lock().insert(k.into(), Known::ByClock(mhz));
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
    use std::cell::Cell;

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
        assert_eq!((m.at(0.85), m.at(0.7), m.at(0.5)), (1575.0, 1470.0, 1320.0));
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
    fn valor_de_outra_unidade_vira_o_padrao() {
        let mhz = limit(Unit::Mhz, 300.0, 2100.0, 2100.0, 15.0);
        assert_eq!(usable(&mhz, Some(450.0), Unit::Watts), 2100.0);
        assert_eq!(usable(&mhz, Some(1470.0), Unit::Mhz), 1470.0);
        assert_eq!(usable(&mhz, None, Unit::Mhz), 2100.0);
        let w = limit(Unit::Watts, 46.0, 130.0, 115.0, 1.0);
        assert_eq!(usable(&w, Some(1470.0), Unit::Mhz), 115.0);
    }

    /// Placa de mentira: o que ela recusa e o que está valendo nela.
    #[derive(Default)]
    struct Fake {
        range: Option<(f64, f64)>,
        refuses_watts: bool,
        refuses_clock: bool,
        watts: Cell<f64>,
        clock: Cell<Option<f64>>,
    }

    impl Board for Fake {
        fn power_limits(&self) -> Option<PowerLimits> {
            Some(PowerLimits { current_w: self.watts.get(), default_w: Some(115.0), range_w: self.range })
        }
        fn top_clock(&self) -> Option<f64> {
            Some(2100.0)
        }
        fn set_watts(&self, watts: f64) -> Res<()> {
            if self.refuses_watts {
                return Err(ApiError::unsupported("não"));
            }
            self.watts.set(watts);
            Ok(())
        }
        fn set_clock(&self, mhz: Option<f64>) -> Res<()> {
            if self.refuses_clock {
                return Err(ApiError::unsupported("não"));
            }
            self.clock.set(mhz);
            Ok(())
        }
    }

    /// O mesmo pedido que o Modo Eco e os perfis fazem.
    fn ask(b: &Fake, key: &str, fraction: Option<f64>) -> Res<Limit> {
        or_by_clock(|| {
            let l = nvidia_limit(b, key).ok_or_else(|| ApiError::unsupported("sem controle"))?;
            set_nvidia(b, key, &l, fraction.map_or(l.default, |f| l.at(f)))
        })?;
        Ok(nvidia_limit(b, key).unwrap())
    }

    #[test]
    fn placa_de_mesa_usa_watts_e_volta_ao_valor_exato() {
        let b = Fake { range: Some((10.0, 130.0)), watts: Cell::new(30.0), ..Default::default() };
        let l = nvidia_limit(&b, "mesa").unwrap();
        assert_eq!((l.unit, l.min, l.max, l.current), (Unit::Watts, 46.0, 130.0, 30.0));
        assert_eq!(ask(&b, "mesa", Some(0.7)).unwrap().current, 81.0);
        // 30 W, posto por outro programa, está abaixo do piso do alkaline.
        set_nvidia(&b, "mesa", &l, 30.0).unwrap();
        assert_eq!(b.watts.get(), 30.0);
    }

    #[test]
    fn notebook_que_nao_aceita_watts_usa_o_clock() {
        // Informa a recusa logo: a faixa nem aparece.
        let b = Fake { refuses_watts: true, ..Default::default() };
        assert_eq!(nvidia_limit(&b, "a").unwrap().unit, Unit::Mhz);
        assert_eq!(ask(&b, "a", Some(0.7)).unwrap().current, 1470.0);
        assert_eq!(b.clock.get(), Some(1470.0));
        assert_eq!(ask(&b, "a", None).unwrap().current, 2100.0);
        assert_eq!(b.clock.get(), None);
        // Só recusa na hora de mudar: a segunda tentativa já vai pelo clock.
        let b = Fake { range: Some((1.0, 130.0)), refuses_watts: true, watts: Cell::new(115.0), ..Default::default() };
        assert_eq!(nvidia_limit(&b, "b").unwrap().unit, Unit::Watts);
        assert_eq!(ask(&b, "b", Some(0.7)).unwrap().unit, Unit::Mhz);
        assert_eq!(b.clock.get(), Some(1470.0));
    }

    #[test]
    fn placa_que_recusa_tudo_fica_sem_controle() {
        let b = Fake { refuses_watts: true, refuses_clock: true, ..Default::default() };
        assert!(ask(&b, "c", Some(0.7)).is_err());
        assert!(nvidia_limit(&b, "c").is_none());
    }

    #[test]
    fn so_a_recusa_ganha_uma_segunda_tentativa() {
        let calls = Cell::new(0);
        let r: Res<()> = or_by_clock(|| {
            calls.set(calls.get() + 1);
            Err(ApiError::new("driver ocupado"))
        });
        assert!(r.is_err() && calls.get() == 1);
    }

    #[test]
    fn placa_ausente_gera_erro_claro() {
        assert!(find("10de:0000@9").is_err());
        assert!(set_limit("10de:0000@9", None, Unit::Watts).is_err());
        assert!(fans().unwrap().is_empty());
    }
}
