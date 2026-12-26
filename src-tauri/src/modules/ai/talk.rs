//! A question to a local model and the answer as it's written, in the languages that the servers understand: the one of
//! OpenAI (llama.cpp, LM Studio, KoboldCpp...), the one of Ollama, and the little that GPT4All accepts of the first.

use super::ports::{self, Kind};
use super::settings::Sampling;
use crate::core::local::{Call, Place};
use crate::core::{fmt, ApiError, Res};
use crate::i18n::msg;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::time::{Duration, Instant};

/// Ollama loads the model before answering, in silence. On a hard drive it takes minutes.
const SILENCE: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Who {
    System,
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Who,
    pub content: String,
}

/// Who answers.
#[derive(Clone, Debug)]
pub struct Server {
    pub at: Place,
    pub kind: Kind,
    pub model: Option<String>,
    /// Ollama frees the memory right after the answer, instead of keeping the model for the next question.
    pub once: bool,
}

impl Server {
    /// A llama-server that alkaline opened.
    pub fn own(port: u16, model: &str) -> Self {
        Self { at: port.into(), kind: Kind::Llama, model: Some(model.into()), once: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum End {
    /// The model finished what it had to say.
    Done,
    /// It reached the limit of tokens.
    Length,
    /// The person stopped it.
    Stopped,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Stats {
    /// Milliseconds until the first word, without the time of opening the model.
    pub first: Option<f64>,
    /// Tokens per second of writing and of reading the question.
    pub speed: Option<f64>,
    pub reading: Option<f64>,
    /// Tokens of the question and of the answer.
    pub prompt: Option<u32>,
    pub tokens: Option<u32>,
    /// Tokens of the question that were still in the memory from the previous one.
    #[serde(skip)]
    pub cached: u32,
    /// Seconds loading the model, when the server says.
    pub load: Option<f64>,
    /// The server doesn't count the tokens: they are the pieces that arrived.
    pub approx: bool,
    pub end: Option<End>,
}

pub enum Piece<'a> {
    /// Tokens of the question already read, out of the total.
    Reading(u32, u32),
    Thinking(&'a str),
    Text(&'a str),
}

/// Asks and gives each piece as soon as it arrives. The numbers go with every piece.
pub fn ask(
    to: &Server,
    messages: &[Message],
    s: &Sampling,
    cancelled: &dyn Fn() -> bool,
    each: &mut dyn FnMut(Piece, &Stats),
) -> Res<Stats> {
    let native = to.kind == Kind::Ollama;
    let model = to.model.clone().unwrap_or_default();
    if native && !ports::ollama_models(&to.at).contains(&model) {
        return Err(ApiError::invalid(msg::ai_online_model()));
    }
    let chat = to.at.page("/chat/completions");
    let (path, body) = match to.kind {
        Kind::Ollama => ("/api/chat", ollama(&model, messages, s, to.once)),
        Kind::Gpt4all => (chat.as_str(), gpt4all(&model, messages, s)),
        kind => (chat.as_str(), openai(&model, messages, s, kind == Kind::Llama)),
    };
    let body = body.to_string();
    let (began, stats) = (Instant::now(), Stats::default());
    let mut r = Reader { began, first: None, pieces: 0, stats, done: false, opens: native };
    let call = Call { cancelled, ..Call::post(&to.at, path, &body, SILENCE) };
    let answer = match call.send() {
        Err(_) if cancelled() => return Ok(r.stopped()),
        r => r?,
    };
    if answer.status != 200 {
        let status = answer.status;
        let v: Value = answer.text().ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        return Err(refusal(&v).unwrap_or_else(|| ApiError::new(msg::local_refused(status))));
    }
    if to.kind == Kind::Gpt4all {
        return match answer.text() {
            Err(_) if cancelled() => Ok(r.stopped()),
            t => {
                r.whole(&serde_json::from_str(&t?)?, each);
                Ok(r.stats)
            }
        };
    }
    let mut failure = None;
    let read = answer.lines(&mut |l| {
        // The language of OpenAI puts "data: " before each piece, and the one of Ollama doesn't.
        let l = l.strip_prefix("data:").unwrap_or(l).trim();
        if l == "[DONE]" {
            r.done = true;
            return false;
        }
        let Ok(v) = serde_json::from_str::<Value>(l) else { return true };
        if let Some(e) = refusal(&v) {
            failure = Some(e);
            return false;
        }
        if native {
            r.ollama(&v, each);
        } else {
            r.openai(&v, each);
        }
        !(native && r.done)
    });
    if cancelled() {
        return Ok(r.stopped());
    }
    if let Some(e) = failure {
        return Err(e);
    }
    read?;
    if !r.done && r.stats.end.is_none() {
        return Err(ApiError::new(msg::ai_no_answer()));
    }
    Ok(r.stats)
}

fn openai(model: &str, messages: &[Message], s: &Sampling, llama: bool) -> Value {
    let mut b = json!({
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
        "temperature": s.temperature,
        "top_p": s.top_p,
        "top_k": s.top_k,
        "min_p": s.min_p,
        "repeat_penalty": s.repeat_penalty,
        "max_tokens": s.max_tokens,
    });
    let extra = b.as_object_mut().expect("it's an object");
    if !model.is_empty() {
        extra.insert("model".into(), model.into());
    }
    if let Some(seed) = s.seed {
        extra.insert("seed".into(), seed.into());
    }
    if llama {
        extra.insert("timings_per_token".into(), true.into());
        extra.insert("return_progress".into(), true.into());
    }
    if !s.think {
        extra.insert("chat_template_kwargs".into(), json!({ "enable_thinking": false }));
    }
    b
}

fn ollama(model: &str, messages: &[Message], s: &Sampling, once: bool) -> Value {
    let mut options = Map::new();
    let mut set = |k: &str, v: Value| options.insert(k.into(), v);
    set("temperature", s.temperature.into());
    set("top_p", s.top_p.into());
    set("top_k", s.top_k.into());
    set("min_p", s.min_p.into());
    set("repeat_penalty", s.repeat_penalty.into());
    set("num_predict", s.max_tokens.into());
    let open = [("num_ctx", s.context), ("num_gpu", s.gpu_layers), ("num_thread", s.threads)];
    for (k, v) in open.into_iter().chain([("seed", s.seed)]) {
        if let Some(v) = v {
            set(k, v.into());
        }
    }
    let mut b = json!({ "model": model, "messages": messages, "stream": true, "options": options });
    if !s.think {
        // Models that don't think accept "false" and refuse "true".
        b["think"] = false.into();
    }
    if once {
        b["keep_alive"] = 0.into();
    }
    b
}

/// GPT4All refuses a question with anything that it doesn't know, and only answers when the whole text is ready.
fn gpt4all(model: &str, messages: &[Message], s: &Sampling) -> Value {
    json!({
        "model": model,
        "messages": messages,
        "temperature": s.temperature,
        "top_p": s.top_p,
        "min_p": s.min_p,
        "max_tokens": s.max_tokens,
    })
}

/// The error that a server describes, if there is one.
pub fn refusal(v: &Value) -> Option<ApiError> {
    let e = v.get("error").filter(|e| !e.is_null())?;
    let n = |k: &str| e[k].as_u64();
    if let (Some("exceed_context_size_error"), Some(tokens), Some(context)) =
        (e["type"].as_str(), n("n_prompt_tokens"), n("n_ctx"))
    {
        let text = |n: u64| fmt::num(n as f64, 0);
        return Some(ApiError::new(msg::ai_too_long(text(tokens), text(context))));
    }
    if e["type"].as_str() == Some("unavailable_error") {
        return Some(ApiError::new(msg::ai_still_loading()));
    }
    let said = e.as_str().or(e["message"].as_str()).unwrap_or("?");
    // An answer of another program: it can be anything.
    let said: String = said.chars().filter(|c| !c.is_control()).take(300).collect();
    Some(ApiError::new(msg::ai_server_refused(said)))
}

struct Reader {
    began: Instant,
    first: Option<Instant>,
    pieces: u32,
    stats: Stats,
    done: bool,
    /// The wait may include the opening of the model, and only the last piece tells how long that took.
    opens: bool,
}

impl Reader {
    fn piece(&mut self, thinking: bool, text: &str, each: &mut dyn FnMut(Piece, &Stats)) {
        if text.is_empty() {
            return;
        }
        let now = Instant::now();
        let first = *self.first.get_or_insert(now);
        if !self.opens {
            self.stats.first.get_or_insert((now - self.began).as_secs_f64() * 1000.0);
        }
        self.pieces += 1;
        if self.stats.tokens.is_none() || self.stats.approx {
            // Until the server counts them, each piece is about one token.
            let t = (now - first).as_secs_f64();
            self.stats.approx = true;
            self.stats.tokens = Some(self.pieces);
            self.stats.speed = (t > 0.2).then(|| f64::from(self.pieces - 1) / t);
        }
        each(if thinking { Piece::Thinking(text) } else { Piece::Text(text) }, &self.stats);
    }

    fn openai(&mut self, v: &Value, each: &mut dyn FnMut(Piece, &Stats)) {
        let u32 = |v: &Value| v.as_u64().map(|n| n as u32);
        let t = &v["timings"];
        if let Some(tokens) = u32(&t["predicted_n"]) {
            let rate = |v: &Value| v.as_f64().filter(|s| s.is_finite() && *s > 0.0);
            let s = &mut self.stats;
            s.approx = false;
            s.tokens = Some(tokens);
            // The first token doesn't have a speed yet.
            s.speed = rate(&t["predicted_per_second"]).filter(|_| tokens > 1).or(s.speed);
            s.reading = rate(&t["prompt_per_second"]).or(s.reading);
            s.cached = u32(&t["cache_n"]).unwrap_or(0);
            s.prompt = u32(&t["prompt_n"]).map(|n| n + s.cached);
        } else if let Some(tokens) = u32(&v["usage"]["completion_tokens"]) {
            let s = &mut self.stats;
            (s.tokens, s.prompt, s.approx) = (Some(tokens), u32(&v["usage"]["prompt_tokens"]), false);
            if let Some(t) = self.first.map(|f| f.elapsed().as_secs_f64()).filter(|t| *t > 0.0 && tokens > 1) {
                s.speed = Some(f64::from(tokens - 1) / t);
            }
        }
        let p = &v["prompt_progress"];
        if let (Some(done), Some(total)) = (u32(&p["processed"]), u32(&p["total"])) {
            each(Piece::Reading(done, total), &self.stats);
        }
        let choice = &v["choices"][0];
        let text = |k: &str| choice["delta"][k].as_str().unwrap_or("");
        let thinking = if text("reasoning_content").is_empty() { text("reasoning") } else { text("reasoning_content") };
        self.piece(true, thinking, each);
        self.piece(false, text("content"), each);
        match choice["finish_reason"].as_str() {
            Some("length") => self.stats.end = Some(End::Length),
            Some(_) => self.stats.end = Some(End::Done),
            None => {}
        }
    }

    fn ollama(&mut self, v: &Value, each: &mut dyn FnMut(Piece, &Stats)) {
        let text = |k: &str| v["message"][k].as_str().unwrap_or("");
        self.piece(true, text("thinking"), each);
        self.piece(false, text("content"), each);
        if v["done"] != true {
            return;
        }
        self.done = true;
        let s = &mut self.stats;
        // Times in nanoseconds.
        let seconds = |k: &str| v[k].as_f64().map(|n| n / 1e9).filter(|t| *t > 0.0);
        let count = |k: &str| v[k].as_u64().map(|n| n as u32);
        let rate = |n: Option<u32>, t: Option<f64>| Some(f64::from(n?) / t?);
        s.load = seconds("load_duration");
        let waited = self.first.map(|f| (f - self.began).as_secs_f64() - s.load.unwrap_or(0.0));
        s.first = waited.map(|t| t.max(0.0) * 1000.0);
        s.prompt = count("prompt_eval_count");
        s.cached = count("prompt_eval_cached_count").unwrap_or(0);
        let read = s.prompt.map(|p| p.saturating_sub(s.cached)).filter(|n| *n > 0);
        s.reading = rate(read, seconds("prompt_eval_duration"));
        if let Some(n) = count("eval_count") {
            (s.tokens, s.approx) = (Some(n), false);
            s.speed = rate(Some(n), seconds("eval_duration")).or(s.speed);
        }
        s.end = Some(if v["done_reason"] == "length" { End::Length } else { End::Done });
    }

    /// An answer that arrives all at once. Nobody knows when its first word was ready.
    fn whole(&mut self, v: &Value, each: &mut dyn FnMut(Piece, &Stats)) {
        let count = |k: &str| v["usage"][k].as_u64().map(|n| n as u32);
        let choice = &v["choices"][0];
        let end = if choice["finish_reason"] == "length" { End::Length } else { End::Done };
        self.stats =
            Stats { tokens: count("completion_tokens"), prompt: count("prompt_tokens"), end: Some(end), ..self.stats };
        each(Piece::Text(choice["message"]["content"].as_str().unwrap_or_default().trim_start()), &self.stats);
    }

    fn stopped(mut self) -> Stats {
        self.stats.end = Some(End::Stopped);
        self.stats
    }
}

#[cfg(test)]
mod tests {
    use super::super::ports::sample;
    use super::*;
    use crate::core::local::sample::server;
    use crate::i18n::Key;

    fn user(text: &str) -> Vec<Message> {
        vec![Message { role: Who::User, content: text.into() }]
    }

    fn all(to: &Server) -> (Res<Stats>, String, String, Vec<(u32, u32)>) {
        let (mut text, mut thinking, mut reading) = (String::new(), String::new(), vec![]);
        let r = ask(to, &user("Hi"), &Sampling::default(), &|| false, &mut |p, _| match p {
            Piece::Reading(a, b) => reading.push((a, b)),
            Piece::Thinking(t) => thinking.push_str(t),
            Piece::Text(t) => text.push_str(t),
        });
        (r, text, thinking, reading)
    }

    #[test]
    fn reads_the_stream_of_llama_cpp() {
        // Pieces of a real answer of llama-server 1.2 with a model that thinks.
        let (port, asked) = server(
            vec![
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n",
                "data: {\"choices\":[{\"finish_reason\":null,\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":null}}],\"timings\":{\"cache_n\":0,\"prompt_n\":0,\"predicted_n\":0,\"predicted_ms\":0.0},\"prompt_progress\":{\"total\":8,\"cache\":0,\"processed\":0,\"time_ms\":0}}\n\n",
                "data: {\"choices\":[{\"finish_reason\":null,\"index\":0,\"delta\":{\"reasoning_content\":\"Hmm\"}}],\"timings\":{\"cache_n\":3,\"prompt_n\":5,\"prompt_per_second\":70.0,\"predicted_n\":1,\"predicted_per_second\":1000000.0}}\n\n",
                "data: {\"choices\":[{\"finish_reason\":null,\"index\":0,\"delta\":{\"content\":\"Olá\"}}],\"timings\":{\"cache_n\":3,\"prompt_n\":5,\"prompt_per_second\":70.0,\"predicted_n\":2,\"predicted_per_second\":21.5}}\n\n",
                "data: {\"choices\":[{\"finish_reason\":\"length\",\"index\":0,\"delta\":{}}],\"timings\":{\"cache_n\":3,\"prompt_n\":5,\"prompt_per_second\":70.0,\"predicted_n\":2,\"predicted_per_second\":21.5}}\n\ndata: [DONE]\n\n",
            ],
            20,
        );
        let (r, text, thinking, reading) =
            all(&Server { at: port.into(), kind: Kind::Llama, model: None, once: false });
        let s = r.unwrap();
        assert_eq!((text.as_str(), thinking.as_str(), reading), ("Olá", "Hmm", vec![(0, 8)]));
        assert_eq!((s.speed, s.reading, s.prompt, s.tokens), (Some(21.5), Some(70.0), Some(8), Some(2)));
        assert_eq!((s.end, s.approx), (Some(End::Length), false));
        assert!(s.first.is_some());
        let asked = asked.join().unwrap();
        assert!(
            asked.starts_with("POST /v1/chat/completions") && asked.contains("\"return_progress\":true"),
            "{asked}"
        );
        assert!(!asked.contains("\"model\"") && !asked.contains("enable_thinking"), "{asked}");
    }

    #[test]
    fn a_server_that_does_not_count_gives_an_approximation() {
        let (port, _t) = server(
            vec![
                "HTTP/1.1 200 OK\r\n\r\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"b\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
            ],
            150,
        );
        let (r, text, ..) = all(&Server { at: port.into(), kind: Kind::Openai, model: Some("m".into()), once: false });
        let s = r.unwrap();
        assert_eq!((text.as_str(), s.tokens, s.approx, s.end), ("ab", Some(2), true, Some(End::Done)));
    }

    #[test]
    fn asks_gpt4all_only_what_it_accepts() {
        let (port, asked) = server(
            vec![
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n",
                "{\"choices\":[{\"finish_reason\":\"length\",\"index\":0,\"message\":{\"role\":\"assistant\",\"content\":\" Olá, mundo\"}}],",
                "\"usage\":{\"completion_tokens\":4,\"prompt_tokens\":9,\"total_tokens\":13}}",
            ],
            10,
        );
        let to = Server { at: port.into(), kind: Kind::Gpt4all, model: Some("Llama 3 8B".into()), once: false };
        let (r, text, ..) = all(&to);
        let s = r.unwrap();
        assert_eq!((text.as_str(), s.tokens, s.prompt, s.end), ("Olá, mundo", Some(4), Some(9), Some(End::Length)));
        // The answer came all at once: there is no time of the first word and no speed to tell.
        assert_eq!((s.first, s.speed, s.approx), (None, None, false));
        let asked = asked.join().unwrap();
        for wrong in ["stream", "seed", "top_k", "repeat_penalty", "chat_template_kwargs"] {
            assert!(!asked.contains(wrong), "{wrong} in {asked}");
        }
    }

    #[test]
    fn explains_a_refusal_and_a_cut() {
        let long = "HTTP/1.1 400 Bad Request\r\n\r\n{\"error\":{\"code\":400,\"message\":\"request (60010 tokens) exceeds\",\"type\":\"exceed_context_size_error\",\"n_prompt_tokens\":60010,\"n_ctx\":4096}}";
        let (port, _t) = server(vec![long], 0);
        let e = all(&Server { at: port.into(), kind: Kind::Llama, model: None, once: false }).0.unwrap_err();
        assert!(e.message.has("60,010") && e.message.has("4,096"), "{e}");
        // Right after opening, llama-server answers before the model is in the memory.
        let busy = "HTTP/1.1 503 Service Unavailable\r\n\r\n{\"error\":{\"message\":\"Loading model\",\"type\":\"unavailable_error\",\"code\":503}}";
        let (port, _t) = server(vec![busy], 0);
        let e = all(&Server { at: port.into(), kind: Kind::Llama, model: None, once: false }).0.unwrap_err();
        assert!(e.message.is(Key::ai_still_loading), "{e}");
        let (port, _t) =
            server(vec!["HTTP/1.1 200 OK\r\n\r\n", "data: {\"error\":{\"message\":\"broken\\nthing\"}}\n\n"], 0);
        assert!(all(&Server { at: port.into(), kind: Kind::Llama, model: None, once: false })
            .0
            .unwrap_err()
            .message
            .has("brokenthing"));
        let (port, _t) =
            server(vec!["HTTP/1.1 200 OK\r\n\r\n", "data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n\n"], 0);
        assert!(all(&Server { at: port.into(), kind: Kind::Llama, model: None, once: false }).0.is_err());
    }

    #[test]
    fn nothing_goes_to_the_online_models_of_ollama() {
        let port = sample::server(&[(
            "/api/tags",
            r#"{"models":[{"name":"here:4b"},{"name":"big:120b-cloud"},{"name":"x:cloud"},{"name":"odd:latest","remote_host":"https://ollama.com"}]}"#,
        )]);
        assert_eq!(ports::ollama_models(&port.into()), ["here:4b"]);
        for model in ["big:120b-cloud", "x:cloud", "odd:latest", "unknown"] {
            let e = all(&Server { at: port.into(), kind: Kind::Ollama, model: Some(model.into()), once: false })
                .0
                .unwrap_err();
            assert_eq!(e.message.to_string(), msg::ai_online_model().to_string(), "{model}");
        }
    }

    #[test]
    fn reads_the_answer_of_ollama() {
        // The question went out 2.3 s ago, and 2 s of them were for opening the model.
        let began = Instant::now() - Duration::from_millis(2300);
        let mut r = Reader { began, first: None, pieces: 0, stats: Stats::default(), done: false, opens: true };
        let (mut text, mut thinking) = (String::new(), String::new());
        let mut each = |p: Piece, _: &Stats| match p {
            Piece::Text(t) => text.push_str(t),
            Piece::Thinking(t) => thinking.push_str(t),
            Piece::Reading(..) => {}
        };
        r.ollama(
            &json!({ "message": { "role": "assistant", "content": "", "thinking": "Um" }, "done": false }),
            &mut each,
        );
        r.ollama(&json!({ "message": { "role": "assistant", "content": "Oi" }, "done": false }), &mut each);
        assert_eq!(r.stats.first, None, "until the end, nobody knows how much of the wait was the opening");
        r.ollama(
            &json!({ "message": { "content": "" }, "done": true, "done_reason": "stop", "load_duration": 2_000_000_000u64,
                     "prompt_eval_count": 30, "prompt_eval_cached_count": 10, "prompt_eval_duration": 100_000_000,
                     "eval_count": 50, "eval_duration": 2_500_000_000u64 }),
            &mut each,
        );
        assert_eq!((text.as_str(), thinking.as_str()), ("Oi", "Um"));
        let s = r.stats;
        assert_eq!((s.speed, s.tokens, s.prompt, s.load), (Some(20.0), Some(50), Some(30), Some(2.0)));
        assert!((s.reading.unwrap() - 200.0).abs() < 1e-6 && !s.approx && r.done);
        let first = s.first.unwrap();
        let most = (began.elapsed() - Duration::from_secs(2)).as_secs_f64() * 1000.0;
        assert!((300.0..most).contains(&first), "{first} of {most}");
    }

    #[test]
    fn the_choices_go_in_the_words_of_each_program() {
        let s = Sampling { seed: Some(7), think: false, max_tokens: 99, ..Default::default() };
        let o = ollama("m:4b", &user("Hi"), &s, true);
        assert_eq!((&o["options"]["num_predict"], &o["options"]["seed"]), (&json!(99), &json!(7)));
        assert_eq!((&o["think"], &o["keep_alive"]), (&json!(false), &json!(0)));
        // Without a choice of the person, Ollama decides how to open the model.
        assert!(["num_ctx", "num_gpu", "num_thread"].iter().all(|k| o["options"].get(k).is_none()), "{o}");
        let s = Sampling { context: Some(16_384), gpu_layers: Some(0), threads: Some(6), ..s };
        let o = &ollama("m:4b", &user("Hi"), &s, false)["options"];
        assert_eq!((&o["num_ctx"], &o["num_gpu"], &o["num_thread"]), (&json!(16_384), &json!(0), &json!(6)));
        let o = openai("", &user("Hi"), &s, true);
        assert_eq!((&o["max_tokens"], &o["chat_template_kwargs"]["enable_thinking"]), (&json!(99), &json!(false)));
        assert_eq!(o["messages"][0], json!({ "role": "user", "content": "Hi" }));
    }
}
