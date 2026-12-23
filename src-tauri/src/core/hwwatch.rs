//! Vigia de erros de hardware durante um teste: WHEA e reinício do driver de vídeo (TDR).

use super::eventlog::{self, Event};
use super::win::now_ms;
use serde::Serialize;
use std::time::{Duration, Instant};

const WHEA: &str = "Microsoft-Windows-WHEA-Logger";
const EVERY: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct HwEvent {
    pub ts: u64,
    pub text: &'static str,
}

fn describe(e: &Event) -> &'static str {
    match (e.provider.as_str(), e.id) {
        (WHEA, 17) => "Erro corrigido no barramento PCIe",
        (WHEA, 19) => "Erro corrigido dentro da CPU",
        (WHEA, 47) => "Erro corrigido na memória RAM",
        (WHEA, _) => "Erro de hardware registrado pelo Windows",
        _ => "O driver de vídeo parou de responder e foi reiniciado",
    }
}

pub struct HwWatch {
    since: u64,
    next: Instant,
    events: Vec<HwEvent>,
}

impl Default for HwWatch {
    fn default() -> Self {
        Self { since: now_ms(), next: Instant::now() + EVERY, events: vec![] }
    }
}

impl HwWatch {
    /// Eventos desde o início. Consulta o Windows no máximo a cada 3 s.
    pub fn poll(&mut self) -> &[HwEvent] {
        if Instant::now() >= self.next {
            self.next = Instant::now() + EVERY;
            self.refresh();
        }
        &self.events
    }

    /// Consulta agora. Usado no fim do teste, para não perder um evento recém-gravado.
    pub fn refresh(&mut self) -> &[HwEvent] {
        let age = now_ms().saturating_sub(self.since) + 1000;
        let x = eventlog::xpath_ms(&[(WHEA, &[]), ("Display", &[4101]), ("nvlddmkm", &[13, 14, 153])], age);
        if let Ok(v) = eventlog::query("System", &x, 200) {
            self.events =
                v.iter().filter(|e| e.ts >= self.since).map(|e| HwEvent { ts: e.ts, text: describe(e) }).collect();
        }
        &self.events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descreve_eventos() {
        let e = |p: &str, id| Event { record: 1, ts: 0, provider: p.into(), id, level: 2, data: Default::default() };
        assert!(describe(&e(WHEA, 47)).contains("memória"));
        assert!(describe(&e(WHEA, 18)).contains("hardware"));
        assert!(describe(&e("Display", 4101)).contains("vídeo"));
    }
}
