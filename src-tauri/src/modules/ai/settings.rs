//! What the person chose in the Local AI pillar, in `ai.json`. A damaged file goes back to the defaults, piece by piece.

use super::runs::Missing;
use crate::core::llm::Cache;
use crate::core::runtime::Backend;
use crate::core::{paths, win, Ctx, Res};
use crate::i18n::{msg, Currency};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

const FILE: &str = "ai.json";
static LOCK: Mutex<()> = Mutex::new(());
/// The server consults the limits every second. The file is only read the first time.
static CACHE: Mutex<Option<(PathBuf, Settings)>> = Mutex::new(None);
/// The default port of llama-server since version 0.7, of October 2026. It was 8080 before.
pub const PORT: u16 = 9931;

/// How the managed server opens the model. `None` = alkaline chooses for this PC.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    pub model: Option<PathBuf>,
    pub port: u16,
    pub context: u32,
    pub gpu_layers: Option<u32>,
    pub cpu_moe: Option<u32>,
    pub threads: Option<u32>,
    pub cache: Cache,
    pub flash: bool,
    pub backend: Option<Backend>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            model: None,
            port: PORT,
            context: 8192,
            gpu_layers: None,
            cpu_moe: None,
            threads: None,
            cache: Cache::F16,
            flash: true,
            backend: None,
        }
    }
}

impl Options {
    /// The same choices for another model. The number of layers only makes sense for the model it was chosen for.
    pub fn with_model(self, model: PathBuf) -> Self {
        let same = self.model.as_ref() == Some(&model);
        Self {
            gpu_layers: self.gpu_layers.filter(|_| same),
            cpu_moe: self.cpu_moe.filter(|_| same),
            model: Some(model),
            ..self
        }
    }
}

/// Temperature limits during inference, in °C.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Guard {
    pub on: bool,
    pub gpu: f64,
    pub cpu: f64,
    /// Stops the server instead of only warning.
    pub stop: bool,
}

impl Default for Guard {
    fn default() -> Self {
        Self { on: true, gpu: 87.0, cpu: 98.0, stop: false }
    }
}

/// How the next word is chosen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Sampling {
    pub temperature: f64,
    pub top_p: f64,
    pub top_k: u32,
    pub min_p: f64,
    pub repeat_penalty: f64,
    pub max_tokens: u32,
    /// The same seed gives the same answer again.
    pub seed: Option<u32>,
    /// Lets the models that reason do it before answering.
    pub think: bool,
    pub system: String,
    /// How Ollama opens the model: size of the conversation, layers on the card and threads. `None` = Ollama chooses.
    pub context: Option<u32>,
    pub gpu_layers: Option<u32>,
    pub threads: Option<u32>,
}

impl Default for Sampling {
    fn default() -> Self {
        Self {
            temperature: 0.7,
            top_p: 0.95,
            top_k: 40,
            min_p: 0.05,
            repeat_penalty: 1.0,
            max_tokens: 1024,
            seed: None,
            think: true,
            system: String::new(),
            context: None,
            gpu_layers: None,
            threads: None,
        }
    }
}

/// Price of an online service, per million tokens, in the currency of the app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Price {
    pub input: f64,
    pub output: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Prices {
    pub currency: Currency,
    pub small: Price,
    pub medium: Price,
    pub large: Price,
}

/// What the managed server has already done, added up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Totals {
    pub since: u64,
    pub prompt: u64,
    pub tokens: u64,
    pub seconds: f64,
    /// Energy above the idle PC, in watt-hours.
    pub wh: f64,
    /// Tokens written while the energy was being measured.
    pub measured: u64,
    pub missing: Missing,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Share {
    pub port: u16,
    /// Password in the address of the QR code.
    pub code: String,
}

impl Default for Share {
    fn default() -> Self {
        Self { port: 9935, code: String::new() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Other folders with models.
    pub folders: Vec<PathBuf>,
    /// Folder with the most models in the last scan.
    pub main: Option<PathBuf>,
    pub server: Options,
    pub guard: Guard,
    pub sampling: Sampling,
    pub prices: Option<Prices>,
    pub totals: Totals,
    pub share: Share,
    /// Other local ports to check.
    pub ports: Vec<u16>,
    /// Reading speed of each drive with a real model, in MB/s, by the name of the drive.
    pub drives: BTreeMap<String, f64>,
}

/// Reads each part on its own: a damaged one doesn't take the others with it.
fn parse(v: serde_json::Value) -> Settings {
    fn part<T: serde::de::DeserializeOwned + Default>(v: &serde_json::Value, key: &str) -> T {
        v.get(key).and_then(|p| serde_json::from_value(p.clone()).ok()).unwrap_or_default()
    }
    let s = Settings {
        folders: part(&v, "folders"),
        main: part(&v, "main"),
        server: part(&v, "server"),
        guard: part(&v, "guard"),
        sampling: part(&v, "sampling"),
        prices: part(&v, "prices"),
        totals: part(&v, "totals"),
        share: part(&v, "share"),
        ports: part(&v, "ports"),
        drives: part(&v, "drives"),
    };
    s.checked()
}

impl Settings {
    /// Keeps every number inside what the screens and the programs accept.
    fn checked(mut self) -> Self {
        let port = |p: u16, default: u16| if p >= 1024 { p } else { default };
        let o = &mut self.server;
        o.port = port(o.port, PORT);
        o.context = o.context.clamp(512, 1 << 20);
        o.threads = o.threads.map(|t| t.clamp(1, 256));
        self.share.port = port(self.share.port, Share::default().port);
        let g = &mut self.guard;
        let limit = |v: f64, default: f64| if v.is_finite() { v.clamp(60.0, 105.0) } else { default };
        (g.gpu, g.cpu) = (limit(g.gpu, Guard::default().gpu), limit(g.cpu, Guard::default().cpu));
        let s = &mut self.sampling;
        let within =
            |v: f64, low: f64, high: f64, default: f64| if v.is_finite() { v.clamp(low, high) } else { default };
        let d = Sampling::default();
        s.temperature = within(s.temperature, 0.0, 2.0, d.temperature);
        s.top_p = within(s.top_p, 0.0, 1.0, d.top_p);
        s.min_p = within(s.min_p, 0.0, 1.0, d.min_p);
        s.repeat_penalty = within(s.repeat_penalty, 1.0, 2.0, d.repeat_penalty);
        s.top_k = s.top_k.min(200);
        s.max_tokens = s.max_tokens.clamp(16, 32_768);
        s.context = s.context.map(|n| n.clamp(512, 1 << 20));
        s.gpu_layers = s.gpu_layers.map(|n| n.min(999));
        s.threads = s.threads.map(|n| n.clamp(1, 256));
        self.ports.retain(|p| *p > 0);
        self.ports.sort_unstable();
        self.ports.dedup();
        self.ports.truncate(16);
        self.folders.truncate(32);
        self.drives.retain(|_, v| v.is_finite() && *v > 0.0);
        self
    }
}

pub fn read(ctx: &Ctx) -> Settings {
    let path = ctx.paths.file(FILE);
    let mut c = CACHE.lock();
    match c.as_ref() {
        Some((p, s)) if *p == path => s.clone(),
        _ => {
            let s = parse(paths::read_json(&path).unwrap_or_default());
            *c = Some((path, s.clone()));
            s
        }
    }
}

pub fn update<R>(ctx: &Ctx, f: impl FnOnce(&mut Settings) -> R) -> Res<R> {
    let _g = LOCK.lock();
    let mut s = read(ctx);
    let r = f(&mut s);
    let (path, s) = (ctx.paths.file(FILE), s.checked());
    paths::write_json(&path, &s)?;
    *CACHE.lock() = Some((path, s));
    Ok(r)
}

/// Where this PC keeps its models: the drive that matters for the loading time.
pub fn models_folder(ctx: &Ctx) -> PathBuf {
    read(ctx)
        .main
        .unwrap_or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\")))
}

/// Starting prices of the comparison, per million tokens. They are round numbers of the usual ranges in December 2026, not
/// of one service, and the person can change them. The rates of the currencies are from the same month.
pub fn starting_prices(currency: Currency) -> Prices {
    let rate = match currency {
        Currency::Usd => 1.0,
        Currency::Eur => 0.87,
        Currency::Brl => 5.65,
    };
    let p = |input: f64, output: f64| Price { input: input * rate, output: output * rate };
    Prices { currency, small: p(0.1, 0.5), medium: p(2.0, 10.0), large: p(5.0, 25.0) }
}

/// The settings as the screens use them.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    #[serde(flatten)]
    pub settings: Settings,
    pub cloud: Prices,
}

pub fn prices(ctx: &Ctx, s: &Settings) -> Prices {
    let currency = ctx.config().currency;
    s.prices.filter(|p| p.currency == currency).unwrap_or_else(|| starting_prices(currency))
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<View> {
    let settings = read(ctx);
    Ok(View { cloud: prices(ctx, &settings), settings })
}

/// Only what changed.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Patch {
    pub folders: Option<Vec<PathBuf>>,
    pub server: Option<Options>,
    pub guard: Option<Guard>,
    pub sampling: Option<Sampling>,
    pub prices: Option<Prices>,
    pub ports: Option<Vec<u16>>,
}

pub fn save(ctx: &Arc<Ctx>, p: Patch) -> Res<View> {
    if let Some(bad) = p.folders.iter().flatten().find(|f| !f.is_absolute()) {
        return Err(crate::core::ApiError::invalid(msg::ai_bad_folder(bad.display().to_string())));
    }
    update(ctx, |s| {
        if let Some(v) = p.folders {
            s.folders = v;
        }
        if let Some(v) = p.server {
            s.server = v;
        }
        if let Some(v) = p.guard {
            s.guard = v;
        }
        if let Some(v) = p.sampling {
            s.sampling = v;
        }
        if let Some(v) = p.prices {
            s.prices = Some(v);
        }
        if let Some(v) = p.ports {
            s.ports = v;
        }
    })?;
    super::hardware::forget();
    status(ctx, ())
}

/// Starts counting tokens and energy again.
pub fn reset_totals(ctx: &Arc<Ctx>, _: ()) -> Res<View> {
    update(ctx, |s| {
        s.totals = Totals { since: win::now_ms(), ..Default::default() };
        // The minutes of the server that is on would come back with the next save.
        super::server::settle();
    })?;
    status(ctx, ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ctx(tag: &str) -> Arc<Ctx> {
        Ctx::new(paths::Paths::at(paths::temp_dir(tag)))
    }

    #[test]
    fn the_layers_chosen_by_hand_belong_to_one_model() {
        let o = Options { model: Some("a.gguf".into()), gpu_layers: Some(20), cpu_moe: Some(3), ..Default::default() };
        let o = Options { context: 4096, ..o };
        assert_eq!(o.clone().with_model("a.gguf".into()), o);
        let other = o.with_model("b.gguf".into());
        assert_eq!((other.gpu_layers, other.cpu_moe, other.context), (None, None, 4096));
        assert_eq!(other.model, Some("b.gguf".into()));
    }

    #[test]
    fn a_damaged_part_does_not_take_the_others() {
        let s = parse(
            json!({ "server": { "port": "abc" }, "guard": { "gpu": 80.0 }, "ports": [5000, 5000, 0], "folders": 3 }),
        );
        assert_eq!(s.server, Options::default());
        assert_eq!((s.guard.gpu, s.guard.cpu), (80.0, Guard::default().cpu));
        assert_eq!(s.ports, [5000]);
        assert!(s.folders.is_empty());
        assert_eq!(parse(json!("garbage")), Settings::default());
    }

    #[test]
    fn numbers_stay_within_reason() {
        let s = parse(json!({
            "server": { "port": 80, "context": 1, "threads": 9999 },
            "guard": { "gpu": 500.0, "cpu": -3.0 },
            "sampling": { "temperature": 50.0, "topP": -1.0, "maxTokens": 0, "topK": 100000 },
        }));
        assert_eq!((s.server.port, s.server.context, s.server.threads), (PORT, 512, Some(256)));
        assert_eq!((s.guard.gpu, s.guard.cpu), (105.0, 60.0));
        assert_eq!(
            (s.sampling.temperature, s.sampling.top_p, s.sampling.max_tokens, s.sampling.top_k),
            (2.0, 0.0, 16, 200)
        );
    }

    #[test]
    fn a_patch_only_changes_what_it_brings() {
        let ctx = ctx("ai-settings");
        let v = save(&ctx, Patch { ports: Some(vec![8081]), ..Default::default() }).unwrap();
        assert_eq!(v.settings.ports, [8081]);
        let v =
            save(&ctx, Patch { guard: Some(Guard { on: false, ..Default::default() }), ..Default::default() }).unwrap();
        assert!(!v.settings.guard.on && v.settings.ports == [8081]);
        assert!(save(&ctx, Patch { folders: Some(vec!["relative".into()]), ..Default::default() }).is_err());
    }

    #[test]
    fn prices_follow_the_currency() {
        let ctx = ctx("ai-prices");
        let mut s = Settings { prices: Some(starting_prices(Currency::Brl)), ..Default::default() };
        // The app is in dollars: the prices typed in reais don't apply.
        assert_eq!(prices(&ctx, &s), starting_prices(Currency::Usd));
        let mine = Prices { small: Price { input: 1.0, output: 2.0 }, ..starting_prices(Currency::Usd) };
        s.prices = Some(mine);
        assert_eq!(prices(&ctx, &s), mine);
    }
}
