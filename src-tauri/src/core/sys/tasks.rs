//! Task Scheduler through COM.

use super::with_com;
use crate::core::error::Res;
#[cfg(test)]
use crate::core::pretend;
use serde::Serialize;
use windows::core::BSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, VARIANT_BOOL};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Variant::VARIANT;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub path: String,
    pub name: String,
    pub enabled: bool,
    pub author: Option<String>,
    pub command: Option<String>,
    /// Fires at sign-in or at startup.
    pub at_startup: bool,
}

unsafe fn service() -> Res<ITaskService> {
    let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
    s.Connect(&VARIANT::default(), &VARIANT::default(), &VARIANT::default(), &VARIANT::default())?;
    Ok(s)
}

/// Tasks outside `\Microsoft\`: the ones installed by programs and by the person.
pub fn list_user_tasks() -> Res<Vec<Task>> {
    with_com(|| unsafe {
        let svc = service()?;
        let mut out = vec![];
        let mut stack = vec![svc.GetFolder(&BSTR::from("\\"))?];
        while let Some(folder) = stack.pop() {
            if let Ok(subs) = folder.GetFolders(0) {
                for i in 1..=subs.Count().unwrap_or(0) {
                    if let Ok(f) = subs.get_Item(&VARIANT::from(i)) {
                        let p = f.Path().map(|b| b.to_string()).unwrap_or_default();
                        if !p.to_lowercase().starts_with("\\microsoft") {
                            stack.push(f);
                        }
                    }
                }
            }
            let Ok(tasks) = folder.GetTasks(TASK_ENUM_HIDDEN.0) else {
                continue;
            };
            for i in 1..=tasks.Count().unwrap_or(0) {
                if let Ok(t) = tasks.get_Item(&VARIANT::from(i)) {
                    if let Ok(t) = describe(&t) {
                        out.push(t);
                    }
                }
            }
        }
        out.sort_by_key(|t| t.name.to_lowercase());
        Ok(out)
    })
}

unsafe fn describe(t: &IRegisteredTask) -> Res<Task> {
    let xml = t.Xml().map(|b| b.to_string()).unwrap_or_default();
    let (author, command, at_startup) = parse_xml(&xml);
    Ok(Task {
        path: t.Path()?.to_string(),
        name: t.Name()?.to_string(),
        enabled: t.Enabled()?.as_bool(),
        author,
        command,
        at_startup,
    })
}

/// (author, command, fires at startup)
pub fn parse_xml(xml: &str) -> (Option<String>, Option<String>, bool) {
    // The XML declares UTF-16 but arrives already decoded; the declaration gets in the parser's way.
    let body = xml.find("<Task").map(|i| &xml[i..]).unwrap_or(xml);
    let Ok(doc) = roxmltree::Document::parse(body) else {
        return (None, None, false);
    };
    let text = |tag: &str| {
        doc.descendants()
            .find(|n| n.has_tag_name(("http://schemas.microsoft.com/windows/2004/02/mit/task", tag)))
            .and_then(|n| n.text())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let startup = doc.descendants().any(|n| matches!(n.tag_name().name(), "LogonTrigger" | "BootTrigger"));
    let cmd = text("Command").map(|c| match text("Arguments") {
        Some(a) => format!("{c} {a}"),
        None => c,
    });
    (text("Author"), cmd, startup)
}

/// Complete definition of a task, in XML. `None` = the task doesn't exist.
pub fn definition(path: &str) -> Option<String> {
    let p = path.to_string();
    with_com(move || unsafe {
        let t = service()?.GetFolder(&BSTR::from("\\"))?.GetTask(&BSTR::from(p))?;
        Ok(t.Xml()?.to_string())
    })
    .ok()
}

/// Creates or replaces a task; `None` deletes it.
pub fn define(path: &str, xml: Option<&str>) -> Res<()> {
    #[cfg(test)]
    pretend::stop("a scheduled task");
    let (p, xml) = (path.to_string(), xml.map(String::from));
    with_com(move || unsafe {
        let root = service()?.GetFolder(&BSTR::from("\\"))?;
        match xml {
            Some(x) => {
                let none = VARIANT::default();
                let how = TASK_CREATE_OR_UPDATE.0;
                root.RegisterTask(
                    &BSTR::from(p),
                    &BSTR::from(x),
                    how,
                    &none,
                    &none,
                    TASK_LOGON_INTERACTIVE_TOKEN,
                    &none,
                )?;
            }
            None if root.GetTask(&BSTR::from(p.as_str())).is_ok() => root.DeleteTask(&BSTR::from(p), 0)?,
            None => {}
        }
        Ok(())
    })
}

/// Is it turned on? `None` = there is no such task, as when its program was uninstalled.
pub fn state(path: &str) -> Res<Option<bool>> {
    #[cfg(test)]
    if let Some(state) = pretend::get(&format!("task:{path}")) {
        return Ok(state);
    }
    let p = path.to_string();
    with_com(move || unsafe {
        let missing = [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND].map(|e| e.to_hresult());
        match service()?.GetFolder(&BSTR::from("\\"))?.GetTask(&BSTR::from(p)) {
            Ok(t) => Ok(Some(t.Enabled()?.as_bool())),
            Err(e) if missing.contains(&e.code()) => Ok(None),
            Err(e) => Err(e.into()),
        }
    })
}

pub fn is_enabled(path: &str) -> Res<bool> {
    state(path)?.ok_or_else(|| windows::core::Error::from(ERROR_FILE_NOT_FOUND).into())
}

pub fn set_enabled(path: &str, on: bool) -> Res<()> {
    #[cfg(test)]
    if let Some(state) = pretend::get::<Option<bool>>(&format!("task:{path}")) {
        let state = state.map(|_| on).ok_or_else(|| windows::core::Error::from(ERROR_FILE_NOT_FOUND))?;
        pretend::put(&format!("task:{path}"), &state);
        return Ok(());
    }
    #[cfg(test)]
    pretend::stop("a scheduled task");
    let p = path.to_string();
    with_com(move || unsafe {
        let t = service()?.GetFolder(&BSTR::from("\\"))?.GetTask(&BSTR::from(p))?;
        t.SetEnabled(VARIANT_BOOL::from(on))?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::shake;

    const TASK: &str = r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Author>ACME</Author></RegistrationInfo>
  <Triggers><LogonTrigger><Enabled>true</Enabled></LogonTrigger></Triggers>
  <Actions><Exec><Command>C:\a.exe</Command><Arguments>/bg</Arguments></Exec></Actions>
</Task>"#;

    #[test]
    fn reads_the_xml_of_a_task() {
        assert_eq!(parse_xml(TASK), (Some("ACME".into()), Some(r"C:\a.exe /bg".into()), true));
        assert_eq!(parse_xml("garbage"), (None, None, false));
    }

    #[test]
    fn a_damaged_task_stops_nothing() {
        shake::text(TASK, |x| drop(parse_xml(x)));
    }
}
