use super::paths::{read_json, write_json, Paths};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    /// "dark" | "light"
    pub theme: String,
    pub sidebar_collapsed: bool,
    /// Intervalo da telemetria contínua, em ms.
    pub interval_ms: u64,
    /// Botão fechar minimiza para a bandeja em vez de encerrar.
    pub close_to_tray: bool,
    pub start_minimized: bool,
    pub blackbox_enabled: bool,
    /// R$ por kWh.
    pub kwh_price: f64,
    /// Eficiência da fonte, em %.
    pub psu_efficiency: f64,
    /// Horas de uso por dia, para a estimativa mensal.
    pub hours_per_day: f64,
    /// Consumo do restante do PC (placa-mãe, RAM, discos, tela do notebook) em W; não há sensor para isso.
    /// Ausente = valor automático conforme o tipo de PC.
    pub other_watts: Option<f64>,
    /// Permite consultar a GPU dedicada mesmo quando ela está em repouso (notebooks híbridos).
    pub wake_dgpu: bool,
    pub ping_targets: Vec<PingTarget>,
    pub overlay: OverlayConfig,
    pub widget: WidgetConfig,
    pub remote: RemoteConfig,
    pub serial: SerialConfig,
    pub howmanyfps_key: String,
    pub howmanyfps_url: String,
    /// Como a chave é enviada: "bearer" | "x-api-key".
    pub howmanyfps_auth: String,
    pub last_tab: String,
    pub window: Option<WindowBounds>,
}

/// Posição e tamanho da janela, em pixels físicos.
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
    /// 0.2 a 1.0
    pub opacity: f64,
    /// Linhas do painel: fps, frametime, low1, graph, cpu, gpu, ram, vram.
    pub metrics: Vec<String>,
    /// Colunas de CPU e GPU: load, temp, power, clock.
    pub fields: Vec<String>,
    /// Atalho Ctrl + Shift + O.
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
    /// Canto superior esquerdo, em pixels físicos. Ausente = canto inferior direito da tela principal.
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub always_on_top: bool,
    pub restore_on_start: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct RemoteConfig {
    pub port: u16,
    /// Vai no QR Code. Sem ele, o painel não entrega nenhuma leitura.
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

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            sidebar_collapsed: false,
            interval_ms: 1000,
            close_to_tray: true,
            start_minimized: false,
            blackbox_enabled: true,
            kwh_price: 0.85,
            psu_efficiency: 88.0,
            hours_per_day: 8.0,
            other_watts: None,
            wake_dgpu: false,
            ping_targets: default_targets(),
            overlay: OverlayConfig::default(),
            widget: WidgetConfig::default(),
            remote: RemoteConfig::default(),
            serial: SerialConfig::default(),
            howmanyfps_key: String::new(),
            howmanyfps_url: String::new(),
            howmanyfps_auth: "bearer".into(),
            last_tab: "overview.panel".into(),
            window: None,
        }
    }
}

/// Servidores públicos feitos para teste de latência, mais dois DNS que respondem a ping.
fn default_targets() -> Vec<PingTarget> {
    [
        ("São Paulo", "sao-br-ping.vultr.com"),
        ("Miami", "fl-us-ping.vultr.com"),
        ("Cloudflare", "1.1.1.1"),
        ("Google", "8.8.8.8"),
    ]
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
    /// Valor típico quando a pessoa não informou o seu: desktop com ventoinhas ou notebook com a tela ligada.
    pub fn base_watts(&self) -> f64 {
        static AUTO: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
        self.other_watts
            .unwrap_or_else(|| *AUTO.get_or_init(|| if super::smbios::read().is_portable { 14.0 } else { 45.0 }))
    }

    pub fn load(paths: &Paths) -> Self {
        read_json::<Config>(&paths.file("config.json")).unwrap_or_default().sanitized()
    }

    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        write_json(&paths.file("config.json"), self)
    }

    /// Mantém valores editados à mão (ou vindos da UI) dentro de faixas seguras.
    pub fn sanitized(mut self) -> Self {
        let clamp = |v: f64, lo: f64, hi: f64, d: f64| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.interval_ms = self.interval_ms.clamp(500, 10_000);
        self.kwh_price = clamp(self.kwh_price, 0.0, 20.0, 0.85);
        self.psu_efficiency = clamp(self.psu_efficiency, 50.0, 100.0, 88.0);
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
        // Lista vazia significa "voltar aos padrões".
        if self.ping_targets.is_empty() {
            self.ping_targets = default_targets();
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_parcial_recebe_padroes() {
        let c: Config = serde_json::from_str(r#"{"kwhPrice": 1.1}"#).unwrap();
        assert_eq!(c.kwh_price, 1.1);
        assert_eq!(c.interval_ms, 1000);
        assert_eq!(c.overlay.corner, "tl");
    }

    #[test]
    fn valores_absurdos_sao_contidos() {
        let c = Config {
            interval_ms: 1,
            kwh_price: f64::NAN,
            psu_efficiency: 900.0,
            theme: "neon".into(),
            ..Default::default()
        }
        .sanitized();
        assert_eq!(c.interval_ms, 500);
        assert_eq!(c.kwh_price, 0.85);
        assert_eq!(c.psu_efficiency, 100.0);
        assert_eq!(c.theme, "dark");
    }

    #[test]
    fn servidores_de_ping_invalidos_saem_e_lista_vazia_volta_ao_padrao() {
        let t = |host: &str| PingTarget { name: "x".into(), host: host.into() };
        let c =
            Config { ping_targets: vec![t("a b"), t("http://x"), t("um.exemplo")], ..Default::default() }.sanitized();
        assert_eq!(c.ping_targets.len(), 1);
        assert_eq!(c.ping_targets[0].host, "um.exemplo");
        let c = Config { ping_targets: vec![], ..Default::default() }.sanitized();
        assert_eq!(c.ping_targets.len(), 4);
    }
}
