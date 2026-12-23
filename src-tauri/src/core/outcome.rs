//! Desfecho de um teste, com texto pronto para a tela.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Passed,
    Failed,
    #[default]
    Stopped,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct End {
    pub outcome: Outcome,
    pub title: String,
    pub text: String,
}

impl End {
    pub fn new(outcome: Outcome, title: impl Into<String>, text: impl Into<String>) -> Self {
        Self { outcome, title: title.into(), text: text.into() }
    }
}

/// "45 s", "5 min", "2 min 5 s"
pub fn span(sec: f64) -> String {
    let s = sec.round() as u64;
    match (s / 60, s % 60) {
        (0, s) => format!("{s} s"),
        (m, 0) => format!("{m} min"),
        (m, s) => format!("{m} min {s} s"),
    }
}

#[cfg(test)]
mod tests {
    use super::span;

    #[test]
    fn duracao_por_extenso() {
        assert_eq!([span(5.0), span(60.0), span(125.0)], ["5 s", "1 min", "2 min 5 s"]);
    }
}
