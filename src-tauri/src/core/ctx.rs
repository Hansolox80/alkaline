//! Shared state of the app.

use super::config::Config;
use super::elevation;
use super::error::{ApiError, Res};
use super::paths::Paths;
use super::rollback::Rollback;
use super::telemetry::Hub;
use super::win::now_ms;
use super::wmi::Wmi;
use crate::i18n::{self, Key, Text};
use parking_lot::RwLock;
use std::sync::{Arc, OnceLock};

pub struct Ctx {
    pub paths: Paths,
    config: RwLock<Config>,
    pub elevated: bool,
    pub wmi: Arc<Wmi>,
    pub rollback: Rollback,
    pub hub: Arc<Hub>,
    pub started_ms: u64,
    app: OnceLock<tauri::AppHandle>,
}

impl Ctx {
    pub fn new(paths: Paths) -> Arc<Self> {
        let config = Config::load(&paths);
        i18n::set(config.language, config.temperature_unit);
        let elevated = elevation::is_elevated();
        let wmi = Arc::new(Wmi::default());
        Arc::new(Self {
            rollback: Rollback::load(&paths),
            hub: Arc::new(Hub::new(wmi.clone(), &config, elevated)),
            config: RwLock::new(config),
            elevated,
            wmi,
            started_ms: now_ms(),
            paths,
            app: OnceLock::new(),
        })
    }

    pub fn start_telemetry(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        self.hub.start(move || weak.upgrade().map(|c| c.config()).unwrap_or_default());
    }

    pub fn config(&self) -> Config {
        self.config.read().clone()
    }

    /// Changes the settings and saves them, all or nothing.
    pub fn update_config(&self, f: impl FnOnce(&mut Config)) -> Res<Config> {
        let mut g = self.config.write();
        let mut c = g.clone();
        f(&mut c);
        let c = c.sanitized();
        if c != *g {
            c.save(&self.paths).map_err(|e| ApiError::from(e).context(Key::config_save_failed))?;
            i18n::set(c.language, c.temperature_unit);
            *g = c.clone();
        }
        Ok(c)
    }

    pub fn set_app(&self, app: tauri::AppHandle) {
        let _ = self.app.set(app);
    }

    /// Missing in the command-line modes and in the tests.
    pub fn app(&self) -> Option<&tauri::AppHandle> {
        self.app.get()
    }

    pub fn require_admin(&self, what: impl Into<Text>) -> Res<()> {
        if self.elevated {
            Ok(())
        } else {
            Err(ApiError::admin(what))
        }
    }
}
