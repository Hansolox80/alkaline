//! Razer Chroma pelo servidor REST local que o Synapse instala (porta 54235).
//!
//! Abrir uma sessão já apaga os efeitos da Razer, por isso ela só começa na primeira cor enviada. O serviço não
//! informa quais aparelhos estão ligados: há uma peça para cada tipo e as ausentes respondem com erro.

use super::color::Rgb;
use super::effect::Look;
use super::{log, Ability, Link, Part, PartZone, Source};
use crate::core::http::Client;
use crate::core::ip::is_listening;
use crate::core::{ApiError, Res};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

const BASE: &str = "http://localhost:54235/razer/chromasdk";
const PORT: u16 = 54235;
const JSON: &str = "Content-Type: application/json\r\n";
const NOT_CONNECTED: i64 = 1167;

/// Nome no endereço, tipo, nome na tela, linhas e colunas da grade de cores e o efeito que a aceita.
const DEVICES: [(&str, &str, &str, usize, usize, &str); 6] = [
    ("keyboard", "keyboard", "Teclado Razer", 6, 22, "CHROMA_CUSTOM"),
    ("mouse", "mouse", "Mouse Razer", 9, 7, "CHROMA_CUSTOM2"),
    ("mousepad", "mousemat", "Mousepad Razer", 1, 15, "CHROMA_CUSTOM"),
    ("headset", "headset", "Headset Razer", 1, 5, "CHROMA_CUSTOM"),
    ("keypad", "keypad", "Keypad Razer", 4, 5, "CHROMA_CUSTOM"),
    ("chromalink", "accessory", "Aparelhos Chroma Link", 1, 5, "CHROMA_CUSTOM"),
];

#[derive(Deserialize)]
struct Session {
    uri: Option<String>,
    result: Option<i64>,
}

pub struct Chroma {
    base: Client,
    session: Option<(Client, String)>,
    parts: Vec<Part>,
}

/// O serviço da Razer está esperando conexões?
pub fn is_up() -> bool {
    is_listening(PORT)
}

impl Chroma {
    /// Devolve também a versão informada pelo serviço.
    pub fn open() -> Res<(Self, String)> {
        let base = Client::local(BASE, 3000)?;
        let info: Value = serde_json::from_str(&base.request("GET", "", "", &[])?.text(1 << 16)?)?;
        let version = info["version"].as_str().unwrap_or_default().to_string();
        log::add(Source::Chroma, format!("GET /razer/chromasdk: versão {version}"));
        let parts = DEVICES.iter().map(|(id, kind, name, h, w, _)| Part {
            key: format!("chroma:{id}"),
            source: Source::Chroma,
            name: name.to_string(),
            vendor: "Razer".into(),
            kind,
            zones: vec![PartZone {
                name: name.to_string(),
                start: 0,
                count: h * w,
                leds: (h * w) as u32,
                min: 0,
                max: 0,
            }],
            pos: (0..h * w).map(|i| (i % w) as f32 / (w - 1) as f32).collect(),
            ability: Ability::PerLed,
            native: vec![],
            info: vec![("Endereço", format!("/chromasdk/{id}")), ("Grade", format!("{h} × {w}"))],
        });
        Ok((Self { base, session: None, parts: parts.collect() }, version))
    }

    fn call(&mut self, method: &str, path: &str, body: &str) -> Res<String> {
        if self.session.is_none() {
            let hello = json!({
                "title": "alkaline",
                "description": "Suíte de diagnóstico e controle do PC",
                "author": { "name": "alkaline", "contact": "alkaline" },
                "device_supported": DEVICES.map(|d| d.0),
                "category": "application",
            });
            let r = self.base.request("POST", "", JSON, hello.to_string().as_bytes())?.text(1 << 16)?;
            let s: Session = serde_json::from_str(&r)?;
            let uri = s.uri.filter(|_| s.result.unwrap_or(0) == 0).ok_or_else(|| {
                ApiError::new("O Chroma recusou a conexão. No Synapse, ative o Chroma Connect e os apps do Chroma.")
            })?;
            log::add(Source::Chroma, format!("POST /razer/chromasdk: sessão em {uri}"));
            let path = uri.splitn(4, '/').nth(3).map(|p| format!("/{p}")).unwrap_or_default();
            self.session = Some((Client::local(&uri, 3000)?, path));
            // O serviço ignora comandos no primeiro instante da sessão.
            std::thread::sleep(Duration::from_millis(1000));
        }
        let (c, root) = self.session.as_ref().expect("sessão aberta acima");
        c.request(method, &format!("{root}{path}"), JSON, body.as_bytes())?.text(1 << 16)
    }
}

/// Corpo do pedido: uma cor só, ou a grade inteira.
fn effect(device: usize, colors: &[Rgb]) -> Value {
    let (_, _, _, h, w, custom) = DEVICES[device];
    match colors {
        [first, rest @ ..] if rest.iter().all(|c| c == first) => {
            json!({ "effect": "CHROMA_STATIC", "param": { "color": first.bgr() } })
        }
        _ if h == 1 => json!({ "effect": custom, "param": colors.iter().map(|c| c.bgr()).collect::<Vec<_>>() }),
        _ => {
            let rows = colors.chunks(w).map(|r| r.iter().map(|c| c.bgr()).collect::<Vec<_>>());
            json!({ "effect": custom, "param": rows.collect::<Vec<_>>() })
        }
    }
}

impl Link for Chroma {
    fn source(&self) -> Source {
        Source::Chroma
    }
    fn parts(&self) -> &[Part] {
        &self.parts
    }
    fn pace(&self) -> Duration {
        Duration::from_millis(66)
    }

    fn paint(&mut self, part: usize, colors: &[Rgb]) -> Res<()> {
        let r = self.call("PUT", &format!("/{}", DEVICES[part].0), &effect(part, colors).to_string())?;
        let v: Value = serde_json::from_str(&r)?;
        match v["result"].as_i64() {
            Some(0) | None => Ok(()),
            Some(NOT_CONNECTED) => Err(ApiError::unsupported("Nenhum aparelho deste tipo está conectado.")),
            Some(e) => Err(ApiError::unsupported(format!("O Chroma recusou o efeito (código {e})."))),
        }
    }

    fn native(&mut self, _: usize, _: &Look) -> Res<bool> {
        Ok(false)
    }

    /// O serviço só devolve tudo de uma vez; até lá, a peça solta fica apagada.
    fn release(&mut self, part: usize) -> Res<()> {
        if self.session.is_some() {
            self.call("PUT", &format!("/{}", DEVICES[part].0), r#"{"effect":"CHROMA_NONE"}"#)?;
        }
        Ok(())
    }

    fn close(&mut self) {
        if let Some((c, root)) = self.session.take() {
            log::add(Source::Chroma, "DELETE da sessão: o Synapse volta a controlar os aparelhos.");
            let _ = c.request("DELETE", &root, JSON, &[]);
        }
    }

    /// Sem este sinal o serviço encerra a sessão em 15 s.
    fn idle(&mut self) -> Res<bool> {
        if self.session.is_some() {
            self.call("PUT", "/heartbeat", "")?;
        } else if !is_up() {
            return Err(ApiError::new("O serviço do Razer Chroma foi encerrado."));
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cor_unica_usa_o_efeito_mais_leve() {
        let v = effect(0, &[Rgb::new(255, 0, 16); 132]);
        assert_eq!(v, json!({ "effect": "CHROMA_STATIC", "param": { "color": 0x10_00_FF } }));
    }

    #[test]
    fn grade_segue_o_formato_de_cada_aparelho() {
        let many = |n: usize| (0..n).map(|i| Rgb::new(i as u8, 0, 0)).collect::<Vec<_>>();
        let k = effect(0, &many(132));
        assert_eq!(k["effect"], "CHROMA_CUSTOM");
        assert_eq!(k["param"].as_array().unwrap().len(), 6);
        assert_eq!(k["param"][5].as_array().unwrap().len(), 22);
        assert_eq!(k["param"][1][0], 22);
        let m = effect(1, &many(63));
        assert_eq!((m["effect"].as_str(), m["param"].as_array().unwrap().len()), (Some("CHROMA_CUSTOM2"), 9));
        let h = effect(3, &many(5));
        assert_eq!(h["param"], json!([0, 1, 2, 3, 4]));
    }
}
