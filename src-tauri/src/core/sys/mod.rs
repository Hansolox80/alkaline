//! Windows operations that can be undone. Used by the rollback engine and by the modules.

pub mod compression;
pub mod devices;
pub mod display;
pub mod dns;
pub mod firewall;
pub mod firmware;
pub mod hibernation;
pub mod hotkeys;
pub mod mouse;
pub mod nic;
pub mod power;
pub mod printers;
pub mod protected;
pub mod services;
pub mod shortcut;
pub mod standby;
pub mod storage;
pub mod tasks;
pub mod timer;
pub mod trim;
pub mod tweaks;
pub mod wua;

pub use protected::{is_protected, is_windows_process};

use super::error::{ApiError, Res};
use crate::i18n::msg;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

/// Runs COM code on a disposable MTA thread.
pub fn with_com<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    std::thread::spawn(move || unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let r = f();
        CoUninitialize();
        r
    })
    .join()
    .map_err(|_| ApiError::new(msg::com_failed()))?
}
