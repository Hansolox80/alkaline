//! Taxa de leitura e cliques do mouse.

use serde::Serialize;
use std::collections::VecDeque;

const KEEP: usize = 16_384;
/// Pausa maior que isto entre leituras significa mouse parado, não taxa baixa.
const IDLE_MS: f64 = 20.0;
/// Pessoas levam ao menos uns 60 ms entre dois cliques; menos que isso é o contato repicando.
const CHATTER_MS: f64 = 45.0;
const RATES: [u32; 7] = [125, 250, 500, 1000, 2000, 4000, 8000];
const BUTTONS: [(u32, u32, &str); 5] = [
    (0x0001, 0x0002, "left"),
    (0x0004, 0x0008, "right"),
    (0x0010, 0x0020, "middle"),
    (0x0040, 0x0080, "side1"),
    (0x0100, 0x0200, "side2"),
];

#[derive(Clone, Copy, Default, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Button {
    id: &'static str,
    down: bool,
    clicks: u32,
    /// Cliques duplicados por repique do contato.
    chatter: u32,
    /// Menor intervalo entre soltar e apertar de novo, em ms.
    min_gap: Option<f64>,
    #[serde(skip)]
    last_up: Option<f64>,
}

#[derive(Default)]
pub struct Meter {
    device: isize,
    moves: VecDeque<f64>,
    total: u64,
    peak: f64,
    buttons: Option<[Button; 5]>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Taxa medida agora; `null` com o mouse parado.
    hz: Option<f64>,
    /// Taxa típica de fábrica mais próxima do pico medido.
    nominal: Option<u32>,
    peak: Option<f64>,
    avg_ms: Option<f64>,
    /// Variação entre leituras (percentis 5 a 95), em ms.
    p5_ms: Option<f64>,
    p95_ms: Option<f64>,
    events: u64,
    /// Intervalos mais recentes, em ms.
    intervals: Vec<f32>,
    buttons: [Button; 5],
}

fn fresh() -> [Button; 5] {
    std::array::from_fn(|i| Button { id: BUTTONS[i].2, ..Default::default() })
}

/// Leituras por segundo considerando só o tempo em movimento.
fn rate(v: &[f64]) -> Option<f64> {
    let (mut n, mut t) = (0u32, 0.0);
    for w in v.windows(2) {
        let d = w[1] - w[0];
        if d < IDLE_MS {
            n += 1;
            t += d;
        }
    }
    (n >= 20 && t > 0.0).then(|| n as f64 / t * 1000.0)
}

fn nominal(hz: f64) -> u32 {
    RATES.into_iter().min_by(|a, b| (hz / *a as f64).ln().abs().total_cmp(&(hz / *b as f64).ln().abs())).unwrap()
}

impl Meter {
    pub fn event(&mut self, device: isize, ms: f64, moved: bool, flags: u32) {
        if moved {
            if device != self.device {
                // Trocar de mouse (ou usar o touchpad) recomeça a medição de taxa.
                self.device = device;
                self.moves.clear();
                self.peak = 0.0;
            }
            if self.moves.len() == KEEP {
                self.moves.pop_front();
            }
            self.moves.push_back(ms);
            self.total += 1;
        }
        let b = self.buttons.get_or_insert_with(fresh);
        for (i, (down, up, _)) in BUTTONS.into_iter().enumerate() {
            let x = &mut b[i];
            if flags & down != 0 {
                x.down = true;
                x.clicks += 1;
                if let Some(u) = x.last_up {
                    let gap = ms - u;
                    x.min_gap = Some(x.min_gap.map_or(gap, |g| g.min(gap)));
                    x.chatter += (gap < CHATTER_MS) as u32;
                }
            }
            if flags & up != 0 {
                x.down = false;
                x.last_up = Some(ms);
            }
        }
    }

    pub fn status(&mut self, now: f64) -> Status {
        let v: Vec<f64> = self.moves.iter().copied().collect();
        let from = v.partition_point(|t| *t < now - 500.0);
        let hz = rate(&v[from..]);
        // O pico usa a janela com mais leituras e ignora trechos curtos demais.
        self.peak = self.peak.max(hz.unwrap_or(0.0));
        let mut d: Vec<f64> = v.windows(2).map(|w| w[1] - w[0]).filter(|d| *d < IDLE_MS).collect();
        let recent: Vec<f32> = d.iter().rev().take(400).rev().map(|x| *x as f32).collect();
        let avg = (d.len() >= 20).then(|| d.iter().sum::<f64>() / d.len() as f64);
        d.sort_by(f64::total_cmp);
        let at = |q: f64| (d.len() >= 20).then(|| d[((d.len() - 1) as f64 * q) as usize]);
        Status {
            hz,
            nominal: (self.peak > 0.0).then(|| nominal(self.peak)),
            peak: (self.peak > 0.0).then_some(self.peak),
            avg_ms: avg,
            p5_ms: at(0.05),
            p95_ms: at(0.95),
            events: self.total,
            intervals: recent,
            buttons: self.buttons.unwrap_or_else(fresh),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mede_taxa_ignorando_pausas() {
        let mut m = Meter::default();
        for i in 0..300 {
            // Uma pausa de 100 ms no meio não reduz a taxa.
            let t = i as f64 + if i > 150 { 100.0 } else { 0.0 };
            m.event(1, t, true, 0);
        }
        let s = m.status(400.0);
        assert!((s.hz.unwrap() - 1000.0).abs() < 1.0, "{:?}", s.hz);
        assert_eq!(s.nominal, Some(1000));
        assert!(m.status(5000.0).hz.is_none());
        assert_eq!(m.status(5000.0).nominal, Some(1000));
    }

    #[test]
    fn taxa_nominal_mais_proxima() {
        assert_eq!((nominal(118.0), nominal(960.0), nominal(7100.0), nominal(3500.0)), (125, 1000, 8000, 4000));
    }

    #[test]
    fn detecta_clique_duplicado() {
        let mut m = Meter::default();
        m.event(1, 0.0, false, 1);
        m.event(1, 80.0, false, 2);
        m.event(1, 90.0, false, 1); // repique
        m.event(1, 95.0, false, 2);
        m.event(1, 300.0, false, 1); // clique normal
        let b = m.status(400.0).buttons[0];
        assert_eq!((b.clicks, b.chatter, b.min_gap, b.down), (3, 1, Some(10.0), true));
    }

    #[test]
    fn trocar_de_mouse_recomeca() {
        let mut m = Meter::default();
        for i in 0..100 {
            m.event(1, i as f64, true, 0);
        }
        m.event(2, 200.0, true, 0);
        assert!(m.status(201.0).hz.is_none());
    }
}
