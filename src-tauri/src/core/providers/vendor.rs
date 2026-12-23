//! Sensores expostos pelo firmware do fabricante do PC, sem driver adicional.
//!
//! Alienware / Dell G: classe WMI `AWCCWmiMethodFunction` (Admin). Operações conforme a documentação
//! do driver `alienware-wmi` do Linux.

use super::{HardwareSensorProvider, Kind, ProviderState, ProviderStatus, Reading};
use crate::core::error::{ApiError, Res};
use crate::core::value::SensorValue;
use crate::core::wmi::{Arg, RowExt, Wmi};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

const NS: &str = r"ROOT\WMI";
const CLASS: &str = "AWCCWmiMethodFunction";
const HW: &str = "Alienware (firmware)";
const SRC: &str = "Alienware WMI";

const TEMP_CPU: u8 = 0x01;
const TEMP_GPU: u8 = 0x06;

#[derive(Clone, Debug, PartialEq)]
struct Layout {
    path: String,
    fans: Vec<(u8, f64)>,
    temps: Vec<u8>,
}

#[derive(Default)]
struct Shared {
    readings: Vec<Reading>,
    state: Option<ProviderState>,
}

pub struct Vendor {
    wmi: Arc<Wmi>,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    layout: Arc<Mutex<Option<Layout>>>,
    interval_ms: Arc<AtomicU64>,
}

fn fan_name(id: u8) -> String {
    match id {
        0x32 => "Ventoinha da CPU".into(),
        0x33 => "Ventoinha da GPU".into(),
        0x34 => "Ventoinha PCI".into(),
        0x35 => "Ventoinha central".into(),
        0x36 => "Ventoinha superior".into(),
        0x37 => "Ventoinha lateral".into(),
        0x3A => "Ventoinha frontal".into(),
        0x3B => "Ventoinha da CPU 2".into(),
        0x3C => "Ventoinha da GPU 2".into(),
        _ => format!("Ventoinha 0x{id:02X}"),
    }
}

fn temp_name(id: u8) -> String {
    match id {
        TEMP_CPU => "CPU".into(),
        0x03 => "Frontal".into(),
        TEMP_GPU => "GPU".into(),
        _ => format!("Sensor 0x{id:02X}"),
    }
}

/// Empacota operação e argumentos no `uint32` que o firmware espera.
fn pack(op: u8, a: u8, b: u8) -> u32 {
    op as u32 | (a as u32) << 8 | (b as u32) << 16
}

fn call(wmi: &Wmi, path: &str, method: &str, arg: u32) -> Res<u32> {
    let r = wmi.exec(NS, path, CLASS, method, vec![("arg2", Arg::U32(arg))])?;
    // Alguns provedores devolvem uint32 como inteiro com sinal.
    let v = r.num("argr").ok_or_else(|| ApiError::unsupported("Sem resposta do firmware"))? as i64 as u32;
    if v >= 0xFFFF_FFFE {
        return Err(ApiError::unsupported("O firmware recusou a operação"));
    }
    Ok(v)
}

fn discover(wmi: &Wmi) -> Res<Layout> {
    let rows = wmi.query(NS, &format!("SELECT * FROM {CLASS}"))?;
    let path = rows
        .first()
        .and_then(|r| r.text("__PATH"))
        .ok_or_else(|| ApiError::unsupported("Interface Alienware ausente"))?;
    let info = |op, a| call(wmi, &path, "Thermal_Information", pack(op, a, 0));
    let d = info(0x02, 0)?;
    let (nf, nt) = ((d & 0xFF) as u8, (d >> 8 & 0xFF) as u8);
    if nf as u32 + nt as u32 > 32 {
        return Err(ApiError::unsupported("Descrição térmica inválida"));
    }
    let ids: Vec<u8> = (0..nf + nt).filter_map(|i| info(0x03, i).ok().map(|v| v as u8)).collect();
    let nf = (nf as usize).min(ids.len());
    Ok(Layout {
        fans: ids[..nf].iter().map(|id| (*id, info(0x09, *id).unwrap_or(0) as f64)).collect(),
        temps: ids[nf..].to_vec(),
        path,
    })
}

fn read(wmi: &Wmi, l: &Layout) -> Vec<Reading> {
    let info = |op, a| call(wmi, &l.path, "Thermal_Information", pack(op, a, 0));
    let val = |r: Res<u32>| match r {
        Ok(v) => SensorValue::of(v as f64),
        Err(e) => SensorValue::unavailable(e.message),
    };
    let mut out = vec![];
    for t in &l.temps {
        let v = val(info(0x04, *t));
        // 0 °C é a resposta de sensores desligados (por exemplo, GPU em repouso).
        let v = if v.get() == Some(0.0) { SensorValue::unavailable("sensor em repouso") } else { v };
        out.push(Reading::new(format!("awcc/temp/{t:02x}"), HW, temp_name(*t), Kind::Temperature, v, SRC));
    }
    for (f, max) in &l.fans {
        let rpm = val(info(0x05, *f));
        if *max > 0.0 {
            out.push(Reading::new(
                format!("awcc/fanpct/{f:02x}"),
                HW,
                fan_name(*f),
                Kind::Control,
                rpm.clone().map(|r| (r / max * 100.0).min(100.0)),
                SRC,
            ));
        }
        out.push(Reading::new(format!("awcc/fan/{f:02x}"), HW, fan_name(*f), Kind::Fan, rpm, SRC));
    }
    out
}

/// Zera o impulso de todas as ventoinhas, deixando só a curva do firmware. Não depende de o provedor estar ativo.
pub fn release_boost(wmi: &Wmi) -> Res<()> {
    let l = discover(wmi)?;
    for (f, _) in &l.fans {
        call(wmi, &l.path, "Thermal_Control", pack(0x02, *f, 0))?;
    }
    Ok(())
}

impl Vendor {
    pub fn start(wmi: Arc<Wmi>, elevated: bool) -> Self {
        let v = Self {
            wmi: wmi.clone(),
            shared: Arc::default(),
            stop: Arc::default(),
            layout: Arc::default(),
            interval_ms: Arc::new(AtomicU64::new(2000)),
        };
        if !elevated {
            v.shared.lock().state = Some(ProviderState::RequiresAdmin);
            return v;
        }
        let (shared, stop, layout, interval) =
            (v.shared.clone(), v.stop.clone(), v.layout.clone(), v.interval_ms.clone());
        let _ = std::thread::Builder::new().name("vendor".into()).spawn(move || {
            let l = match discover(&wmi) {
                Ok(l) => l,
                Err(_) => {
                    shared.lock().state = Some(ProviderState::NotPresent);
                    return;
                }
            };
            *layout.lock() = Some(l.clone());
            shared.lock().state = Some(ProviderState::Active);
            while !stop.load(Ordering::Relaxed) {
                let r = read(&wmi, &l);
                shared.lock().readings = r;
                let until = std::time::Instant::now() + Duration::from_millis(interval.load(Ordering::Relaxed));
                while std::time::Instant::now() < until && !stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
        v
    }

    /// Na bandeja as leituras de firmware ficam mais espaçadas.
    pub fn set_interval(&self, ms: u64) {
        self.interval_ms.store(ms.max(1000), Ordering::Relaxed);
    }

    pub fn cpu_temp(&self) -> Option<f64> {
        self.temp(TEMP_CPU)
    }

    fn temp(&self, id: u8) -> Option<f64> {
        let key = format!("awcc/temp/{id:02x}");
        self.shared.lock().readings.iter().find(|r| r.id == key).and_then(|r| r.value.get())
    }

    /// Ventoinhas cujo impulso pode ser controlado: `(id, nome)`.
    pub fn controls(&self) -> Vec<(String, String)> {
        self.layout
            .lock()
            .as_ref()
            .map(|l| l.fans.iter().map(|(f, _)| (format!("awcc/{f:02x}"), fan_name(*f))).collect())
            .unwrap_or_default()
    }

    /// Impulso de 0 a 100%, somado à curva automática do firmware: nunca deixa a ventoinha mais lenta que o automático.
    pub fn set_boost(&self, id: &str, percent: f64) -> Res<()> {
        let fan = id
            .strip_prefix("awcc/")
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .ok_or_else(|| ApiError::invalid("Ventoinha inválida"))?;
        let path = self
            .layout
            .lock()
            .as_ref()
            .filter(|l| l.fans.iter().any(|f| f.0 == fan))
            .map(|l| l.path.clone())
            .ok_or_else(|| ApiError::unsupported("Ventoinha não encontrada"))?;
        let boost = (percent.clamp(0.0, 100.0) / 100.0 * 255.0).round() as u8;
        call(&self.wmi, &path, "Thermal_Control", pack(0x02, fan, boost)).map(|_| ())
    }
}

impl Drop for Vendor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl HardwareSensorProvider for Vendor {
    fn status(&self) -> ProviderStatus {
        let s = self.shared.lock().state;
        ProviderStatus {
            id: "vendor",
            name: "Firmware do fabricante (Alienware)",
            state: s.unwrap_or(ProviderState::NotPresent),
            detail: match s {
                Some(ProviderState::Active) => "Temperaturas e ventoinhas lidas direto do firmware.".into(),
                Some(ProviderState::RequiresAdmin) => "Em PCs Alienware, exige o modo completo.".into(),
                _ => "Este PC não expõe a interface de sensores da Alienware.".into(),
            },
        }
    }

    fn poll(&mut self, out: &mut Vec<Reading>) {
        out.extend(self.shared.lock().readings.iter().cloned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empacota_argumentos() {
        assert_eq!(pack(0x05, 0x32, 0), 0x3205);
        assert_eq!(pack(0x02, 0x33, 0xFF), 0xFF3302);
        assert_eq!(fan_name(0x33), "Ventoinha da GPU");
        assert_eq!(temp_name(0x20), "Sensor 0x20");
    }
}
