//! Background programs that can be closed before a game and opened again.

use crate::core::apps::{self, App};
use crate::core::win::memory;
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Key};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Programs closed from here, to reopen.
static CLOSED: Mutex<Vec<App>> = Mutex::new(Vec::new());

#[derive(Serialize)]
pub struct Background {
    #[serde(flatten)]
    app: App,
    /// What stops working while the program is closed.
    loses: Option<Key>,
}

#[derive(Serialize)]
pub struct Apps {
    apps: Vec<Background>,
    /// Closed from here and not reopened yet, with the memory they used.
    closed: Vec<App>,
    ram: Ram,
}

#[derive(Serialize)]
pub struct Ram {
    used: u64,
    total: u64,
}

pub fn list(_: &Arc<Ctx>, _: ()) -> Res<Apps> {
    let running = apps::running();
    let mut closed = CLOSED.lock();
    // What opened again, by itself or by the person, leaves the list.
    closed.retain(|c| !running.iter().any(|a| a.path.eq_ignore_ascii_case(&c.path)));
    let (total, free) = memory();
    Ok(Apps {
        closed: closed.clone(),
        apps: running.into_iter().map(|app| Background { loses: loses(&app.exe), app }).collect(),
        ram: Ram { used: total.saturating_sub(free), total },
    })
}

#[derive(Deserialize)]
pub struct CloseArgs {
    /// Names of the executables.
    apps: Vec<String>,
}

#[derive(Serialize, Debug)]
pub struct Closed {
    closed: Vec<String>,
    /// They stayed open, usually because there is something to save.
    kept: Vec<String>,
    /// Memory that the closed programs used.
    freed: u64,
}

pub fn close(_: &Arc<Ctx>, a: CloseArgs) -> Res<Closed> {
    if a.apps.is_empty() {
        return Err(ApiError::invalid(msg::optimizer_no_program()));
    }
    let before = apps::running();
    let r = apps::close(&a.apps);
    let gone: Vec<App> =
        before.into_iter().filter(|a| r.closed.iter().any(|p| p.eq_ignore_ascii_case(&a.path))).collect();
    let out = Closed {
        closed: gone.iter().map(|a| a.exe.clone()).collect(),
        kept: r.kept,
        freed: gone.iter().map(|a| a.memory).sum(),
    };
    let mut closed = CLOSED.lock();
    closed.retain(|c| !gone.iter().any(|g| g.path == c.path));
    closed.extend(gone);
    Ok(out)
}

#[derive(Deserialize)]
pub struct ReopenArgs {
    /// Names of the executables; empty reopens all of them.
    apps: Vec<String>,
}

/// Reopens what was closed from here. Returns the ones that didn't open.
pub fn reopen(_: &Arc<Ctx>, a: ReopenArgs) -> Res<Vec<String>> {
    let list: Vec<App> = {
        let mut closed = CLOSED.lock();
        let (go, stay) = std::mem::take(&mut *closed)
            .into_iter()
            .partition(|c| a.apps.is_empty() || a.apps.iter().any(|n| n.eq_ignore_ascii_case(&c.exe)));
        *closed = stay;
        go
    };
    Ok(apps::reopen(&list.into_iter().map(|c| c.path).collect::<Vec<_>>()))
}

/// Known programs whose absence is noticed.
fn loses(exe: &str) -> Option<Key> {
    let n = exe.to_lowercase();
    let any = |l: &[&str]| l.iter().any(|p| n.starts_with(p));
    Some(if any(&["onedrive", "googledrivefs", "dropbox", "icloud", "megasync"]) {
        Key::loses_sync
    } else if any(&["discord", "ms-teams", "teams", "slack", "whatsapp", "telegram", "zoom", "skype", "signal"]) {
        Key::loses_messages
    } else if any(&["steam.exe", "steamservice"]) {
        Key::loses_steam
    } else if any(&[
        "epicgameslauncher",
        "eadesktop",
        "eabackgroundservice",
        "upc.exe",
        "ubisoftconnect",
        "battle.net",
        "agent.exe",
        "riotclient",
        "galaxyclient",
        "xboxpcapp",
    ]) {
        Key::loses_store
    } else if any(&["chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc.exe"]) {
        Key::loses_tabs
    } else if any(&["spotify", "itunes", "applemusic", "deezer", "tidal"]) {
        Key::loses_music
    } else if any(&["icue", "razer", "lghub", "logioptions", "steelseries", "hyperx", "openrgb", "signalrgb"]) {
        Key::loses_lighting
    } else if any(&["obs", "streamlabs", "medal", "outplayed", "nvidia share", "nvsphelper"]) {
        Key::loses_recording
    } else if any(&["wallpaper", "rainmeter", "lively"]) {
        Key::loses_wallpaper
    } else if any(&["phoneexperiencehost", "yourphone", "crossdevice"]) {
        Key::loses_phone
    } else if any(&["1password", "bitwarden", "keepass", "lastpass", "dashlane"]) {
        Key::loses_passwords
    } else if any(&["powertoys", "autohotkey", "everything", "sharex", "lightshot"]) {
        Key::loses_shortcuts
    } else if any(&[
        "googleupdate",
        "adobearm",
        "ccxprocess",
        "adobecollabsync",
        "adobeupdate",
        "jusched",
        "opera_autoupdate",
    ]) {
        Key::loses_updates
    } else {
        return None;
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};

    #[test]
    fn says_what_is_lost() {
        assert_eq!(loses("OneDrive.exe"), Some(Key::loses_sync));
        assert!(loses("Discord.exe").is_some());
        assert!(loses("program.exe").is_none());
    }

    #[test]
    fn closing_requires_a_choice() {
        let ctx = Ctx::new(Paths::at(temp_dir("optimizer-close")));
        assert_eq!(close(&ctx, CloseArgs { apps: vec![] }).unwrap_err().code, "invalid");
        let r = close(&ctx, CloseArgs { apps: vec!["lsass.exe".into(), "does-not-exist.exe".into()] }).unwrap();
        assert!(r.closed.is_empty() && r.freed == 0, "{r:?}");
    }
}
