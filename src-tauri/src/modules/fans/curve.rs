//! Matemática das curvas: interpolação, histerese e variação suave. Sem acesso a hardware.

use serde::{Deserialize, Serialize};

/// Acima destas temperaturas a ventoinha vai a 100%, seja qual for a curva.
pub const CRITICAL_CPU: f64 = 95.0;
pub const CRITICAL_GPU: f64 = 90.0;
/// Variação máxima em pontos percentuais por segundo. Subir é rápido; descer devagar evita o vai e vem audível.
const RISE: f64 = 25.0;
const FALL: f64 = 6.0;

/// Como juntar mais de uma temperatura (curva mista).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mix {
    #[default]
    Max,
    Average,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Curve {
    pub id: u32,
    pub name: String,
    /// `cpu`, `gpu` ou o identificador de um sensor de temperatura. Mais de um = curva mista.
    pub sources: Vec<String>,
    pub mix: Mix,
    /// (temperatura em °C, rotação em %), em ordem crescente de temperatura.
    pub points: Vec<(f64, f64)>,
    /// Quantos graus a temperatura precisa cair para a ventoinha desacelerar.
    pub hysteresis: f64,
}

impl Curve {
    pub fn check(&self) -> Result<(), &'static str> {
        if self.name.trim().is_empty() {
            return Err("Dê um nome à curva.");
        }
        if self.sources.is_empty() {
            return Err("Escolha pelo menos uma temperatura para a curva.");
        }
        if !(2..=12).contains(&self.points.len()) {
            return Err("A curva precisa ter de 2 a 12 pontos.");
        }
        if !(0.0..=15.0).contains(&self.hysteresis) {
            return Err("A histerese vai de 0 a 15 °C.");
        }
        if self.points.iter().any(|(t, p)| !(0.0..=110.0).contains(t) || !(0.0..=100.0).contains(p)) {
            return Err("Há um ponto da curva fora dos limites.");
        }
        // Uma curva que desacelera no calor é sempre um engano.
        if self.points.windows(2).any(|w| w[1].0 <= w[0].0 || w[1].1 < w[0].1) {
            return Err("A rotação não pode diminuir quando a temperatura sobe.");
        }
        Ok(())
    }

    pub fn percent(&self, t: f64) -> f64 {
        let p = &self.points;
        let Some(i) = p.iter().position(|x| x.0 >= t) else {
            return p.last().map_or(100.0, |x| x.1);
        };
        if i == 0 {
            return p[0].1;
        }
        let ((t0, p0), (t1, p1)) = (p[i - 1], p[i]);
        p0 + (p1 - p0) * (t - t0) / (t1 - t0)
    }

    pub fn mixed(&self, temps: &[f64]) -> Option<f64> {
        match self.mix {
            Mix::Max => temps.iter().copied().reduce(f64::max),
            Mix::Average if temps.is_empty() => None,
            Mix::Average => Some(temps.iter().sum::<f64>() / temps.len() as f64),
        }
    }
}

/// Acompanha uma temperatura ao longo do tempo.
#[derive(Clone, Copy, Debug, Default)]
pub struct Follower {
    /// Temperatura que está valendo, já com histerese.
    pub held: Option<f64>,
    pub out: Option<f64>,
}

impl Follower {
    /// `critical`: alguma peça passou do limite de segurança.
    pub fn step(&mut self, c: &Curve, temp: f64, critical: bool, seconds: f64) -> f64 {
        let held = match self.held {
            // Subir vale na hora; descer só depois de cair o bastante.
            Some(h) if temp < h && temp > h - c.hysteresis => h,
            _ => temp,
        };
        self.held = Some(held);
        let goal = if critical { 100.0 } else { c.percent(held) };
        let out = match self.out {
            Some(o) if !critical => goal.clamp(o - FALL * seconds, o + RISE * seconds),
            _ => goal,
        };
        self.out = Some(out);
        out
    }
}

/// Curvas de fábrica. Podem ser editadas ou apagadas.
pub fn defaults(boost: bool) -> Vec<Curve> {
    let c = |id, name: &str, points: &[(f64, f64)]| Curve {
        id,
        name: name.into(),
        sources: vec!["cpu".into(), "gpu".into()],
        mix: Mix::Max,
        points: points.into(),
        hysteresis: 4.0,
    };
    let mut v = vec![
        c(1, "Silenciosa", &[(40.0, 20.0), (60.0, 30.0), (75.0, 50.0), (85.0, 75.0), (92.0, 100.0)]),
        c(2, "Equilibrada", &[(35.0, 25.0), (50.0, 35.0), (65.0, 55.0), (78.0, 80.0), (88.0, 100.0)]),
        c(3, "Desempenho", &[(30.0, 40.0), (45.0, 55.0), (60.0, 75.0), (75.0, 95.0), (82.0, 100.0)]),
    ];
    if boost {
        // Em Alienware a curva soma ao controle do firmware: em repouso, nenhum reforço.
        v.push(c(4, "Reforço", &[(50.0, 0.0), (65.0, 15.0), (75.0, 35.0), (85.0, 70.0), (92.0, 100.0)]));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve() -> Curve {
        Curve {
            id: 1,
            name: "c".into(),
            sources: vec!["cpu".into()],
            points: vec![(40.0, 20.0), (60.0, 40.0), (80.0, 100.0)],
            hysteresis: 5.0,
            ..Default::default()
        }
    }

    #[test]
    fn interpola_entre_os_pontos() {
        let c = curve();
        let p = [10.0, 40.0, 50.0, 60.0, 70.0, 80.0, 99.0].map(|t| c.percent(t));
        assert_eq!(p, [20.0, 20.0, 30.0, 40.0, 70.0, 100.0, 100.0]);
    }

    #[test]
    fn histerese_segura_a_descida_mas_nao_a_subida() {
        let c = curve();
        let mut f = Follower::default();
        assert_eq!(f.step(&c, 60.0, false, 1.0), 40.0);
        // Caiu menos que 5 °C: continua igual.
        assert_eq!(f.step(&c, 56.0, false, 1.0), 40.0);
        assert_eq!(f.held, Some(60.0));
        // Subiu: acompanha na hora.
        f.step(&c, 61.0, false, 1.0);
        assert_eq!(f.held, Some(61.0));
        // Caiu o bastante: passa a valer a nova temperatura.
        f.step(&c, 55.0, false, 1.0);
        assert_eq!(f.held, Some(55.0));
    }

    #[test]
    fn variacao_e_suave_e_o_critico_ignora_a_suavizacao() {
        let c = curve();
        let mut f = Follower::default();
        f.step(&c, 40.0, false, 1.0);
        assert_eq!(f.step(&c, 80.0, false, 1.0), 45.0);
        assert_eq!(f.step(&c, 96.0, true, 1.0), 100.0);
        // Volta devagar.
        assert_eq!(f.step(&c, 40.0, false, 1.0), 94.0);
        for _ in 0..30 {
            f.step(&c, 40.0, false, 1.0);
        }
        assert_eq!(f.out, Some(20.0));
    }

    #[test]
    fn curva_mista() {
        let mut c = curve();
        assert_eq!(c.mixed(&[50.0, 70.0]), Some(70.0));
        c.mix = Mix::Average;
        assert_eq!(c.mixed(&[50.0, 70.0]), Some(60.0));
        assert_eq!(c.mixed(&[]), None);
    }

    #[test]
    fn recusa_curvas_perigosas() {
        assert!(curve().check().is_ok());
        let bad = |f: fn(&mut Curve)| {
            let mut c = curve();
            f(&mut c);
            c.check().is_err()
        };
        assert!(bad(|c| c.points[2].1 = 10.0), "menos rotação no calor");
        assert!(bad(|c| c.points[1].0 = 40.0), "dois pontos na mesma temperatura");
        assert!(bad(|c| c.points.truncate(1)));
        assert!(bad(|c| c.sources.clear()));
        assert!(bad(|c| c.points[2].1 = f64::NAN));
        assert!(defaults(true).iter().all(|c| c.check().is_ok()));
        assert_eq!(defaults(false).len(), 3);
    }
}
