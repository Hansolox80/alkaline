//! Abrir com o Windows, na bandeja.
//!
//! No modo comum basta um valor na chave `Run` da pessoa. No modo completo é uma tarefa agendada com privilégio
//! alto: sem ela, o Windows pediria confirmação a cada logon. As duas formas passam pelo histórico de alterações.

use super::cmdline;
use super::error::Res;
use super::reg::{self, Hive, RegValue};
use super::rollback::Change;
use super::sys::tasks;
use super::Ctx;
use serde::{Deserialize, Serialize};

const MODULE: &str = "autostart";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const NAME: &str = "alkaline";
const TASK: &str = r"\alkaline";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Off,
    /// Sem Admin.
    Normal,
    /// Em modo completo, sem a pergunta do Windows.
    Full,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct State {
    pub mode: Mode,
    /// A versão portátil mudou de pasta: o Windows tentaria abrir um arquivo que não está mais lá.
    pub moved: bool,
}

pub fn state() -> State {
    let moved = |command: &str| {
        let here = std::env::current_exe().unwrap_or_default();
        !cmdline::program(command).is_some_and(|p| p.to_string_lossy().eq_ignore_ascii_case(&here.to_string_lossy()))
    };
    if let Some(xml) = tasks::definition(TASK) {
        let (_, command, at_logon) = tasks::parse_xml(&xml);
        if at_logon && tasks::is_enabled(TASK).unwrap_or(false) {
            return State { mode: Mode::Full, moved: moved(&command.unwrap_or_default()) };
        }
    }
    match reg::read_str(Hive::Hkcu, RUN, NAME) {
        // O bit 0 marca as entradas desligadas pelo Gerenciador de Tarefas.
        Some(c) if !matches!(reg::read(Hive::Hkcu, APPROVED, NAME), Ok(Some(RegValue::Binary(b))) if b.first().is_some_and(|x| x & 1 == 1)) => {
            State { mode: Mode::Normal, moved: moved(&c) }
        }
        _ => State { mode: Mode::Off, moved: false },
    }
}

pub fn set(ctx: &Ctx, mode: Mode) -> Res<State> {
    if mode == Mode::Full || state().mode == Mode::Full {
        ctx.require_admin("Abrir com o Windows em modo completo")?;
    }
    let rb = &ctx.rollback;
    if let Some(e) = rb.revert_all(Some(MODULE)).1.into_iter().next() {
        return Err(super::ApiError::new(e));
    }
    let title = "Abrir o alkaline com o Windows";
    let run = |v: Option<String>| Change::registry(Hive::Hkcu, RUN, NAME, v.map(RegValue::Sz));
    // Desfazer pode não bastar: a entrada pode ter vindo de outra instalação.
    let exe = std::env::current_exe()?.to_string_lossy().into_owned();
    match mode {
        Mode::Off => {
            rb.apply(MODULE, "Não abrir o alkaline com o Windows", run(None)?)?;
            rb.apply(MODULE, "Não abrir o alkaline com o Windows", Change::task_definition(TASK, None))?;
        }
        Mode::Normal => {
            rb.apply(MODULE, title, Change::registry(Hive::Hkcu, APPROVED, NAME, None)?)?;
            rb.apply(MODULE, title, run(Some(format!("\"{exe}\" --minimized")))?)?;
        }
        Mode::Full => {
            rb.apply(MODULE, title, run(None)?)?;
            rb.apply(MODULE, title, Change::task_definition(TASK, Some(task_xml(&exe, &user()))))?;
        }
    }
    Ok(state())
}

/// Antes de remover o app: tira o que ainda abriria este executável, mesmo sem registro no histórico.
pub fn forget() -> Res<()> {
    match state() {
        State { mode: Mode::Normal, moved: false } => {
            reg::delete_value(Hive::Hkcu, RUN, NAME)?;
            reg::delete_value(Hive::Hkcu, APPROVED, NAME)
        }
        State { mode: Mode::Full, moved: false } => tasks::define(TASK, None),
        _ => Ok(()),
    }
}

fn user() -> String {
    let v = |k| std::env::var(k).unwrap_or_default();
    format!(r"{}\{}", v("USERDOMAIN"), v("USERNAME"))
}

fn task_xml(exe: &str, user: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let (exe, user) = (esc(exe), esc(user));
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Author>alkaline</Author>
    <Description>Abre o alkaline em modo completo, na bandeja, quando você entra no Windows.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId><Delay>PT5S</Delay></LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>6</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec><Command>{exe}</Command><Arguments>--minimized</Arguments></Exec>
  </Actions>
</Task>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tarefa_descreve_o_programa_certo() {
        let x = task_xml(r"C:\Jogos & cia\alkaline.exe", r"PC\ana");
        let (author, command, at_logon) = tasks::parse_xml(&x);
        assert_eq!(author.as_deref(), Some("alkaline"));
        assert_eq!(command.as_deref(), Some(r"C:\Jogos & cia\alkaline.exe --minimized"));
        assert!(at_logon);
    }

    #[test]
    fn liga_e_desliga_pela_chave_run() {
        use crate::core::paths::{temp_dir, Paths};
        let ctx = Ctx::new(Paths::at(temp_dir("autostart")));
        reg::delete_value(Hive::Hkcu, RUN, NAME).unwrap();
        reg::delete_value(Hive::Hkcu, APPROVED, NAME).unwrap();
        assert_eq!(set(&ctx, Mode::Normal).unwrap(), State { mode: Mode::Normal, moved: false });
        // Desligada pelo Gerenciador de Tarefas.
        reg::write(Hive::Hkcu, APPROVED, NAME, &RegValue::Binary(vec![3; 12])).unwrap();
        assert_eq!(state().mode, Mode::Off);
        assert_eq!(set(&ctx, Mode::Normal).unwrap().mode, Mode::Normal);
        // Pasta antiga da versão portátil.
        reg::write(Hive::Hkcu, RUN, NAME, &RegValue::Sz(r#""D:\antigo\alkaline.exe" --minimized"#.into())).unwrap();
        assert!(state().moved);
        assert_eq!(set(&ctx, Mode::Off).unwrap().mode, Mode::Off);
        assert_eq!(reg::read_str(Hive::Hkcu, RUN, NAME), None);
        reg::delete_value(Hive::Hkcu, APPROVED, NAME).unwrap();
    }
}
