//! Shared infrastructure. Feature modules depend only on what is here.

pub mod ai_programs;
pub mod anonymize;
pub mod apps;
pub mod audio;
pub mod autostart;
pub mod b64;
pub mod bell;
pub mod branding;
pub mod child;
pub mod cmdline;
pub mod config;
pub mod cpuinfo;
pub mod ctx;
pub mod dialogs;
pub mod direct;
pub mod download;
pub mod elevation;
pub mod errlog;
pub mod error;
pub mod etw;
pub mod eventlog;
pub mod fmt;
pub mod folders;
pub mod fps;
pub mod frames;
pub mod frametimes;
pub mod gpuctl;
#[cfg(test)]
pub mod heap;
pub mod heavy;
pub mod host;
pub mod http;
pub mod httpd;
pub mod hud;
pub mod hwwatch;
pub mod ip;
pub mod kmods;
pub mod lan;
pub mod lease;
pub mod llm;
pub mod load;
pub mod local;
pub mod netmon;
pub mod outcome;
pub mod paths;
pub mod pdh;
#[cfg(test)]
pub mod pretend;
pub mod procs;
pub mod providers;
pub mod recycle;
pub mod reg;
pub mod restore;
pub mod rollback;
pub mod runtime;
pub mod scan;
pub mod secret;
pub mod serial;
#[cfg(test)]
pub mod shake;
pub mod signature;
pub mod smbios;
pub mod store;
pub mod sys;
pub mod telemetry;
pub mod unzip;
pub mod value;
pub mod web;
pub mod win;
pub mod wipe;
pub mod wmi;
pub mod worker;

pub use ctx::Ctx;
pub use error::{ApiError, Res};
pub use value::SensorValue;

/// Waits for a condition in the tests. A fixed pause fails when the PC is busy.
#[cfg(test)]
pub fn until(seconds: u64, ready: impl Fn() -> bool) -> bool {
    let t = std::time::Instant::now();
    while !ready() {
        if t.elapsed().as_secs() >= seconds {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    true
}
