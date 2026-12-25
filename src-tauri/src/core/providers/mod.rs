//! Sensor sources.
//!
//! Base guaranteed on any PC: Windows (NT, PDH, D3DKMT) and the API of the GPU manufacturer, if there is a driver.
//! Extras: the WMI of the PC manufacturer (Administrator) and the sidecar with LibreHardwareMonitorLib (Administrator +
//! PawnIO driver).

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

use super::telemetry::SensorTable;
use super::value::SensorValue;
use crate::i18n::{Key, Text};
use serde::{Deserialize, Serialize};

/// Categories used by the filters of the sensor table.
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
    pub hw: Text,
    pub name: Text,
    pub kind: Kind,
    pub value: SensorValue,
    pub source: &'static str,
}

/// What a reading belongs to: a part with a name of its own, or one that alkaline names.
#[derive(Clone, Copy)]
pub enum Hardware<'a> {
    Named(&'a str),
    Ours(Key),
}

impl<'a> From<&'a str> for Hardware<'a> {
    fn from(s: &'a str) -> Self {
        Self::Named(s)
    }
}

impl<'a> From<&'a String> for Hardware<'a> {
    fn from(s: &'a String) -> Self {
        Self::Named(s)
    }
}

impl From<Key> for Hardware<'_> {
    fn from(k: Key) -> Self {
        Self::Ours(k)
    }
}

impl Hardware<'_> {
    pub fn is(self, t: &Text) -> bool {
        match self {
            Self::Named(s) => matches!(t, Text::Plain(x) if x == s),
            Self::Ours(k) => t.is(k),
        }
    }
}

impl From<Hardware<'_>> for Text {
    fn from(h: Hardware<'_>) -> Self {
        match h {
            Hardware::Named(s) => Text::plain(s),
            Hardware::Ours(k) => k.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderState {
    Active,
    RequiresAdmin,
    /// The hardware or driver that this source reads doesn't exist on this PC.
    NotPresent,
    /// It exists, but an optional component is missing.
    MissingComponent,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProviderStatus {
    pub id: &'static str,
    pub name: Text,
    pub state: ProviderState,
    pub detail: Text,
}

/// Contract shared by every source. `poll` has to be quick; slow sources keep a thread of their own and only hand over
/// the last reading here.
pub trait HardwareSensorProvider: Send {
    fn status(&self) -> ProviderStatus;
    fn poll(&mut self, out: &mut SensorTable);
}

/// Reasons for clock throttling, shared by CPU and GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Limit {
    Thermal,
    Power,
    Current,
    Vrm,
    /// Reliability or voltage limit set by the manufacturer.
    Reliability,
    /// External policy (power plan, firmware, locked clocks).
    Policy,
}

impl Limit {
    pub fn name(self) -> Key {
        match self {
            Self::Thermal => Key::limit_thermal,
            Self::Power => Key::limit_power,
            Self::Current => Key::limit_current,
            Self::Vrm => Key::limit_vrm,
            Self::Reliability => Key::limit_reliability,
            Self::Policy => Key::limit_policy,
        }
    }
}
