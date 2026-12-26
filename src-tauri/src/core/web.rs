//! What the pages opened on the phone share: the look of the app, its language and the security headers. They come in one
//! piece, without anything from outside, and bring no data: that goes only to whoever has the code from the QR code.

use super::fmt::UNITS;
use super::httpd::{Reply, Response};
use crate::i18n::{self, msg, Key, TempUnit, Text};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const STYLE: &str = include_str!("web.css");
const SCRIPT: &str = include_str!("web.js");
const ICON: &[u8] = include_bytes!("../../icons/icon.png");
/// Only its own address, without images, styles or programs from outside.
const POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self' ws:; img-src 'self' data:; media-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// Adds the headers that keep the page inside this PC.
pub fn reply(mut r: Response) -> Reply {
    r.headers.push(("Content-Security-Policy", POLICY.into()));
    r.headers.push(("Referrer-Policy", "no-referrer".into()));
    Reply::Http(r)
}

pub fn icon() -> Reply {
    reply(Response::new(200, "image/png", ICON))
}

/// The page with the look of the app and with its texts.
pub fn page(html: &str, words: &Value) -> Reply {
    reply(Response::html(fill(html, words)))
}

fn fill(html: &str, words: &Value) -> String {
    let page = html.replacen("/* STYLE */", STYLE, 1).replacen("/* SCRIPT */", SCRIPT, 1);
    // Inside a script, `<` could close the tag.
    page.replacen("WORDS", &words.to_string().replace('<', "\\u003c"), 1)
}

/// Texts of a page, still with their gaps: the page fills them in at each reading.
pub fn words(prefix: &str) -> Value {
    let lang = i18n::lang();
    let own = Key::ALL.iter().filter(|k| k.name().starts_with(prefix));
    json!({
        "lang": lang,
        "fahrenheit": i18n::temp_unit() == TempUnit::F,
        "units": UNITS,
        "t": own.map(|k| (k.name(), k.text(lang))).collect::<BTreeMap<_, _>>(),
    })
}

/// Name of a device, from what its browser says.
pub fn device(agent: &str) -> Text {
    [
        ("iPhone", Text::plain("iPhone")),
        ("iPad", Text::plain("iPad")),
        ("Android", Text::plain("Android")),
        ("Windows", msg::remote_windows()),
        ("Macintosh", Text::plain("Mac")),
        ("Linux", msg::remote_linux()),
    ]
    .into_iter()
    .find(|(k, _)| agent.contains(k))
    .map_or_else(msg::remote_browser, |(_, v)| v)
}

#[cfg(test)]
pub mod check {
    use super::*;
    use crate::i18n::Lang;

    /// Every text that a page asks for exists in both languages, and none is left over.
    pub fn texts(html: &str, prefix: &str) {
        let first = |lang, unit| {
            i18n::with(lang, unit, || {
                let page = fill(html, &words(prefix));
                assert!(!page.contains("/* S") && page.contains("--canvas: #1a1d20") && page.contains("const t = "));
                let line = page.lines().find_map(|l| l.trim().strip_prefix("let words = ")).unwrap().to_string();
                serde_json::from_str::<Value>(&line).unwrap()
            })
        };
        let (en, pt) = (first(Lang::En, TempUnit::F), first(Lang::PtBr, TempUnit::C));
        assert_eq!((&en["lang"], &en["fahrenheit"]), (&json!("en"), &json!(true)));
        assert_eq!((&pt["lang"], &pt["fahrenheit"]), (&json!("pt-BR"), &json!(false)));
        assert_ne!(en["t"], pt["t"]);
        // The page keeps numbers and units together with the list of the app.
        assert_eq!(en["units"], json!(UNITS));
        let word = |s: &str| s.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect::<String>();
        let mut asked: Vec<String> = html.match_indices(prefix).map(|(i, _)| word(&html[i..])).collect();
        asked.sort();
        asked.dedup();
        assert_eq!(asked, en["t"].as_object().unwrap().keys().cloned().collect::<Vec<_>>());
    }

    /// The page asks nothing from the internet.
    pub fn alone(html: &str) {
        for bad in ["http://", "https://", "//cdn", "@import", "url("] {
            assert!(!html.contains(bad) || bad == "http://" && html.contains("http://www.w3.org"), "{bad}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_the_device() {
        assert_eq!(device("Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X)"), "iPhone");
        assert_eq!(device("Mozilla/5.0 (Linux; Android 15; Pixel 9)"), "Android");
        assert_eq!(device("curl/8"), "Browser");
    }

    #[test]
    fn the_look_is_the_one_of_the_app() {
        // The same name has the same color in both files. Only the case and the leading zeros differ.
        let app = include_str!("../../../src/index.css");
        let plain = |s: &str| s.replace([' ', '\n'], "").replace("0.", ".").to_lowercase();
        let long = |c: &str| if c == "#fff" { "#ffffff".to_string() } else { c.to_string() };
        let values = |css: &str, theme: &str| -> BTreeMap<String, String> {
            let from = css.find(theme).unwrap();
            let block = &css[from..from + css[from..].find('}').unwrap()];
            let pairs = block[block.find('{').unwrap() + 1..].split(';').filter_map(|p| p.trim().split_once(':'));
            pairs.map(|(k, v)| (k.trim().into(), long(&plain(v.trim())))).collect()
        };
        for (theme, mine) in
            [("[data-theme='dark'] {", ":root {"), ("[data-theme='light'] {", ":root[data-theme='light'] {")]
        {
            let (app, web) = (values(app, theme), values(STYLE, mine));
            for (name, color) in web.iter().filter(|(k, _)| k.starts_with("--")) {
                assert_eq!(app.get(name), Some(color), "{name}");
            }
        }
    }
}
