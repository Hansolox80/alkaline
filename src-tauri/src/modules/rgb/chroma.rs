//! Razer Chroma through the local REST server that Synapse installs (port 54235).
//!
//! Opening a session already erases Razer's effects, so it only starts with the first color sent. The service doesn't
//! say which devices are connected: there is one part for each type, and the missing ones answer with an error.

use super::color::Rgb;
use super::effect::Look;
use super::{log, Ability, Link, Part, PartZone, Source};
use crate::core::http::Client;
use crate::core::ip::is_listening;
use crate::core::{ApiError, Res};
use crate::i18n::{msg, Key};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

const BASE: &str = "http://localhost:54235/razer/chromasdk";
const PORT: u16 = 54235;
const JSON: &str = "Content-Type: application/json\r\n";
const NOT_CONNECTED: i64 = 1167;

/// Name in the address, type, name on screen, rows and columns of the color grid, and the effect that accepts it.
const DEVICES: [(&str, &str, Key, usize, usize, &str); 6] = [
    ("keyboard", "keyboard", Key::razer_keyboard, 6, 22, "CHROMA_CUSTOM"),
    ("mouse", "mouse", Key::razer_mouse, 9, 7, "CHROMA_CUSTOM2"),
    ("mousepad", "mousemat", Key::razer_mousepad, 1, 15, "CHROMA_CUSTOM"),
    ("headset", "headset", Key::razer_headset, 1, 5, "CHROMA_CUSTOM"),
    ("keypad", "keypad", Key::razer_keypad, 4, 5, "CHROMA_CUSTOM"),
    ("chromalink", "accessory", Key::razer_link, 1, 5, "CHROMA_CUSTOM"),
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

/// Is Razer's service waiting for connections?
pub fn is_up() -> bool {
    is_listening(PORT)
}

impl Chroma {
    /// Also returns the version reported by the service.
    pub fn open() -> Res<(Self, String)> {
        let base = Client::local(BASE, 3000)?;
        let info: Value = serde_json::from_str(&base.request("GET", "", "", &[])?.text(1 << 16)?)?;
        let version = info["version"].as_str().unwrap_or_default().to_string();
        log::add(Source::Chroma, msg::rgb_log_chroma(&version));
        let parts = DEVICES.iter().map(|(id, kind, name, h, w, _)| Part {
            key: format!("chroma:{id}"),
            source: Source::Chroma,
            name: (*name).into(),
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
            info: vec![(Key::rgb_address, format!("/chromasdk/{id}")), (Key::rgb_grid, format!("{h} × {w}"))],
        });
        Ok((Self { base, session: None, parts: parts.collect() }, version))
    }

    fn call(&mut self, method: &str, path: &str, body: &str) -> Res<String> {
        if self.session.is_none() {
            let hello = json!({
                "title": "alkaline",
                "description": "PC diagnostics and control suite",
                "author": { "name": "alkaline", "contact": "alkaline" },
                "device_supported": DEVICES.map(|d| d.0),
                "category": "application",
            });
            let r = self.base.request("POST", "", JSON, hello.to_string().as_bytes())?.text(1 << 16)?;
            let s: Session = serde_json::from_str(&r)?;
            let uri =
                s.uri.filter(|_| s.result.unwrap_or(0) == 0).ok_or_else(|| ApiError::new(msg::chroma_refused()))?;
            log::add(Source::Chroma, msg::rgb_log_session(&uri));
            let path = uri.splitn(4, '/').nth(3).map(|p| format!("/{p}")).unwrap_or_default();
            self.session = Some((Client::local(&uri, 3000)?, path));
            // The service ignores commands in the first instant of the session.
            std::thread::sleep(Duration::from_millis(1000));
        }
        let (c, root) = self.session.as_ref().expect("session opened above");
        c.request(method, &format!("{root}{path}"), JSON, body.as_bytes())?.text(1 << 16)
    }
}

/// Body of the request: a single color, or the whole grid.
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
            Some(NOT_CONNECTED) => Err(ApiError::unsupported(msg::chroma_no_device())),
            Some(e) => Err(ApiError::unsupported(msg::chroma_effect(e))),
        }
    }

    fn native(&mut self, _: usize, _: &Look) -> Res<bool> {
        Ok(false)
    }

    /// The service only gives everything back at once; until then, the released part stays dark.
    fn release(&mut self, part: usize) -> Res<()> {
        if self.session.is_some() {
            self.call("PUT", &format!("/{}", DEVICES[part].0), r#"{"effect":"CHROMA_NONE"}"#)?;
        }
        Ok(())
    }

    fn close(&mut self) {
        if let Some((c, root)) = self.session.take() {
            log::add(Source::Chroma, msg::rgb_log_delete());
            let _ = c.request("DELETE", &root, JSON, &[]);
        }
    }

    /// Without this signal the service ends the session in 15 s.
    fn idle(&mut self) -> Res<bool> {
        if self.session.is_some() {
            self.call("PUT", "/heartbeat", "")?;
        } else if !is_up() {
            return Err(ApiError::new(msg::chroma_closed()));
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_color_uses_the_lightest_effect() {
        let v = effect(0, &[Rgb::new(255, 0, 16); 132]);
        assert_eq!(v, json!({ "effect": "CHROMA_STATIC", "param": { "color": 0x10_00_FF } }));
    }

    #[test]
    fn the_grid_follows_the_format_of_each_device() {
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
