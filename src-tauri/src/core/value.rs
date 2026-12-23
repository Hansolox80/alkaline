use crate::i18n::{msg, Key, Text};
use serde::{Deserialize, Serialize};

/// Reason used while a rate counter doesn't have two samples yet.
pub const WARMING_UP: Key = Key::sensor_warming_up;

/// Result of any sensor reading. The interface has to deal with all four states.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "state", content = "value", rename_all = "snake_case")]
pub enum SensorValue {
    Available(f64),
    RequiresAdmin,
    #[default]
    Unsupported,
    Unavailable(Text),
}

impl SensorValue {
    /// Values that aren't finite become `Unavailable` instead of reaching the interface as `null`.
    pub fn of(v: f64) -> Self {
        if v.is_finite() {
            Self::Available(v)
        } else {
            Self::Unavailable(msg::sensor_invalid())
        }
    }

    pub fn unavailable(why: impl Into<Text>) -> Self {
        Self::Unavailable(why.into())
    }

    pub fn from_opt(v: Option<f64>, fallback: SensorValue) -> Self {
        v.map(Self::of).unwrap_or(fallback)
    }

    pub fn get(&self) -> Option<f64> {
        match self {
            Self::Available(v) => Some(*v),
            _ => None,
        }
    }

    pub fn is_available(&self) -> bool {
        matches!(self, Self::Available(_))
    }

    pub fn map(self, f: impl FnOnce(f64) -> f64) -> Self {
        match self {
            Self::Available(v) => Self::of(f(v)),
            other => other,
        }
    }

    /// Uses `self` if there is a reading; otherwise tries `other`; if neither has one, keeps the most useful reason.
    pub fn or(self, other: SensorValue) -> SensorValue {
        if self.is_available() {
            return self;
        }
        match (&self, &other) {
            (_, Self::Available(_)) => other,
            (Self::Unsupported, _) => other,
            _ => self,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_in_the_format_of_the_contract() {
        let j = |v: SensorValue| serde_json::to_string(&v).unwrap();
        assert_eq!(j(SensorValue::of(54.0)), r#"{"state":"available","value":54.0}"#);
        assert_eq!(j(SensorValue::RequiresAdmin), r#"{"state":"requires_admin"}"#);
        assert_eq!(j(SensorValue::Unsupported), r#"{"state":"unsupported"}"#);
        assert_eq!(j(SensorValue::unavailable(Text::plain("x"))), r#"{"state":"unavailable","value":"x"}"#);
    }

    #[test]
    fn nan_never_becomes_a_number() {
        assert!(!SensorValue::of(f64::NAN).is_available());
        assert!(!SensorValue::of(1.0).map(|v| v / 0.0).is_available());
    }

    #[test]
    fn or_prefers_a_reading_and_a_useful_reason() {
        let a = SensorValue::RequiresAdmin;
        assert_eq!(a.clone().or(SensorValue::of(1.0)), SensorValue::of(1.0));
        assert_eq!(SensorValue::Unsupported.or(a.clone()), a);
        assert_eq!(a.clone().or(SensorValue::Unsupported), a);
    }
}
