//! Fontes de sensores.
//!
//! Base garantida em qualquer PC: Windows (NT, PDH, D3DKMT) e a API do fabricante da GPU, se houver driver.
//! Extras: WMI do fabricante do PC (Admin) e o sidecar com LibreHardwareMonitorLib (Admin + driver PawnIO).

pub mod adl;
pub mod adlx;
pub mod battery;
pub mod cpu;
pub mod d3dkmt;
pub mod gpu;
pub mod net;
pub mod nvapi;
pub mod nvml;
pub mod sidecar;
pub mod vendor;

use super::value::SensorValue;
use serde::{Deserialize, Serialize};

/// Categorias usadas nos filtros da tabela de sensores.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Temperature,
    Load,
    Clock,
    Power,
    Voltage,
    Current,
    Fan,
    Control,
    Data,
    Throughput,
}

impl Kind {
    pub fn unit(self) -> &'static str {
        match self {
            Kind::Temperature => "°C",
            Kind::Load | Kind::Control => "%",
            Kind::Clock => "MHz",
            Kind::Power => "W",
            Kind::Voltage => "V",
            Kind::Current => "A",
            Kind::Fan => "RPM",
            Kind::Data => "GB",
            Kind::Throughput => "MB/s",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Reading {
    pub id: String,
    pub hw: String,
    pub name: String,
    pub kind: Kind,
    pub value: SensorValue,
    pub source: &'static str,
}

impl Reading {
    pub fn new(
        id: impl Into<String>,
        hw: &str,
        name: impl Into<String>,
        kind: Kind,
        value: SensorValue,
        source: &'static str,
    ) -> Self {
        Self { id: id.into(), hw: hw.to_string(), name: name.into(), kind, value, source }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderState {
    Active,
    RequiresAdmin,
    /// O hardware ou o driver que esta fonte lê não existe neste PC.
    NotPresent,
    /// Existe, mas falta um componente opcional.
    MissingComponent,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProviderStatus {
    pub id: &'static str,
    pub name: &'static str,
    pub state: ProviderState,
    pub detail: String,
}

/// Contrato comum a todas as fontes. `poll` deve ser rápido; fontes lentas mantêm uma thread própria
/// e aqui só entregam a última leitura.
pub trait HardwareSensorProvider: Send {
    fn status(&self) -> ProviderStatus;
    fn poll(&mut self, out: &mut Vec<Reading>);
}

/// Motivos de limitação de clock, comuns a CPU e GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Limit {
    Thermal,
    Power,
    Current,
    Vrm,
    /// Limite de confiabilidade ou tensão definido pelo fabricante.
    Reliability,
    /// Política externa (plano de energia, firmware, clocks fixados).
    Policy,
}
