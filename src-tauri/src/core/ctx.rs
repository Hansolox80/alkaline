//! Shared state of the app.

use super::config::Config;
use super::elevation;
use super::error::{ApiError, Res};
use super::paths::Paths;
use super::rollback::Rollback;
use super::telemetry::Hub;
use super::win::now_ms;
use super::wmi::Wmi;
use crate::i18n::{Key, Text};
use parking_lot::RwLock;
use std::sync::{Arc, OnceLock};

pub struct Ctx {
    pub paths: Paths,
    config: RwLock<Arc<Config>>,
    pub elevated: bool,
    pub wmi: Arc<Wmi>,
    pub rollback: Rollback,
    pub hub: Arc<Hub>,
    pub started_ms: u64,
    app: OnceLock<tauri::AppHandle>,
}

impl Ctx {
    pub fn new(paths: Paths) -> Arc<Self> {
        Self::with_rights(paths, elevation::is_elevated())
    }

    /// Apart from `new` for the tests of what changes with Administrator.
    pub(crate) fn with_rights(paths: Paths, elevated: bool) -> Arc<Self> {
        let config = Config::load(&paths);
        config.speak();
        let wmi = Arc::new(Wmi::default());
        Arc::new(Self {
            rollback: Rollback::load(&paths),
            hub: Arc::new(Hub::new(wmi.clone(), &config, elevated)),
            config: RwLock::new(Arc::new(config)),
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

    /// The settings of this moment. Telemetry asks for them every second, so they aren't copied.
    pub fn config(&self) -> Arc<Config> {
        self.config.read().clone()
    }

    /// Changes the settings and saves them, all or nothing.
    pub fn update_config(&self, f: impl FnOnce(&mut Config)) -> Res<Config> {
        let mut g = self.config.write();
        let mut c = Config::clone(&g);
        f(&mut c);
        let c = c.sanitized();
        if c != **g {
            c.save(&self.paths).map_err(|e| ApiError::from(e).context(Key::config_save_failed))?;
            c.speak();
            *g = Arc::new(c.clone());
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
