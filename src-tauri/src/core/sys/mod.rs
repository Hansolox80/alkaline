//! Operações do Windows que podem ser desfeitas. Usadas pelo motor de rollback e pelos módulos.

pub mod devices;
pub mod display;
pub mod firewall;
pub mod firmware;
pub mod mouse;
pub mod power;
pub mod protected;
pub mod shortcut;
pub mod storage;
pub mod tasks;
pub mod tweaks;
pub mod wua;

pub use protected::{is_protected, is_windows_process};

use super::error::{ApiError, Res};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

/// Executa código COM em uma thread MTA descartável.
pub fn with_com<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    std::thread::spawn(move || unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let r = f();
        CoUninitialize();
        r
    })
    .join()
    .map_err(|_| ApiError::new("Falha interna ao acessar o COM"))?
}
