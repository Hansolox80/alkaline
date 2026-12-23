//! Infraestrutura compartilhada. Os módulos de funcionalidade dependem só daqui.

pub mod anonymize;
pub mod b64;
pub mod config;
pub mod cpuinfo;
pub mod ctx;
pub mod dialogs;
pub mod elevation;
pub mod error;
pub mod etw;
pub mod eventlog;
pub mod host;
pub mod http;
pub mod httpd;
pub mod ip;
pub mod kmods;
pub mod lease;
pub mod netmon;
pub mod paths;
pub mod pdh;
pub mod procs;
pub mod providers;
pub mod reg;
pub mod rollback;
pub mod smbios;
pub mod sys;
pub mod telemetry;
pub mod value;
pub mod win;
pub mod wmi;
pub mod worker;

pub use ctx::Ctx;
pub use error::{ApiError, Res};
pub use value::SensorValue;
