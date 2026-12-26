//! Client of the optional sidecar `alkaline-sensors.exe` (LibreHardwareMonitorLib).
//!
//! One JSON line per message. When it loses stdin (alkaline exits or crashes), the sidecar gives the fans back to
//! automatic control and ends. The process lives in a Job Object, used to kill it if it hangs. The sidecar itself keeps
//! a reference to the job, so that a crash of the app doesn't kill it before it restores the fans.

use super::{HardwareSensorProvider, Kind, Limit, ProviderState, ProviderStatus};
use crate::core::child::kill_on_close_job;
use crate::core::error::{ApiError, Res};
use crate::core::paths::beside_exe;
use crate::core::reg::{self, Hive};
use crate::core::telemetry::SensorTable;
use crate::core::value::SensorValue;
use crate::core::win::{Handle, CREATE_NO_WINDOW};
use crate::i18n::{msg, Text};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE};
use windows::Win32::System::JobObjects::{AssignProcessToJobObject, TerminateJobObject};
use windows::Win32::System::Threading::GetCurrentProcess;

const SRC: &str = "LibreHardwareMonitor";
/// Without messages for this long, or for two turns at a slower pace, the readings are considered stale.
const PATIENCE: Duration = Duration::from_secs(8);
/// When the sidecar ends by itself, it comes back after this pause, and only a few times in a row: one that always fails
/// would keep opening and closing.
const PAUSE: Duration = Duration::from_secs(10);
const TRIES: u32 = 3;
/// After working for this long, the count starts over.
const SETTLED: Duration = Duration::from_secs(600);
/// How long the refusal of an order is told. A fan's order is repeated more often than this, so one that keeps failing
/// stays.
const TROUBLE: Duration = Duration::from_secs(30);
/// Closing, the sidecar ends by itself within 5 seconds, and until then it may still be giving a fan back.
const GOODBYE: Duration = Duration::from_secs(6);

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
        #[serde(default)]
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
    /// Why it isn't working.
    error: Option<Text>,
    /// The last order that didn't go through, with the sidecar working.
    trouble: Option<(Text, Instant)>,
    /// When the last readings arrived.
    last: Option<Instant>,
    sensors: Vec<RawSensor>,
    controls: Vec<FanControl>,
    limits: Option<Vec<Limit>>,
    timings: Vec<DimmTimings>,
}

pub struct Sidecar {
    shared: Arc<Mutex<Shared>>,
    state: ProviderState,
    proc: Option<Proc>,
    exe: Option<PathBuf>,
    /// Pace that the app asked for, repeated to a sidecar that comes back.
    interval: Option<u64>,
    /// When it last opened or ended.
    since: Instant,
    /// How many times in a row it ended by itself.
    ended: u32,
    starts: u32,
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

impl Sidecar {
    pub fn start(elevated: bool) -> Self {
        let mut s = Self::of(executable());
        if !elevated {
            s.state = ProviderState::RequiresAdmin;
        } else if s.exe.is_none() || pawnio_version().is_none() {
            s.state = ProviderState::MissingComponent;
        } else {
            s.open();
        }
        s
    }

    fn of(exe: Option<PathBuf>) -> Self {
        Self {
            shared: Arc::default(),
            state: ProviderState::NotPresent,
            proc: None,
            exe,
            interval: None,
            since: Instant::now(),
            ended: 0,
            starts: 0,
        }
    }

    fn open(&mut self) {
        self.ended = 0;
        self.launch();
    }

    fn launch(&mut self) {
        self.since = Instant::now();
        self.shared.lock().error = None;
        match self.spawn() {
            Ok(()) => {
                self.state = ProviderState::Active;
                self.starts += 1;
                if let Some(ms) = self.interval {
                    self.set_interval(ms);
                }
            }
            Err(e) => self.failed(e.message),
        }
    }

    /// It ended by itself. The reason may have come right before.
    fn closed(&mut self) {
        let why = self.shared.lock().error.take().unwrap_or_else(msg::sidecar_ended);
        self.failed(why);
    }

    fn failed(&mut self, why: Text) {
        self.ended = if self.since.elapsed() > SETTLED { 1 } else { self.ended + 1 };
        self.since = Instant::now();
        self.state = ProviderState::Failed;
        self.shared.lock().error = Some(why);
    }

    /// How many times it opened. A new number means that the sidecar no longer knows what was asked of it before.
    pub fn starts(&self) -> u32 {
        self.starts
    }

    fn spawn(&mut self) -> Res<()> {
        let exe = self.exe.clone().ok_or_else(|| ApiError::unsupported(msg::sidecar_missing()))?;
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
        self.interval = Some(ms);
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

    fn patience(&self) -> Duration {
        PATIENCE.max(Duration::from_millis(self.interval.unwrap_or(0)) * 2)
    }

    fn fresh(&self) -> bool {
        self.proc.is_some() && self.shared.lock().last.is_some_and(|t| t.elapsed() < self.patience())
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
        self.ended = 0;
        if let Some(p) = self.proc.take() {
            let Proc { mut child, stdin, job } = p;
            drop(stdin);
            let start = Instant::now();
            while start.elapsed() < GOODBYE {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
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
        Message::Error { code, message } => match code.as_str() {
            "busy" => s.trouble = Some((msg::sidecar_busy(), Instant::now())),
            "command" => s.trouble = Some((msg::sidecar_refused(message), Instant::now())),
            _ => s.error = Some(msg::sidecar_read_failed(message)),
        },
        Message::Data { sensors, controls, limits, timings } => {
            s.last = Some(Instant::now());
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
            ProviderState::Active => match (&s.version, &s.error, &s.trouble) {
                (_, Some(e), _) => e.clone(),
                (_, _, Some((t, at))) if at.elapsed() < TROUBLE => t.clone(),
                (Some(v), ..) => msg::sidecar_active(v),
                _ => msg::sidecar_starting(),
            },
            _ => s.error.clone().unwrap_or_else(msg::sidecar_failed),
        };
        ProviderStatus { id: "sidecar", name: msg::sidecar_name(), state: self.state, detail }
    }

    fn poll(&mut self, out: &mut SensorTable) {
        if let Some(p) = self.proc.as_mut() {
            if let Ok(Some(_)) = p.child.try_wait() {
                self.proc = None;
                self.closed();
            }
        } else if (1..=TRIES).contains(&self.ended) && self.since.elapsed() >= PAUSE {
            self.launch();
        }
        if !self.fresh() {
            return;
        }
        let s = self.shared.lock();
        for r in &s.sensors {
            if let Some((kind, v)) = convert(&r.kind, r.value) {
                let v = SensorValue::from_opt(v, SensorValue::unavailable(msg::sensor_no_reading()));
                out.put(format_args!("lhm{}", r.id), &r.hw, kind, v, SRC, || Text::plain(&r.name));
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
        assert!(s.last.is_some());
    }

    /// A refusal stayed on the screen until alkaline was opened again, even with the next orders going through.
    #[test]
    fn a_refused_order_is_told_only_while_it_lasts() {
        let mut s = Sidecar::of(None);
        s.state = ProviderState::Active;
        handle_line(&s.shared, r#"{"type":"hello","version":"0.9.6"}"#);
        let fine = s.status().detail;
        handle_line(&s.shared, r#"{"type":"error","code":"busy"}"#);
        assert_eq!(s.status().detail, msg::sidecar_busy());
        handle_line(&s.shared, r#"{"type":"error","code":"command","message":"no"}"#);
        assert_eq!(s.status().detail, msg::sidecar_refused("no"));
        let long_ago = Instant::now().checked_sub(TROUBLE).unwrap();
        s.shared.lock().trouble.as_mut().unwrap().1 = long_ago;
        assert_eq!(s.status().detail, fine);
    }

    /// "Ended by itself" took the place of the reason, which had come right before.
    #[test]
    fn the_reason_of_an_ending_stays() {
        let mut s = Sidecar::of(None);
        handle_line(&s.shared, r#"{"type":"error","code":"read","message":"no driver"}"#);
        s.closed();
        assert_eq!(s.status().detail, msg::sidecar_read_failed("no driver"));
        s.shared.lock().error = None;
        s.closed();
        assert_eq!(s.status().detail, msg::sidecar_ended());
    }

    /// With one reading every 10 seconds, the old limit of 8 left the sensors empty part of the time.
    #[test]
    fn a_slow_pace_is_not_a_stopped_helper() {
        let mut s = Sidecar::of(None);
        assert_eq!(s.patience(), PATIENCE);
        s.set_interval(10_000);
        assert!(s.patience() > Duration::from_secs(15));
        assert!(!s.fresh(), "nothing arrived yet");
    }

    #[test]
    fn converts_units() {
        assert_eq!(convert("SmallData", Some(2048.0)), Some((Kind::Data, Some(2.0))));
        assert_eq!(convert("Throughput", Some(5e6)), Some((Kind::Throughput, Some(5.0))));
        assert_eq!(convert("TimeSpan", Some(1.0)), None);
    }

    /// A helper that ended used to stay off until the app was opened again.
    #[test]
    fn it_comes_back_after_ending_by_itself() {
        // Ends right after opening, like a helper whose driver fails.
        let mut s = Sidecar::of(Some(PathBuf::from(r"C:\windows\system32\where.exe")));
        s.open();
        let mut starts = 0;
        loop {
            assert_eq!(s.state, ProviderState::Active);
            starts += 1;
            assert_eq!(s.starts(), starts);
            let c = std::cell::RefCell::new(&mut s);
            let ended = || {
                c.borrow_mut().poll(&mut SensorTable::default());
                c.borrow().state == ProviderState::Failed
            };
            assert!(crate::core::until(20, ended), "the end of the helper wasn't noticed");
            s.poll(&mut SensorTable::default());
            assert!(s.proc.is_none(), "it waits a little before trying again");
            s.since = Instant::now().checked_sub(PAUSE).unwrap();
            s.poll(&mut SensorTable::default());
            if s.proc.is_none() {
                break;
            }
        }
        assert_eq!(starts, 1 + TRIES, "one that always fails isn't opened forever");
        // Installing the driver again starts over.
        s.open();
        assert_eq!((s.state, s.ended), (ProviderState::Active, 0));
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
