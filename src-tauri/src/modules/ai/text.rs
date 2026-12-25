//! How many tokens a text has: counted by the model itself when the managed server is on, or estimated from the letters.

use super::server;
use crate::core::local::Call;
use crate::core::{Ctx, Res};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Deserialize)]
pub struct Args {
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Count {
    pub tokens: u64,
    /// Model that counted. `null` = it's an estimate.
    pub model: Option<String>,
    pub letters: u64,
    pub words: u64,
    /// How many fit in the managed server, when it's on.
    pub context: Option<u32>,
}

pub fn count(_: &Arc<Ctx>, a: Args) -> Res<Count> {
    let on = server::ready();
    let exact = on.as_ref().filter(|_| !a.text.is_empty()).and_then(|l| ask(l.port, &a.text));
    Ok(Count {
        tokens: exact.unwrap_or_else(|| estimate(&a.text)),
        model: on.as_ref().filter(|_| exact.is_some()).map(|l| l.name.clone()),
        letters: a.text.chars().count() as u64,
        words: a.text.split_whitespace().count() as u64,
        context: on.map(|l| l.context),
    })
}

fn ask(port: u16, text: &str) -> Option<u64> {
    let body = json!({ "content": text }).to_string();
    let answer =
        Call::post(port, "/tokenize", &body, Duration::from_secs(5)).send().ok().filter(|a| a.status == 200)?;
    let v: Value = serde_json::from_str(&answer.text().ok()?).ok()?;
    v["tokens"].as_array().map(|t| t.len() as u64)
}

#[derive(Clone, Copy, PartialEq)]
enum Class {
    Line,
    Space,
    Digit,
    /// Chinese, Japanese and Korean: words without spaces.
    Ideogram,
    Latin,
    OtherAlphabet,
    Sign,
}

fn class(c: char) -> Class {
    match c {
        '\n' => Class::Line,
        ' ' | '\t' | '\r' => Class::Space,
        '\u{3040}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' => Class::Ideogram,
        c if c.is_numeric() => Class::Digit,
        c if c.is_alphabetic() && c < '\u{250}' => Class::Latin,
        c if c.is_alphabetic() => Class::OtherAlphabet,
        _ => Class::Sign,
    }
}

/// Calibrated with the vocabulary of 151,000 tokens of the Qwen family: within 15% in English, Portuguese, Spanish, Russian,
/// Chinese and code. Models with a small vocabulary need more tokens.
pub fn estimate(text: &str) -> u64 {
    let all: Vec<char> = text.chars().collect();
    let (mut n, mut i) = (0.0, 0);
    while i < all.len() {
        let k = class(all[i]);
        let mut j = i + 1;
        while j < all.len() && class(all[j]) == k && !matches!(k, Class::Ideogram | Class::Sign) {
            j += 1;
        }
        let len = (j - i) as f64;
        n += match k {
            Class::Line => 1.0,
            // A single space belongs to the word that follows, but not to a number.
            Class::Space if j - i == 1 && all.get(j).is_none_or(|c| class(*c) != Class::Digit) => 0.0,
            Class::Space => 1.0,
            Class::Digit => len,
            Class::Ideogram => 0.55,
            Class::OtherAlphabet => (len / 4.0).max(1.0),
            Class::Latin => {
                let accents = all[i..j].iter().filter(|c| !c.is_ascii()).count() as f64;
                1.0 + ((len - 7.0) / 7.0).max(0.0) + accents * 0.6
            }
            Class::Sign => 0.75,
        };
        i = j;
    }
    n.ceil() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_estimate_is_close_to_a_real_vocabulary() {
        // Counted by llama-server with Qwen 3.5.
        let cases = [
            ("El ordenador portátil se calienta demasiado cuando ejecuto modelos grandes durante mucho tiempo, y los ventiladores hacen ruido. ¿Qué debería revisar primero para bajar la temperatura sin perder velocidad? ", 297.0 / 8.0),
            ("人工智能模型可以在本地电脑上运行，不需要连接互联网。请解释一下显存和内存的区别，以及为什么模型太大时速度会下降。", 232.0 / 8.0),
            ("Искусственный интеллект может работать на локальном компьютере без подключения к интернету. Объясните разницу между видеопамятью и оперативной памятью.", 210.0 / 6.0),
            ("0 7919 15838 23757 31676", 24.0),
        ];
        for (text, real) in cases {
            let e = estimate(text) as f64;
            assert!((e - real).abs() / real < 0.2, "{e} instead of {real}: {text}");
        }
        assert_eq!(estimate(""), 0);
    }

    #[test]
    fn without_the_server_it_says_that_it_is_an_estimate() {
        let ctx = crate::core::Ctx::new(crate::core::paths::Paths::at(crate::core::paths::temp_dir("ai-text")));
        let c = count(&ctx, Args { text: "Olá, mundo novo".into() }).unwrap();
        assert_eq!((c.model, c.letters, c.words), (None, 15, 3));
        assert!(c.tokens >= 4);
    }
}
