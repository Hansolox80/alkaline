//! Modes of the PC for AI: the whole PC for the model, or long jobs without noise. Both only change what can be undone, and
//! turning them off gives everything back.

use crate::core::apps;
use crate::core::paths::{read_json, write_json};
use crate::core::rollback::Change;
use crate::core::sys::power;
use crate::core::win::now_ms;
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use crate::modules::{eco, fans};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

const MODULE: &str = "ai_mode";
const FILE: &str = "ai-mode.json";
static LOCK: Mutex<()> = Mutex::new(());
/// The server consults the mode when it opens a model, and the screens every few seconds.
static CACHE: Mutex<Option<(PathBuf, Store)>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Off,
    Dedicated,
    Quiet,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Store {
    mode: Mode,
    since: u64,
    /// Changes in the history.
    entries: Vec<u64>,
    /// Programs closed when it was turned on.
    closed: Vec<String>,
    reopen: bool,
    curve: Option<u32>,
    /// What was Eco Mode before the quiet one: off or at another level.
    eco: Option<eco::Level>,
    /// What didn't work when it was turned on.
    notes: Vec<Text>,
    /// Why the curve didn't come back when the app opened.
    fans: Option<Text>,
}

fn read(ctx: &Ctx) -> Store {
    let path = ctx.paths.undo.join(FILE);
    let mut c = CACHE.lock();
    match c.as_ref() {
        Some((p, s)) if *p == path => s.clone(),
        _ => {
            let s: Store = read_json(&path).unwrap_or_default();
            *c = Some((path, s.clone()));
            s
        }
    }
}

fn write(ctx: &Ctx, s: &Store) -> Res<()> {
    let path = ctx.paths.undo.join(FILE);
    write_json(&path, s)?;
    *CACHE.lock() = Some((path, s.clone()));
    Ok(())
}

/// Undoing through the history also counts, as in Eco Mode. But the fans and the closed programs aren't in the history: while
/// they wait for the end of the mode, it's on, and its screen can end it.
fn current(ctx: &Ctx, s: &Store) -> Mode {
    let waiting = s.curve.is_some() || (s.reopen && !s.closed.is_empty());
    match s.mode {
        Mode::Dedicated if !waiting && !s.entries.is_empty() && ctx.rollback.active_of(MODULE).is_empty() => Mode::Off,
        Mode::Quiet if !eco::is_on(ctx) => Mode::Off,
        m => m,
    }
}

/// Long jobs without noise: the server opens with half of the threads.
pub fn is_quiet(ctx: &Ctx) -> bool {
    current(ctx, &read(ctx)) == Mode::Quiet
}

#[derive(Clone, Debug, Serialize)]
pub struct Curve {
    pub id: u32,
    pub name: Text,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub mode: Mode,
    pub since: Option<u64>,
    /// Programs that come back when it's turned off.
    pub closed: Vec<String>,
    pub notes: Vec<Text>,
    /// Fan curves that can be used. Empty = without control of the fans on this PC or without Full Mode.
    pub curves: Vec<Curve>,
    pub elevated: bool,
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let s = read(ctx);
    let mode = current(ctx, &s);
    let curves = if ctx.elevated && fans::ready(ctx) { fans::curves(ctx) } else { vec![] };
    Ok(Status {
        mode,
        since: (mode != Mode::Off).then_some(s.since),
        closed: if s.reopen { s.closed.iter().map(|p| file_name(p)).collect() } else { vec![] },
        notes: if mode == Mode::Off { vec![] } else { s.notes.into_iter().chain(s.fans).collect() },
        curves: curves.into_iter().map(|(id, name)| Curve { id, name }).collect(),
        elevated: ctx.elevated,
    })
}

fn file_name(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or(path).to_string()
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Args {
    pub mode: Mode,
    /// Programs to close, by the name of the executable.
    pub close: Vec<String>,
    pub reopen: bool,
    /// High performance power plan.
    pub power: bool,
    pub curve: Option<u32>,
    pub level: Option<eco::Level>,
}

pub fn set(ctx: &Arc<Ctx>, a: Args) -> Res<Status> {
    let _g = LOCK.lock();
    // Always starts from the original state, also when changing from one mode to the other.
    undo(ctx)?;
    let mut s = Store { mode: a.mode, since: now_ms(), reopen: a.reopen, ..Default::default() };
    match a.mode {
        Mode::Off => return status(ctx, ()),
        Mode::Dedicated => {
            if a.power {
                let title = msg::ai_mode_plan();
                let plan = power::plan_of(power::HIGH_PERFORMANCE)?;
                s.entries.extend(ctx.rollback.apply(MODULE, title, Change::power_scheme(&plan)?)?);
            }
            // From here on, nothing stops the mode: what fails is told.
            write(ctx, &s)?;
            if let Some(id) = a.curve {
                match fans::follow(ctx, fans::By::Ai, Some(id)) {
                    Ok(()) => s.curve = Some(id),
                    Err(e) => s.notes.push(msg::ai_mode_fans_failed(&e.message)),
                }
            }
            if !a.close.is_empty() {
                let c = apps::close(&a.close);
                if !c.kept.is_empty() {
                    let kept: Vec<String> = c.kept.iter().map(|p| file_name(p)).collect();
                    s.notes.push(msg::ai_mode_kept(kept.join(", ")));
                }
                s.closed = c.closed;
            }
        }
        Mode::Quiet => {
            s.eco = eco::level(ctx);
            eco::turn(ctx, Some(a.level.unwrap_or_default()))?;
        }
    }
    write(ctx, &s)?;
    status(ctx, ())
}

/// Gives back what the mode changed.
fn undo(ctx: &Arc<Ctx>) -> Res<()> {
    let s = read(ctx);
    let was = current(ctx, &s);
    let failed = ctx.rollback.revert_all(Some(MODULE)).1.into_iter().next();
    if s.curve.is_some() {
        let _ = fans::follow(ctx, fans::By::Ai, None);
    }
    if was == Mode::Quiet {
        eco::turn(ctx, s.eco)?;
    }
    if s.reopen && !s.closed.is_empty() {
        apps::reopen(&s.closed);
    }
    write(ctx, &Store::default())?;
    match failed {
        Some(e) => Err(ApiError::new(e)),
        None => Ok(()),
    }
}

/// The curve of the fans only exists while the app is open: with the mode on, it comes back here.
pub fn start(ctx: &Arc<Ctx>) {
    let s = read(ctx);
    if let Some(id) = s.curve.filter(|_| current(ctx, &s) == Mode::Dedicated) {
        note_fans(ctx, fans::follow_soon(ctx, fans::By::Ai, Some(id)).err());
    }
}

fn note_fans(ctx: &Ctx, failed: Option<ApiError>) {
    let s = read(ctx);
    let why = failed.map(|e| msg::ai_mode_fans_failed(&e.message));
    if s.fans != why {
        let _ = write(ctx, &Store { fans: why, ..s });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};

    #[test]
    fn undoing_through_the_history_or_eco_turns_the_mode_off() {
        let ctx = Ctx::new(Paths::at(temp_dir("ai-mode")));
        assert_eq!(status(&ctx, ()).unwrap().mode, Mode::Off);
        // Closing programs leaves nothing in the history, and the mode is on.
        let s =
            Store { mode: Mode::Dedicated, closed: vec![r"C:\App\x.exe".into()], reopen: true, ..Default::default() };
        write(&ctx, &s).unwrap();
        let now = status(&ctx, ()).unwrap();
        assert_eq!((now.mode, now.closed), (Mode::Dedicated, vec!["x.exe".to_string()]));
        write(&ctx, &Store { entries: vec![4], reopen: false, ..s }).unwrap();
        assert_eq!(status(&ctx, ()).unwrap().mode, Mode::Off);
        // Someone turned Eco Mode off on its own screen.
        write(&ctx, &Store { mode: Mode::Quiet, ..Default::default() }).unwrap();
        assert!(!is_quiet(&ctx));
    }

    #[test]
    fn a_mode_is_on_while_something_of_it_is_left() {
        // The power plan was undone in "Restore".
        let ctx = Ctx::new(Paths::at(temp_dir("ai-mode-left")));
        let s = Store { mode: Mode::Dedicated, entries: vec![4], ..Default::default() };
        let of = |s: Store| {
            write(&ctx, &s).unwrap();
            status(&ctx, ()).unwrap().mode
        };
        assert_eq!(of(s.clone()), Mode::Off);
        assert_eq!(of(Store { curve: Some(2), ..s.clone() }), Mode::Dedicated, "the fans still follow its curve");
        let closed = Store { closed: vec![r"C:\App\x.exe".into()], reopen: true, ..s };
        assert_eq!(of(closed), Mode::Dedicated, "the closed programs still wait for the end of it");
    }

    #[test]
    fn says_when_the_curve_did_not_come_back_with_the_app() {
        let ctx = Ctx::with_rights(Paths::at(temp_dir("ai-mode-fans")), false);
        write(&ctx, &Store { mode: Mode::Dedicated, curve: Some(2), ..Default::default() }).unwrap();
        // Opened without Administrator, which the fans need.
        start(&ctx);
        start(&ctx);
        let notes = status(&ctx, ()).unwrap().notes;
        assert_eq!(notes.len(), 1, "{notes:?}");
        // In another opening it works again, and the warning leaves.
        note_fans(&ctx, None);
        assert!(status(&ctx, ()).unwrap().notes.is_empty());
    }

    #[test]
    fn turning_off_what_is_off_changes_nothing() {
        let ctx = Ctx::new(Paths::at(temp_dir("ai-mode-off")));
        assert_eq!(set(&ctx, Args::default()).unwrap().mode, Mode::Off);
        assert!(ctx.rollback.list().is_empty());
    }
}
