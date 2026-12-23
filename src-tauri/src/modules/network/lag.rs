//! Origem do lag: mede ao mesmo tempo o roteador, o provedor e a internet para saber em qual trecho está o problema.

use super::Stats;
use crate::core::ip::{self, Echo, Pinger};
use crate::core::worker::{Status, Worker};
use crate::core::{ApiError, Ctx, Res};
use serde::Serialize;
use std::net::Ipv4Addr;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

const SECONDS: u64 = 15;
const STEP: Duration = Duration::from_millis(200);
const TIMEOUT_MS: u32 = 1000;
const TARGET: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Router,
    Provider,
    Internet,
}

#[derive(Clone, Debug, Serialize)]
pub struct Leg {
    part: Part,
    /// Endereço do equipamento medido. `null` = ninguém respondeu neste trecho.
    host: Option<String>,
    samples: Vec<Option<f64>>,
    stats: Stats,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    None,
    Local,
    Provider,
    Internet,
    Offline,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Verdict {
    origin: Origin,
    title: String,
    text: String,
    tips: Vec<&'static str>,
}

#[derive(Clone, Default, Serialize)]
pub struct State {
    progress: f64,
    wifi: bool,
    adapter: Option<String>,
    legs: Vec<Leg>,
    verdict: Option<Verdict>,
    error: Option<String>,
}

static W: LazyLock<Worker<State>> = LazyLock::new(Default::default);

pub fn lag_start(_: &Arc<Ctx>, _: ()) -> Res<()> {
    W.start("lag", State::default(), |w| {
        if let Err(e) = run(w) {
            w.update(|s| s.error = Some(e.message));
        }
    })
}

pub fn lag_status(_: &Arc<Ctx>, _: ()) -> Res<Status<State>> {
    Ok(W.status())
}

pub fn lag_stop(_: &Arc<Ctx>, _: ()) -> Res<()> {
    W.stop();
    Ok(())
}

/// Primeiro equipamento fora de casa que responde. Endereços privados depois do roteador são outros roteadores
/// da própria casa; a faixa 100.64.0.0/10 (CGNAT) já é do provedor.
fn provider_hop(p: &Pinger, gateway: Option<Ipv4Addr>) -> Option<(u8, Ipv4Addr)> {
    (2..=6).find_map(|ttl| {
        (0..2).find_map(|_| match p.ping(TARGET, ttl, 700) {
            Echo::Hop(ip, _) if Some(ip) != gateway && !ip.is_private() && !ip.is_link_local() => Some((ttl, ip)),
            _ => None,
        })
    })
}

fn run(w: &'static Worker<State>) -> Res<()> {
    let a = ip::default_adapter().ok_or_else(|| ApiError::new("Este PC está sem conexão de rede."))?;
    w.update(|s| {
        s.wifi = a.kind == "wifi";
        s.adapter = Some(a.name.clone());
    });
    let hop = provider_hop(&Pinger::new()?, a.gateway);
    // Trechos: (parte, destino, saltos). O provedor é medido limitando os saltos, como faz o tracert.
    let legs = [
        (Part::Router, a.gateway.map(|g| (g, 64))),
        (Part::Provider, hop.map(|(ttl, _)| (TARGET, ttl))),
        (Part::Internet, Some((TARGET, 64))),
    ];
    w.update(|s| {
        s.legs = legs
            .iter()
            .map(|(part, t)| Leg {
                part: *part,
                host: match part {
                    Part::Provider => hop.map(|(_, ip)| ip.to_string()),
                    _ => t.map(|(ip, _)| ip.to_string()),
                },
                samples: vec![],
                stats: Stats::default(),
            })
            .collect();
    });
    let start = Instant::now();
    let total = Duration::from_secs(SECONDS);
    std::thread::scope(|sc| {
        for (i, (_, t)) in legs.into_iter().enumerate() {
            let Some((to, ttl)) = t else { continue };
            sc.spawn(move || {
                let Ok(p) = Pinger::new() else { return };
                let mut next = start;
                while start.elapsed() < total && !w.cancelled() {
                    let ms = p.ping(to, ttl, TIMEOUT_MS).ms();
                    w.update(|s| {
                        s.legs[i].samples.push(ms);
                        s.legs[i].stats = Stats::of(&s.legs[i].samples);
                        s.progress = (start.elapsed().as_secs_f64() / total.as_secs_f64()).min(1.0);
                    });
                    next += STEP;
                    if !w.sleep(next.saturating_duration_since(Instant::now())) {
                        return;
                    }
                }
            });
        }
    });
    if !w.cancelled() {
        w.update(|s| {
            s.progress = 1.0;
            s.verdict = Some(judge(&s.legs, s.wifi));
        });
    }
    Ok(())
}

/// Um trecho está ruim se perde pacotes ou oscila. Os limites consideram jogos online.
fn bad(s: &Stats, avg_max: f64, jitter_max: f64) -> bool {
    s.loss_pct >= 2.0 || s.avg.is_some_and(|a| a > avg_max) || s.jitter.is_some_and(|j| j > jitter_max)
}

fn judge(legs: &[Leg], wifi: bool) -> Verdict {
    let get = |p: Part| legs.iter().find(|l| l.part == p).map(|l| l.stats).unwrap_or_default();
    let (r, p, i) = (get(Part::Router), get(Part::Provider), get(Part::Internet));
    let answered = |s: &Stats| s.avg.is_some();
    let v = |origin, title: &str, text: &str, tips: &[&'static str]| Verdict {
        origin,
        title: title.into(),
        text: text.into(),
        tips: tips.to_vec(),
    };
    if !answered(&i) && !answered(&p) {
        return if answered(&r) {
            v(
                Origin::Offline,
                "O roteador responde, mas a internet não",
                "A rede da casa funciona. A conexão com o provedor está fora do ar ou bloqueia ping.",
                &["Reinicie o modem e o roteador", "Se continuar, fale com o provedor"],
            )
        } else {
            v(
                Origin::Offline,
                "Sem resposta da rede",
                "Nem o roteador nem a internet responderam. Alguns roteadores e firewalls bloqueiam ping.",
                &["Confira o cabo ou o Wi-Fi", "Desative a VPN para testar"],
            )
        };
    }
    if answered(&r) && bad(&r, 15.0, 6.0) {
        return if wifi {
            v(
                Origin::Local,
                "O problema está no Wi-Fi",
                "A resposta do próprio roteador já é instável. Nada depois dele corrige isso.",
                &[
                    "Use cabo de rede para jogar",
                    "Prefira a rede de 5 ou 6 GHz e fique perto do roteador",
                    "Troque o canal do Wi-Fi nas configurações do roteador",
                ],
            )
        } else {
            v(
                Origin::Local,
                "O problema está na rede da sua casa",
                "A resposta do próprio roteador já é instável, mesmo no cabo.",
                &[
                    "Troque o cabo e a porta do roteador",
                    "Veja em Uso da rede se algum programa está baixando algo",
                    "Reinicie o roteador e atualize o firmware dele",
                ],
            )
        };
    }
    if answered(&p) && bad(&p, 40.0, 10.0) && bad(&i, 60.0, 10.0) {
        return v(
            Origin::Provider,
            "O problema está no provedor",
            "O roteador responde bem, mas o primeiro equipamento do provedor já perde pacotes ou oscila.",
            &[
                "Repita o teste em outro horário para ver se é congestionamento",
                "Reinicie o modem",
                "Envie estes números ao suporte do provedor",
            ],
        );
    }
    if bad(&i, 80.0, 12.0) {
        return v(
            Origin::Internet,
            "O problema está fora da sua rede",
            "A sua casa e o início do provedor respondem bem. A perda aparece mais adiante no caminho.",
            &[
                "Escolha um servidor de jogo mais próximo",
                "Teste outro horário",
                "Uma VPN de jogos pode usar uma rota melhor",
            ],
        );
    }
    v(
        Origin::None,
        "Nenhum problema agora",
        "Roteador, provedor e internet responderam de forma estável durante o teste.",
        &["Se o lag vai e volta, repita o teste no momento em que ele acontecer", "Faça também o teste de Bufferbloat"],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leg(part: Part, v: &[Option<f64>]) -> Leg {
        Leg { part, host: None, samples: v.to_vec(), stats: Stats::of(v) }
    }
    const GOOD: [Option<f64>; 4] = [Some(10.0), Some(10.5), Some(10.0), Some(10.2)];
    const BAD: [Option<f64>; 4] = [Some(10.0), Some(90.0), None, Some(12.0)];

    #[test]
    fn aponta_o_trecho_certo() {
        let run = |r: &[_], p: &[_], i: &[_], wifi| {
            judge(&[leg(Part::Router, r), leg(Part::Provider, p), leg(Part::Internet, i)], wifi).origin
        };
        assert_eq!(run(&GOOD, &GOOD, &GOOD, false), Origin::None);
        assert_eq!(run(&BAD, &BAD, &BAD, true), Origin::Local);
        assert_eq!(run(&GOOD, &BAD, &BAD, false), Origin::Provider);
        assert_eq!(run(&GOOD, &GOOD, &BAD, false), Origin::Internet);
        // Salto do provedor que limita respostas, com a internet estável, não é problema.
        assert_eq!(run(&GOOD, &BAD, &GOOD, false), Origin::None);
        assert_eq!(run(&GOOD, &[], &[None, None], false), Origin::Offline);
    }

    #[test]
    fn wifi_muda_a_orientacao() {
        let l = [leg(Part::Router, &BAD), leg(Part::Internet, &BAD)];
        assert!(judge(&l, true).title.contains("Wi-Fi"));
        assert!(judge(&l, false).title.contains("casa"));
    }
}
