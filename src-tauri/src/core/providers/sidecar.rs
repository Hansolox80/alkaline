//! Client of the optional sidecar `alkaline-sensors.exe` (LibreHardwareMonitorLib).
//!
//! One JSON line per message. When it loses stdin (alkaline exits or crashes), the sidecar gives the fans back to
//! automatic control and ends. The process lives in a Job Object, used to kill it if it hangs. The sidecar itself keeps
//! a reference to the job, so that a crash of the app doesn't kill it before it restores the fans.

use super::{HardwareSensorProvider, Kind, Limit, ProviderState, ProviderStatus, Reading};
use crate::core::error::{ApiError, Res};
use crate::core::paths::beside_exe;
use crate::core::reg::{self, Hive};
use crate::core::value::SensorValue;
use crate::core::win::{now_ms, Handle, CREATE_NO_WINDOW};
use crate::i18n::{msg, Text};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use windows::Win32::Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::GetCurrentProcess;

const SRC: &str = "LibreHardwareMonitor";
/// Without messages for this long, the readings are considered stale.
const STALE_MS: u64 = 8000;

#[derive(Clone, Debug, Deserialize)]
struct RawSensor {
    id: String,
    hw: String,
    #[serde(default)]
    name: String,
    #[serde(rename = "type")]
    kind: String,
    value: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FanControl {
    pub id: String,
    pub hw: String,
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub value: Option<f64>,
    pub software: bool,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Message {
    Hello {
        version: String,
    },
    Data {
        sensors: Vec<RawSensor>,
        #[serde(default)]
        controls: Vec<FanControl>,
        /// Missing when the CPU doesn't allow reading the throttling reasons.
        #[serde(default)]
        limits: Option<Vec<Limit>>,
        #[serde(default, rename = "timings")]
        timings: Vec<DimmTimings>,
    },
    Error {
        code: String,
        message: String,
    },
}

/// Timings read from the SPD of each module.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DimmTimings {
    pub slot: String,
    pub text: String,
}

#[derive(Default)]
struct Shared {
    version: Option<String>,
    error: Option<Text>,
    last_ms: u64,
    sensors: Vec<RawSensor>,
    controls: Vec<FanControl>,
    limits: Option<Vec<Limit>>,
    timings: Vec<DimmTimings>,
}

pub struct Sidecar {
    shared: Arc<Mutex<Shared>>,
    state: ProviderState,
    proc: Option<Proc>,
}

struct Proc {
    child: Child,
    stdin: ChildStdin,
    job: Handle,
}

/// Where the executable is: next to the app (portable and installed) or in the development resources.
pub fn executable() -> Option<PathBuf> {
    beside_exe(r"sensors\alkaline-sensors.exe")
}

/// First version of the PawnIO driver that the sidecar works with.
pub const FIRST_PAWNIO: &str = "2.1.0";

fn pawnio(value: &str) -> Option<String> {
    [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO",
    ]
    .iter()
    .find_map(|k| reg::read_str(Hive::Hklm, k, value))
}

/// Version of the PawnIO driver, needed to read MSRs and the Super I/O chip.
pub fn pawnio_version() -> Option<String> {
    pawnio("DisplayVersion")
}

/// Folder of the installed PawnIO.
pub fn pawnio_folder() -> Option<PathBuf> {
    pawnio("InstallLocation").map(|p| PathBuf::from(p.trim_matches('"'))).filter(|p| p.is_absolute())
}

fn kill_on_close_job() -> Res<Handle> {
    unsafe {
        let job = Handle(CreateJobObjectW(None, None)?);
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job.raw(),
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of_val(&info) as u32,
        )?;
        Ok(job)
    }
}

impl Sidecar {
    pub fn start(elevated: bool) -> Self {
        let mut s = Self { shared: Arc::default(), state: ProviderState::NotPresent, proc: None };
        s.state = if !elevated {
            ProviderState::RequiresAdmin
        } else if executable().is_none() || pawnio_version().is_none() {
            ProviderState::MissingComponent
        } else {
            match s.spawn() {
                Ok(()) => ProviderState::Active,
                Err(e) => {
                    s.shared.lock().error = Some(e.message);
                    ProviderState::Failed
                }
            }
        };
        s
    }

    fn spawn(&mut self) -> Res<()> {
        let exe = executable().ok_or_else(|| ApiError::unsupported(msg::sidecar_missing()))?;
        let job = kill_on_close_job()?;
        let mut child = Command::new(&exe)
            .arg(std::process::id().to_string())
            .current_dir(exe.parent().unwrap_or(&exe))
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let proc = HANDLE(child.as_raw_handle());
        unsafe {
            AssignProcessToJobObject(job.raw(), proc)?;
            let mut remote = HANDLE::default();
            DuplicateHandle(GetCurrentProcess(), job.raw(), proc, &mut remote, 0, false, DUPLICATE_SAME_ACCESS)?;
        }
        let stdin = child.stdin.take().expect("redirected stdin");
        let stdout = child.stdout.take().expect("redirected stdout");
        let shared = self.shared.clone();
        std::thread::Builder::new().name("sidecar".into()).spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                handle_line(&shared, &line);
            }
        })?;
        self.proc = Some(Proc { child, stdin, job });
        Ok(())
    }

    fn send(&mut self, v: serde_json::Value) -> Res<()> {
        let p = self.proc.as_mut().ok_or_else(|| ApiError::unsupported(msg::sidecar_inactive()))?;
        writeln!(p.stdin, "{v}")?;
        p.stdin.flush()?;
        Ok(())
    }

    pub fn set_interval(&mut self, ms: u64) {
        let _ = self.send(serde_json::json!({"cmd": "interval", "ms": ms}));
    }

    pub fn set_fan(&mut self, id: &str, percent: f64) -> Res<()> {
        self.send(serde_json::json!({"cmd": "set", "id": id, "value": percent}))
    }

    pub fn reset_fan(&mut self, id: &str) -> Res<()> {
        self.send(serde_json::json!({"cmd": "default", "id": id}))
    }

    pub fn controls(&self) -> Vec<FanControl> {
        self.shared.lock().controls.clone()
    }

    pub fn timings(&self) -> Vec<DimmTimings> {
        self.shared.lock().timings.clone()
    }

    pub fn state(&self) -> ProviderState {
        self.state
    }

    fn fresh(&self) -> bool {
        self.proc.is_some() && now_ms().saturating_sub(self.shared.lock().last_ms) < STALE_MS
    }

    fn find(&self, kind: &str, names: &[&str]) -> Option<f64> {
        if !self.fresh() {
            return None;
        }
        let s = self.shared.lock();
        names.iter().find_map(|n| {
            s.sensors
                .iter()
                .filter(|x| x.kind == kind && x.id.contains("cpu/"))
                .find(|x| x.name.eq_ignore_ascii_case(n))
                .and_then(|x| x.value)
                .filter(|v| *v > 0.0)
        })
    }

    pub fn cpu_temp(&self) -> Option<f64> {
        self.find(
            "Temperature",
            &["CPU Package", "Core (Tctl/Tdie)", "Core (Tctl)", "Core (Tdie)", "Core Max", "Core Average"],
        )
    }
    pub fn cpu_power(&self) -> Option<f64> {
        self.find("Power", &["CPU Package", "Package"])
    }
    pub fn cpu_limits(&self) -> Option<Vec<Limit>> {
        self.fresh().then(|| self.shared.lock().limits.clone()).flatten()
    }
}

impl Sidecar {
    /// Ends in order: closing stdin makes the sidecar restore the fans and exit.
    pub fn stop(&mut self) {
        if let Some(p) = self.proc.take() {
            let Proc { mut child, stdin, job } = p;
            drop(stdin);
            for _ in 0..60 {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            unsafe {
                let _ = TerminateJobObject(job.raw(), 1);
            }
        }
    }
}

impl Drop for Sidecar {
    fn drop(&mut self) {
        self.stop();
    }
}

fn handle_line(shared: &Mutex<Shared>, line: &str) {
    let Ok(msg) = serde_json::from_str::<Message>(line) else {
        return;
    };
    let mut s = shared.lock();
    match msg {
        Message::Hello { version } => s.version = Some(version),
        Message::Error { code, message } => {
            s.error =
                Some(if code == "command" { msg::sidecar_refused(message) } else { msg::sidecar_read_failed(message) });
        }
        Message::Data { sensors, controls, limits, timings } => {
            s.last_ms = now_ms();
            s.sensors = sensors;
            s.controls = controls;
            s.limits = limits;
            if !timings.is_empty() {
                s.timings = timings;
            }
        }
    }
}

/// Converts type and unit from LibreHardwareMonitor to alkaline's.
fn convert(kind: &str, v: Option<f64>) -> Option<(Kind, Option<f64>)> {
    let m = |k, f: f64| Some((k, v.map(|x| x * f)));
    match kind {
        "Temperature" => m(Kind::Temperature, 1.0),
        "Load" | "Level" => m(Kind::Load, 1.0),
        "Clock" | "Frequency" => m(Kind::Clock, if kind == "Frequency" { 1e-6 } else { 1.0 }),
        "Power" => m(Kind::Power, 1.0),
        "Voltage" => m(Kind::Voltage, 1.0),
        "Current" => m(Kind::Current, 1.0),
        "Fan" => m(Kind::Fan, 1.0),
        "Control" => m(Kind::Control, 1.0),
        "Data" => m(Kind::Data, 1.0),
        "SmallData" => m(Kind::Data, 1.0 / 1024.0),
        "Throughput" => m(Kind::Throughput, 1.0 / 1e6),
        _ => None,
    }
}

impl HardwareSensorProvider for Sidecar {
    fn status(&self) -> ProviderStatus {
        let s = self.shared.lock();
        let detail = match self.state {
            ProviderState::RequiresAdmin => msg::sidecar_needs_admin(),
            ProviderState::MissingComponent if executable().is_none() => msg::sidecar_not_bundled(),
            ProviderState::MissingComponent => msg::sidecar_no_pawnio(),
            ProviderState::Active => match (&s.version, &s.error) {
                (_, Some(e)) => e.clone(),
                (Some(v), _) => msg::sidecar_active(v),
                _ => msg::sidecar_starting(),
            },
            _ => s.error.clone().unwrap_or_else(msg::sidecar_failed),
        };
        ProviderStatus { id: "sidecar", name: msg::sidecar_name(), state: self.state, detail }
    }

    fn poll(&mut self, out: &mut Vec<Reading>) {
        if let Some(p) = self.proc.as_mut() {
            if let Ok(Some(_)) = p.child.try_wait() {
                self.state = ProviderState::Failed;
                self.shared.lock().error = Some(msg::sidecar_ended());
                self.proc = None;
            }
        }
        if !self.fresh() {
            return;
        }
        let s = self.shared.lock();
        for r in &s.sensors {
            if let Some((kind, v)) = convert(&r.kind, r.value) {
                out.push(Reading::new(
                    format!("lhm{}", r.id),
                    &r.hw,
                    r.name.clone(),
                    kind,
                    SensorValue::from_opt(v, SensorValue::unavailable(msg::sensor_no_reading())),
                    SRC,
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_messages() {
        let sh = Mutex::new(Shared::default());
        handle_line(&sh, r#"{"type":"hello","version":"0.9.6"}"#);
        handle_line(&sh, "noise that isn't JSON");
        handle_line(
            &sh,
            r#"{"type":"data","sensors":[{"id":"/intelcpu/0/temperature/1","hw":"Intel","name":"CPU Package","type":"Temperature","value":61.5},{"id":"/x","hw":"b","name":"n","type":"Power","value":null}],"controls":[{"id":"c","hw":"Nuvoton","name":"Fan #1","min":0,"max":100,"value":40,"software":false}],"limits":["power","current"]}"#,
        );
        let s = sh.lock();
        assert_eq!(s.version.as_deref(), Some("0.9.6"));
        assert_eq!(s.sensors.len(), 2);
        assert_eq!(s.controls[0].max, 100.0);
        assert_eq!(s.limits, Some(vec![Limit::Power, Limit::Current]));
        assert!(s.last_ms > 0);
    }

    #[test]
    fn converts_units() {
        assert_eq!(convert("SmallData", Some(2048.0)), Some((Kind::Data, Some(2.0))));
        assert_eq!(convert("Throughput", Some(5e6)), Some((Kind::Throughput, Some(5.0))));
        assert_eq!(convert("TimeSpan", Some(1.0)), None);
    }

    #[test]
    fn the_job_object_ends_the_child() {
        let job = kill_on_close_job().unwrap();
        let mut c = Command::new("cmd.exe")
            // With the input open, `cmd` waits for a command.
            .arg("/k")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        unsafe { AssignProcessToJobObject(job.raw(), HANDLE(c.as_raw_handle())).unwrap() };
        assert!(c.try_wait().unwrap().is_none());
        drop(job);
        let c = std::cell::RefCell::new(c);
        let gone = || c.borrow_mut().try_wait().unwrap().is_some();
        assert!(crate::core::until(20, gone), "the child survived the closing of the job");
    }
}
