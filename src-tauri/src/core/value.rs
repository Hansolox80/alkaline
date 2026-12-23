use serde::{Deserialize, Serialize};

/// Motivo usado enquanto um contador de taxa ainda não tem duas amostras.
pub const WARMING_UP: &str = "aguardando a primeira leitura";

/// Resultado de qualquer leitura de sensor. A interface é obrigada a tratar os quatro estados.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "state", content = "value", rename_all = "snake_case")]
pub enum SensorValue {
    Available(f64),
    RequiresAdmin,
    #[default]
    Unsupported,
    Unavailable(String),
}

impl SensorValue {
    /// Valores não finitos viram `Unavailable` em vez de chegarem à UI como `null`.
    pub fn of(v: f64) -> Self {
        if v.is_finite() {
            Self::Available(v)
        } else {
            Self::Unavailable("leitura inválida".into())
        }
    }

    pub fn unavailable(why: impl Into<String>) -> Self {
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

    /// Usa `self` se houver leitura; senão tenta `other`; se nenhum tiver, preserva o motivo mais útil.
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
    fn serializa_no_formato_do_contrato() {
        let j = |v: SensorValue| serde_json::to_string(&v).unwrap();
        assert_eq!(j(SensorValue::of(54.0)), r#"{"state":"available","value":54.0}"#);
        assert_eq!(j(SensorValue::RequiresAdmin), r#"{"state":"requires_admin"}"#);
        assert_eq!(j(SensorValue::Unsupported), r#"{"state":"unsupported"}"#);
        assert_eq!(j(SensorValue::unavailable("x")), r#"{"state":"unavailable","value":"x"}"#);
    }

    #[test]
    fn nan_nao_vira_numero() {
        assert!(!SensorValue::of(f64::NAN).is_available());
        assert!(!SensorValue::of(1.0).map(|v| v / 0.0).is_available());
    }

    #[test]
    fn or_prefere_leitura_e_motivo_util() {
        let a = SensorValue::RequiresAdmin;
        assert_eq!(a.clone().or(SensorValue::of(1.0)), SensorValue::of(1.0));
        assert_eq!(SensorValue::Unsupported.or(a.clone()), a);
        assert_eq!(a.clone().or(SensorValue::Unsupported), a);
    }
}
