//! Cliente do sidecar opcional `alkaline-sensors.exe` (LibreHardwareMonitorLib).
//!
//! Uma linha JSON por mensagem. Ao perder o stdin (saída ou queda do alkaline), o sidecar devolve as
//! ventoinhas ao automático e termina. O processo vive em um Job Object, usado para encerrá-lo à força
//! se ele travar. O próprio sidecar guarda uma referência ao job, para que uma queda do app não o mate
//! antes de restaurar as ventoinhas.

use super::{HardwareSensorProvider, Kind, Limit, ProviderState, ProviderStatus, Reading};
use crate::core::error::{ApiError, Res};
use crate::core::reg::{self, Hive};
use crate::core::value::SensorValue;
use crate::core::win::{now_ms, Handle, CREATE_NO_WINDOW};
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
/// Sem mensagens por este tempo, as leituras são consideradas velhas.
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
        /// Ausente quando a CPU não permite ler os motivos de limitação.
        #[serde(default)]
        limits: Option<Vec<Limit>>,
        #[serde(default, rename = "timings")]
        timings: Vec<DimmTimings>,
    },
    Error {
        message: String,
    },
}

/// Temporizações lidas do SPD de cada pente.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DimmTimings {
    pub slot: String,
    pub text: String,
}

#[derive(Default)]
struct Shared {
    version: Option<String>,
    error: Option<String>,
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

/// Local do executável: ao lado do app (portátil e instalado) ou nos recursos de desenvolvimento.
pub fn executable() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [
        dir.join("sensors").join("alkaline-sensors.exe"),
        dir.join("resources").join("sensors").join("alkaline-sensors.exe"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(r"resources\sensors\alkaline-sensors.exe"),
    ]
    .into_iter()
    .find(|p| p.exists())
}

/// Versão do driver PawnIO, necessário para ler MSRs e o chip Super I/O.
pub fn pawnio_version() -> Option<String> {
    [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO",
    ]
    .iter()
    .find_map(|k| reg::read_str(Hive::Hklm, k, "DisplayVersion"))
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
        let exe = executable().ok_or_else(|| ApiError::unsupported("Componente de sensores ausente"))?;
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
        let stdin = child.stdin.take().expect("stdin redirecionado");
        let stdout = child.stdout.take().expect("stdout redirecionado");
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
        let p = self.proc.as_mut().ok_or_else(|| ApiError::unsupported("Os sensores profundos não estão ativos"))?;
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
    /// Encerra em ordem: fechar o stdin faz o sidecar restaurar as ventoinhas e sair.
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
        Message::Error { message } => s.error = Some(message),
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

/// Converte tipo e unidade do LibreHardwareMonitor para os do alkaline.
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
            ProviderState::RequiresAdmin => {
                "Temperatura por núcleo, VRM, tensões e ventoinhas da placa-mãe exigem o modo completo.".into()
            }
            ProviderState::MissingComponent if executable().is_none() => {
                "Esta versão foi gerada sem o componente de sensores profundos.".into()
            }
            ProviderState::MissingComponent => {
                "Falta o driver PawnIO, assinado e de código aberto. Sem ele, o Windows não permite ler temperatura por \
                 núcleo, tensões e ventoinhas da placa-mãe."
                    .into()
            }
            ProviderState::Active => match (&s.version, &s.error) {
                (_, Some(e)) => e.clone(),
                (Some(v), _) => format!("LibreHardwareMonitor {v} ativo."),
                _ => "Iniciando a leitura dos sensores.".into(),
            },
            _ => s
                .error
                .clone()
                .unwrap_or_else(|| "O componente de sensores não iniciou.".into()),
        };
        ProviderStatus { id: "sidecar", name: "Sensores profundos (LibreHardwareMonitor)", state: self.state, detail }
    }

    fn poll(&mut self, out: &mut Vec<Reading>) {
        if let Some(p) = self.proc.as_mut() {
            if let Ok(Some(_)) = p.child.try_wait() {
                self.state = ProviderState::Failed;
                self.shared.lock().error = Some("O componente de sensores foi encerrado.".into());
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
                    SensorValue::from_opt(v, SensorValue::unavailable("sem leitura")),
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
    fn interpreta_mensagens() {
        let sh = Mutex::new(Shared::default());
        handle_line(&sh, r#"{"type":"hello","version":"0.9.6"}"#);
        handle_line(&sh, "ruído que não é JSON");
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
    fn converte_unidades() {
        assert_eq!(convert("SmallData", Some(2048.0)), Some((Kind::Data, Some(2.0))));
        assert_eq!(convert("Throughput", Some(5e6)), Some((Kind::Throughput, Some(5.0))));
        assert_eq!(convert("TimeSpan", Some(1.0)), None);
    }

    #[test]
    fn job_object_encerra_o_filho() {
        let job = kill_on_close_job().unwrap();
        let mut c = Command::new("cmd.exe")
            .args(["/c", "ping -n 30 127.0.0.1 >nul"])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        unsafe { AssignProcessToJobObject(job.raw(), HANDLE(c.as_raw_handle())).unwrap() };
        assert!(c.try_wait().unwrap().is_none());
        drop(job);
        let t = std::time::Instant::now();
        while c.try_wait().unwrap().is_none() {
            assert!(t.elapsed().as_secs() < 5, "o filho sobreviveu ao fechamento do job");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}
