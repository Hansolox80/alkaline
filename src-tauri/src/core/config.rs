use super::paths::{read_json, write_json, Paths};
use crate::i18n::{self, Currency, Lang, TempUnit};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    /// "en" or "pt-BR". Missing = the language of Windows.
    #[serde(deserialize_with = "language")]
    pub language: Lang,
    /// The first-run setup was finished or skipped.
    #[serde(rename = "onboarding_completed")]
    pub onboarding_completed: bool,
    /// Asks Windows for Administrator every time the app opens. `main` reads it before any window exists.
    #[serde(rename = "always_admin")]
    pub always_admin: bool,
    /// "dark" or "light"
    pub theme: String,
    pub sidebar_collapsed: bool,
    /// Interval of the continuous telemetry, in ms.
    pub interval_ms: u64,
    /// The close button minimizes to the tray instead of exiting.
    pub close_to_tray: bool,
    pub start_minimized: bool,
    pub blackbox_enabled: bool,
    /// The Health Audit runs by itself when the dashboard opens.
    pub audit_on_open: bool,
    #[serde(deserialize_with = "temperature_unit")]
    pub temperature_unit: TempUnit,
    #[serde(deserialize_with = "currency")]
    pub currency: Currency,
    /// Price of one kWh, in `currency`.
    pub kwh_price: f64,
    /// Efficiency of the power supply, in %.
    pub psu_efficiency: f64,
    /// Hours of use per day, for the monthly estimate.
    pub hours_per_day: f64,
    /// Draw of the rest of the PC (motherboard, RAM, drives, laptop display) in W; there is no sensor for it. Missing =
    /// automatic value for the type of PC.
    pub other_watts: Option<f64>,
    /// Allows querying the dedicated GPU even while it sleeps (hybrid laptops).
    pub wake_dgpu: bool,
    pub ping_targets: Vec<PingTarget>,
    pub overlay: OverlayConfig,
    pub widget: WidgetConfig,
    pub remote: RemoteConfig,
    pub serial: SerialConfig,
    pub ai: AiConfig,
    pub howmanyfps_key: String,
    pub howmanyfps_url: String,
    /// How the key is sent: "bearer" or "x-api-key".
    pub howmanyfps_auth: String,
    pub last_tab: String,
    pub window: Option<WindowBounds>,
}

fn language<'de, D: Deserializer<'de>>(d: D) -> Result<Lang, D::Error> {
    i18n::or_default(d, Lang::of_windows())
}

fn temperature_unit<'de, D: Deserializer<'de>>(d: D) -> Result<TempUnit, D::Error> {
    i18n::or_default(d, TempUnit::C)
}

fn currency<'de, D: Deserializer<'de>>(d: D) -> Result<Currency, D::Error> {
    i18n::or_default(d, Lang::of_windows().currency())
}

/// Position and size of the window, in physical pixels.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WindowBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PingTarget {
    pub name: String,
    pub host: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct OverlayConfig {
    /// "tl" | "tr" | "bl" | "br"
    pub corner: String,
    /// "small" | "medium" | "large"
    pub size: String,
    /// 0.2 to 1.0
    pub opacity: f64,
    /// Rows of the panel: fps, frametime, low1, graph, cpu, gpu, ram, vram.
    pub metrics: Vec<String>,
    /// CPU and GPU columns: load, temp, power, clock.
    pub fields: Vec<String>,
    /// Ctrl + Shift + O shortcut.
    pub hotkey: bool,
}

impl OverlayConfig {
    pub fn shows(&self, metric: &str) -> bool {
        self.metrics.iter().any(|m| m == metric)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct WidgetConfig {
    /// "small" | "medium" | "large"
    pub size: String,
    pub opacity: f64,
    /// Top left corner, in physical pixels. Missing = bottom right corner of the main display.
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub always_on_top: bool,
    pub restore_on_start: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct RemoteConfig {
    pub port: u16,
    /// Goes in the QR code. Without it, the dashboard hands over no reading.
    pub code: String,
    pub restore_on_start: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct SerialConfig {
    pub port: String,
    pub baud: u32,
    pub restore_on_start: bool,
}

/// The program that runs the language models for alkaline.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct AiConfig {
    /// Name of the one that the person chose. Empty = alkaline uses the best that this PC has.
    pub runtime: String,
    /// What the person set for each one, by its name.
    pub programs: BTreeMap<String, AiProgram>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct AiProgram {
    /// Where it answers. Empty = the usual place.
    pub address: String,
    /// Its password, unreadable outside this Windows account (`core::secret`).
    pub key: String,
    /// The last model that was used.
    pub model: String,
}

impl Default for Config {
    fn default() -> Self {
        let language = Lang::of_windows();
        Self {
            language,
            onboarding_completed: false,
            always_admin: false,
            theme: "dark".into(),
            sidebar_collapsed: false,
            interval_ms: 1000,
            close_to_tray: true,
            start_minimized: false,
            blackbox_enabled: true,
            audit_on_open: true,
            temperature_unit: TempUnit::C,
            currency: language.currency(),
            kwh_price: language.currency().kwh_price(),
            psu_efficiency: PSU_EFFICIENCY,
            hours_per_day: 8.0,
            other_watts: None,
            wake_dgpu: false,
            ping_targets: default_targets(language),
            overlay: OverlayConfig::default(),
            widget: WidgetConfig::default(),
            remote: RemoteConfig::default(),
            serial: SerialConfig::default(),
            ai: AiConfig::default(),
            howmanyfps_key: String::new(),
            howmanyfps_url: String::new(),
            howmanyfps_auth: "bearer".into(),
            last_tab: "overview.panel".into(),
            window: None,
        }
    }
}

/// A power supply with the 80 Plus Gold seal.
const PSU_EFFICIENCY: f64 = 90.0;

/// Public servers made for latency tests, plus two DNS servers that answer to ping.
fn default_targets(lang: Lang) -> Vec<PingTarget> {
    let [near, far] = match lang {
        Lang::En => [("New Jersey", "nj-us-ping.vultr.com"), ("Frankfurt", "fra-de-ping.vultr.com")],
        Lang::PtBr => [("São Paulo", "sao-br-ping.vultr.com"), ("Miami", "fl-us-ping.vultr.com")],
    };
    [near, far, ("Cloudflare", "1.1.1.1"), ("Google", "8.8.8.8")]
        .map(|(name, host)| PingTarget { name: name.into(), host: host.into() })
        .to_vec()
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            corner: "tl".into(),
            size: "medium".into(),
            opacity: 0.8,
            metrics: ["fps", "frametime", "low1", "graph", "cpu", "gpu", "ram", "vram"].map(String::from).to_vec(),
            fields: ["load", "temp", "power", "clock"].map(String::from).to_vec(),
            hotkey: true,
        }
    }
}

impl Default for WidgetConfig {
    fn default() -> Self {
        Self { size: "medium".into(), opacity: 0.85, x: None, y: None, always_on_top: true, restore_on_start: false }
    }
}

impl Default for RemoteConfig {
    fn default() -> Self {
        Self { port: 7070, code: String::new(), restore_on_start: false }
    }
}

impl Default for SerialConfig {
    fn default() -> Self {
        Self { port: String::new(), baud: 115_200, restore_on_start: false }
    }
}

impl Config {
    /// Typical value when the person didn't give theirs: a desktop with fans, or a laptop with the display on.
    pub fn base_watts(&self) -> f64 {
        static AUTO: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
        self.other_watts
            .unwrap_or_else(|| *AUTO.get_or_init(|| if super::smbios::read().is_portable { 14.0 } else { 45.0 }))
    }

    /// What leaves the wall to deliver this inside the PC: the power supply, or the charger, loses a part.
    pub fn at_wall(&self, delivered: f64) -> f64 {
        delivered / (self.psu_efficiency / 100.0)
    }

    pub fn load(paths: &Paths) -> Self {
        read_json::<Value>(&paths.settings.join("config.json")).map(Self::read).unwrap_or_default().sanitized()
    }

    fn read(mut v: Value) -> Self {
        // Before there was a choice of currency, the price was in reais.
        if v.get("kwhPrice").is_some() && v.get("currency").is_none() {
            v["currency"] = "BRL".into();
        }
        serde_json::from_value(v.clone()).unwrap_or_else(|_| {
            // One damaged field doesn't take the others along: the person would have to choose everything again.
            if let Value::Object(fields) = &mut v {
                fields.retain(|k, x| {
                    let alone = serde_json::Map::from_iter([(k.clone(), x.clone())]);
                    serde_json::from_value::<Self>(Value::Object(alone)).is_ok()
                });
            }
            serde_json::from_value(v).unwrap_or_default()
        })
    }

    /// Values that nobody has touched follow a change of currency and, during the first setup, a change of language.
    pub fn following(mut self, old: &Self) -> Self {
        if !old.onboarding_completed && self.language != old.language {
            if self.currency == old.currency && old.currency == old.language.currency() {
                self.currency = self.language.currency();
            }
            if self.ping_targets == default_targets(old.language) {
                self.ping_targets = default_targets(self.language);
            }
        }
        if self.currency != old.currency && self.kwh_price == old.currency.kwh_price() {
            self.kwh_price = self.currency.kwh_price();
        }
        self
    }

    /// From now on, every text comes in this language and unit.
    pub fn speak(&self) {
        i18n::set(self.language, self.temperature_unit);
    }

    /// Brings along what was chosen in the first setup under another account.
    pub fn adopt(&mut self, o: Self) {
        self.language = o.language;
        self.always_admin = o.always_admin;
        self.theme = o.theme;
        self.close_to_tray = o.close_to_tray;
        self.temperature_unit = o.temperature_unit;
        self.currency = o.currency;
        self.kwh_price = o.kwh_price;
        self.psu_efficiency = o.psu_efficiency;
        self.blackbox_enabled = o.blackbox_enabled;
        self.interval_ms = o.interval_ms;
        self.ping_targets = o.ping_targets;
    }

    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        write_json(&paths.settings.join("config.json"), self)
    }

    /// Keeps values edited by hand (or coming from the interface) inside safe ranges.
    pub fn sanitized(mut self) -> Self {
        let clamp = |v: f64, lo: f64, hi: f64, d: f64| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.interval_ms = self.interval_ms.clamp(500, 10_000);
        self.kwh_price = clamp(self.kwh_price, 0.0, 20.0, self.currency.kwh_price());
        self.psu_efficiency = clamp(self.psu_efficiency, 50.0, 100.0, PSU_EFFICIENCY);
        self.hours_per_day = clamp(self.hours_per_day, 0.0, 24.0, 8.0);
        self.other_watts = self.other_watts.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 500.0));
        self.overlay.opacity = clamp(self.overlay.opacity, 0.2, 1.0, 0.8);
        self.widget.opacity = clamp(self.widget.opacity, 0.3, 1.0, 0.85);
        if self.remote.port < 1024 {
            self.remote.port = 7070;
        }
        if self.theme != "light" {
            self.theme = "dark".into();
        }
        self.ping_targets.retain(|t| {
            !t.host.is_empty()
                && t.host.len() <= 253
                && t.host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        });
        self.ping_targets.truncate(6);
        // An empty list means "back to the defaults".
        if self.ping_targets.is_empty() {
            self.ping_targets = default_targets(self.language);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::shake;

    fn read(json: &str) -> Config {
        Config::read(serde_json::from_str(json).unwrap())
    }

    #[test]
    fn a_partial_config_gets_the_defaults() {
        let c = read(r#"{"intervalMs": 2000}"#);
        assert_eq!((c.interval_ms, c.kwh_price, c.currency), (2000, 0.19, Currency::Usd));
        assert_eq!((c.language, c.temperature_unit), (Lang::En, TempUnit::C));
        assert!(!c.onboarding_completed && c.blackbox_enabled && c.overlay.corner == "tl");
        assert!(!c.always_admin, "nobody is asked for Administrator without choosing it");
    }

    #[test]
    fn a_portable_copy_has_a_first_run_of_its_own() {
        use super::super::paths::{temp_dir, PORTABLE};
        let d = temp_dir("first-run");
        let app = d.join("app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join(PORTABLE), "").unwrap();
        let copy = |app: &std::path::Path| Paths::of_copy(app, d.join("roaming"), d.join("local"), || "1f".into());
        // The installed alkaline of this PC was set up long ago.
        let installed = copy(&d.join("elsewhere"));
        Config { onboarding_completed: true, theme: "light".into(), ..Default::default() }.save(&installed).unwrap();
        let portable = copy(&app);
        let first = Config::load(&portable);
        assert!(!first.onboarding_completed && first.theme == "dark", "the first run starts clean");
        // Finishing and skipping save the same thing, and neither opens it again.
        Config { onboarding_completed: true, ..first }.save(&portable).unwrap();
        assert!(Config::load(&copy(&app)).onboarding_completed);
        assert_eq!(Config::load(&installed).theme, "light", "the other copy keeps its own choices");
    }

    #[test]
    fn a_field_with_the_wrong_type_does_not_lose_the_others() {
        let c = read(
            r#"{"onboarding_completed": true, "theme": "light", "window": "large", "overlay": 3, "kwhPrice": "x"}"#,
        );
        assert!(c.onboarding_completed && c.theme == "light", "{c:?}");
        assert_eq!((c.window, c.overlay), (None, OverlayConfig::default()));
    }

    #[test]
    fn the_names_that_other_programs_read_stay_the_same() {
        let c = Config { language: Lang::PtBr, onboarding_completed: true, always_admin: true, ..Default::default() };
        let v = serde_json::to_value(&c).unwrap();
        assert_eq!((&v["language"], &v["onboarding_completed"]), (&"pt-BR".into(), &true.into()));
        assert_eq!(v["always_admin"], true);
        assert_eq!((&v["temperatureUnit"], &v["currency"]), (&"c".into(), &"USD".into()));
        assert_eq!(serde_json::from_value::<Config>(v).unwrap(), c);
    }

    #[test]
    fn an_unknown_language_does_not_lose_the_rest() {
        let c = read(r#"{"language": "tlh", "temperatureUnit": "k", "currency": 7, "theme": "light"}"#);
        assert_eq!((c.language, c.temperature_unit, c.currency), (Lang::En, TempUnit::C, Currency::Usd));
        assert_eq!(c.theme, "light");
    }

    #[test]
    fn a_price_without_a_currency_is_in_reais() {
        let c = read(r#"{"kwhPrice": 1.1}"#);
        assert_eq!((c.kwh_price, c.currency), (1.1, Currency::Brl));
    }

    #[test]
    fn untouched_values_follow_the_language_only_in_the_first_setup() {
        let old = Config::default();
        let pt = Config { language: Lang::PtBr, ..old.clone() }.following(&old);
        assert_eq!((pt.currency, pt.kwh_price), (Currency::Brl, 0.85));
        assert_eq!(pt.ping_targets, default_targets(Lang::PtBr));
        // Going back returns to the first suggestion.
        assert_eq!(Config { language: Lang::En, ..pt.clone() }.following(&pt), old);
        // A price that the person typed stays.
        let typed = Config { kwh_price: 0.42, ..old.clone() };
        let c = Config { language: Lang::PtBr, ..typed.clone() }.following(&typed);
        assert_eq!((c.currency, c.kwh_price), (Currency::Brl, 0.42));
        // After the setup, the language is only the language.
        let done = Config { onboarding_completed: true, ..old };
        let c = Config { language: Lang::PtBr, ..done.clone() }.following(&done);
        assert_eq!((c.currency, c.kwh_price, &c.ping_targets), (Currency::Usd, 0.19, &done.ping_targets));
        let c = Config { currency: Currency::Eur, ..done.clone() }.following(&done);
        assert_eq!(c.kwh_price, 0.28);
    }

    #[test]
    fn absurd_values_are_contained() {
        let c = Config {
            interval_ms: 1,
            kwh_price: f64::NAN,
            psu_efficiency: 900.0,
            theme: "neon".into(),
            ..Default::default()
        }
        .sanitized();
        assert_eq!(c.interval_ms, 500);
        assert_eq!(c.kwh_price, 0.19);
        assert_eq!(c.psu_efficiency, 100.0);
        assert_eq!(c.theme, "dark");
    }

    #[test]
    fn invalid_ping_servers_leave_and_an_empty_list_goes_back_to_the_default() {
        let t = |host: &str| PingTarget { name: "x".into(), host: host.into() };
        let c =
            Config { ping_targets: vec![t("a b"), t("http://x"), t("an.example")], ..Default::default() }.sanitized();
        assert_eq!(c.ping_targets.len(), 1);
        assert_eq!(c.ping_targets[0].host, "an.example");
        let c = Config { ping_targets: vec![], ..Default::default() }.sanitized();
        assert_eq!(c.ping_targets.len(), 4);
    }

    #[test]
    fn a_damaged_config_stops_nothing() {
        let good = r#"{"language":"pt-BR","intervalMs":1000,"kwhPrice":0.8,"energy":{"cpuTdp":45},"pingTargets":[{"name":"A","host":"1.1.1.1"}]}"#;
        let read = |s: &str| drop(serde_json::from_str(s).map(|v| Config::read(v).sanitized()));
        shake::text(good, read);
    }
}
