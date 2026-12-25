//! Opening with Windows, in the tray.
//!
//! In Standard Mode, a value in the person's `Run` key is enough. In Full Mode it is a scheduled task with high
//! privilege: without it, Windows would ask for confirmation at every sign-in. Both go through the change history.

use super::cmdline;
use super::error::Res;
use super::reg::{self, Hive, RegValue};
use super::rollback::Change;
use super::sys::tasks;
use super::Ctx;
use crate::i18n::{msg, Key};
use serde::{Deserialize, Serialize};

const MODULE: &str = "autostart";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const NAME: &str = "alkaline";
/// The tests look for another one: on a PC that opens alkaline with Windows, this one is real.
const TASK: &str = if cfg!(test) { r"\alkaline-test" } else { r"\alkaline" };

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Off,
    /// Without Administrator rights.
    Normal,
    /// In Full Mode, without the Windows prompt.
    Full,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct State {
    pub mode: Mode,
    /// The portable version moved to another folder: Windows would try to open a file that is no longer there.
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
        // Bit 0 marks the entries turned off in Task Manager.
        Some(c) if !matches!(reg::read(Hive::Hkcu, APPROVED, NAME), Ok(Some(RegValue::Binary(b))) if b.first().is_some_and(|x| x & 1 == 1)) => {
            State { mode: Mode::Normal, moved: moved(&c) }
        }
        _ => State { mode: Mode::Off, moved: false },
    }
}

pub fn set(ctx: &Ctx, mode: Mode) -> Res<State> {
    if mode == Mode::Full || state().mode == Mode::Full {
        ctx.require_admin(Key::autostart_full)?;
    }
    let rb = &ctx.rollback;
    if let Some(e) = rb.revert_all(Some(MODULE)).1.into_iter().next() {
        return Err(super::ApiError::new(e));
    }
    let title = Key::autostart_on;
    let run = |v: Option<String>| Change::registry(Hive::Hkcu, RUN, NAME, v.map(RegValue::Sz));
    // Undoing may not be enough: the entry may have come from another installation.
    let exe = std::env::current_exe()?.to_string_lossy().into_owned();
    match mode {
        Mode::Off => {
            rb.apply(MODULE, Key::autostart_off, run(None)?)?;
            rb.apply(MODULE, Key::autostart_off, Change::task_definition(TASK, None))?;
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

/// Before the app is removed: takes out whatever would still open this executable, even without a record in the
/// history.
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
    let (exe, user, about) = (esc(exe), esc(user), esc(&msg::autostart_task().to_string()));
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Author>alkaline</Author>
    <Description>{about}</Description>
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
    fn the_task_describes_the_right_program() {
        let x = task_xml(r"C:\Games & more\alkaline.exe", r"PC\ana");
        let (author, command, at_logon) = tasks::parse_xml(&x);
        assert_eq!(author.as_deref(), Some("alkaline"));
        assert_eq!(command.as_deref(), Some(r"C:\Games & more\alkaline.exe --minimized"));
        assert!(at_logon);
    }

    #[test]
    fn turns_on_and_off_through_the_run_key() {
        use crate::core::paths::{temp_dir, Paths};
        let ctx = Ctx::new(Paths::at(temp_dir("autostart")));
        reg::delete_value(Hive::Hkcu, RUN, NAME).unwrap();
        reg::delete_value(Hive::Hkcu, APPROVED, NAME).unwrap();
        assert_eq!(set(&ctx, Mode::Normal).unwrap(), State { mode: Mode::Normal, moved: false });
        // Turned off in Task Manager.
        reg::write(Hive::Hkcu, APPROVED, NAME, &RegValue::Binary(vec![3; 12])).unwrap();
        assert_eq!(state().mode, Mode::Off);
        assert_eq!(set(&ctx, Mode::Normal).unwrap().mode, Mode::Normal);
        // Old folder of the portable version.
        reg::write(Hive::Hkcu, RUN, NAME, &RegValue::Sz(r#""D:\old\alkaline.exe" --minimized"#.into())).unwrap();
        assert!(state().moved);
        assert_eq!(set(&ctx, Mode::Off).unwrap().mode, Mode::Off);
        assert_eq!(reg::read_str(Hive::Hkcu, RUN, NAME), None);
        reg::delete_value(Hive::Hkcu, APPROVED, NAME).unwrap();
    }
}
