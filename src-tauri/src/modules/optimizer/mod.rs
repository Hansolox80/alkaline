//! Windows optimizations, all of them reversible, and the tools that go along with them.
//!
//! The settings themselves live in `core::sys::tweaks`, because other screens also read and change them.

pub mod drives;
pub mod memory;
pub mod network;
mod profiles;
pub mod programs;
pub mod services;

use crate::core::rollback::{Change, Entry, Line, Rollback};
use crate::core::sys::timer::{self, Timer};
use crate::core::sys::tweaks::{self, Choice, Group, Level, Starts, Tweak};
use crate::core::{Ctx, Res};
use crate::i18n::{Key, Text};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const MODULE: &str = "optimizer";

#[derive(Debug, Serialize)]
pub struct Named {
    id: Choice,
    name: Key,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    id: Tweak,
    group: Group,
    level: Level,
    title: Key,
    detail: Key,
    /// When it helps and what it costs.
    more: Key,
    /// Names of what it changes in Windows.
    writes: Vec<Text>,
    /// The first one is how Windows comes.
    choices: Vec<Named>,
    /// `None`: something else is in use, or this PC doesn't have the setting. `note` says which.
    value: Option<Choice>,
    note: Option<Text>,
    /// There is nothing to choose on this PC, and `note` says why.
    fixed: bool,
    needs_admin: bool,
    starts: Starts,
    /// Already chosen, waiting for Windows to restart.
    pending: bool,
    /// When alkaline changed it, while that can still be undone.
    changed: Option<u64>,
}

#[derive(Serialize)]
pub struct Status {
    tweaks: Vec<Row>,
    profiles: Vec<profiles::Profile>,
    /// How many changes "Restore all" would undo.
    changes: usize,
}

fn row(t: Tweak, rb: &Rollback) -> Row {
    let s = t.state(rb);
    let (value, note, fixed, pending, changed) = match s {
        Ok(s) => (s.reading.choice, s.reading.note, s.reading.fixed, s.pending, s.changed),
        Err(e) => (None, Some(e.message), true, false, None),
    };
    Row {
        id: t,
        group: t.group(),
        level: t.level(),
        title: t.title(),
        detail: t.detail(),
        more: t.more(),
        writes: t.writes(),
        choices: t.choices().iter().map(|c| Named { id: *c, name: c.name() }).collect(),
        value,
        note,
        fixed,
        needs_admin: t.needs_admin(),
        starts: t.starts(),
        pending,
        changed,
    }
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let rb = &ctx.rollback;
    let tweaks: Vec<Row> = tweaks::ALL.into_iter().map(|t| row(t, rb)).collect();
    let profiles = profiles::all(|t| tweaks.iter().find(|r| r.id == t).map(|r| (r.value, r.fixed)));
    let mut groups: Vec<u64> = rb.list().iter().filter(|e| e.is_active() && ours(e)).map(Entry::group).collect();
    groups.dedup();
    Ok(Status { tweaks, profiles, changes: groups.len() })
}

/// The changes of this screen, and the same optimizations when it was the audit or the New PC assistant that applied them.
fn ours(e: &Entry) -> bool {
    e.module == MODULE || tweaks::ALL.iter().any(|t| t.wrote(e))
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    id: Tweak,
    value: Choice,
}

#[derive(Deserialize)]
pub struct Items {
    items: Vec<Item>,
}

impl Items {
    /// The power plan goes first: the settings of the CPU are written to the plan in use.
    fn in_order(mut self) -> Vec<Item> {
        self.items.sort_by_key(|i| i.id != Tweak::PowerPlan);
        self.items
    }
}

/// What would happen to one optimization.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Planned {
    id: Tweak,
    value: Choice,
    title: Key,
    /// Name of the choice.
    name: Key,
    /// Empty when it's already like this, or when `reason` says why it can't be.
    lines: Vec<Line>,
    reason: Option<Text>,
    needs_admin: bool,
    starts: Starts,
}

/// Everything that `set` would change, without changing it.
pub fn preview(ctx: &Arc<Ctx>, a: Items) -> Res<Vec<Planned>> {
    let items = a.in_order();
    let plan = tweaks::plan_after(&items.iter().map(|i| (i.id, i.value)).collect::<Vec<_>>());
    Ok(items
        .into_iter()
        .map(|i| {
            let (lines, reason) = match i.id.preview(&ctx.rollback, i.value, &plan) {
                Ok(l) => (l, None),
                Err(e) => (vec![], Some(e.message)),
            };
            Planned {
                id: i.id,
                value: i.value,
                title: i.id.title(),
                name: i.value.name(),
                lines,
                reason,
                needs_admin: i.id.needs_admin(),
                starts: i.id.starts(),
            }
        })
        .collect())
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    /// Optimizations that changed now.
    changed: usize,
    needs_reboot: bool,
    failed: Vec<Failure>,
}

#[derive(Debug, Serialize)]
pub struct Failure {
    title: Text,
    message: Text,
}

/// Changes one or several optimizations. One that fails doesn't stop the others.
pub fn set(ctx: &Arc<Ctx>, a: Items) -> Res<Applied> {
    let mut out = Applied::default();
    for i in a.in_order() {
        let allowed = match i.id.needs_admin() {
            true => ctx.require_admin(i.id.title()),
            false => Ok(()),
        };
        match allowed.and_then(|_| i.id.choose(&ctx.rollback, MODULE, i.value)) {
            Ok(0) => {}
            Ok(_) => {
                out.changed += 1;
                out.needs_reboot |= i.id.needs_reboot();
            }
            Err(e) => out.failed.push(Failure { title: i.id.title().into(), message: e.message }),
        }
    }
    Ok(out)
}

#[derive(Deserialize)]
pub struct UndoArgs {
    tweak: Tweak,
}

/// Returns an optimization to what it was before alkaline.
pub fn undo(ctx: &Arc<Ctx>, a: UndoArgs) -> Res<usize> {
    if a.tweak.needs_admin() {
        ctx.require_admin(a.tweak.title())?;
    }
    a.tweak.undo(&ctx.rollback)
}

#[derive(Debug, Serialize)]
pub struct Undone {
    count: usize,
    errors: Vec<Text>,
}

/// Undoes everything that this screen changed. The fans, the limits and the modes of other screens stay.
pub fn undo_all(ctx: &Arc<Ctx>, _: ()) -> Res<Undone> {
    let (count, errors) = ctx.rollback.revert_where(ours);
    Ok(Undone { count, errors })
}

/// A change of a tool that can still be undone, with its number in the history.
#[derive(Debug, Serialize)]
pub struct Changed {
    id: u64,
    ts: u64,
}

fn changed(ctx: &Ctx, is: impl Fn(&Change) -> bool) -> Option<Changed> {
    let ours = ctx.rollback.active_of(MODULE);
    ours.iter().rfind(|e| is(&e.change)).map(|e| Changed { id: e.id, ts: e.ts })
}

/// Writes a new value over the original one: choosing twice leaves a single change, and choosing what was there before
/// alkaline leaves none.
fn replace(ctx: &Arc<Ctx>, title: Text, change: impl Fn() -> Res<Change>) -> Res<()> {
    if let Some(first) = ctx.rollback.find_active(&change()?.target()) {
        ctx.rollback.revert(first.id)?;
    }
    ctx.rollback.apply(MODULE, title, change()?).map(|_| ())
}

/// How often Windows checks the clock. Only information: since Windows 10 2004, each program only changes its own timer.
pub fn timer(_: &Arc<Ctx>, _: ()) -> Res<Option<Timer>> {
    Ok(timer::read())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::pretend;
    use crate::core::sys::power::{copy_of, BALANCED, HIGH_PERFORMANCE};
    use serde_json::{json, Value};

    /// The changes of the tests never leave the memory of the test, so whether it has Administrator doesn't matter.
    fn admin(tag: &str) -> Arc<Ctx> {
        Ctx::with_rights(Paths::at(temp_dir(tag)), true)
    }

    fn items(all: &[(Tweak, Choice)]) -> Items {
        Items { items: all.iter().map(|(id, value)| Item { id: *id, value: *value }).collect() }
    }

    fn value(ctx: &Arc<Ctx>, t: Tweak) -> Option<Choice> {
        status(ctx, ()).unwrap().tweaks.into_iter().find(|r| r.id == t).unwrap().value
    }

    #[test]
    fn the_screen_gets_every_optimization_with_its_state() {
        let _windows = tweaks::factory_windows();
        let ctx = admin("opt-status");
        let s = status(&ctx, ()).unwrap();
        assert_eq!(s.tweaks.iter().map(|r| r.id).collect::<Vec<_>>(), tweaks::ALL);
        assert_eq!((s.changes, s.profiles.len()), (0, 4));
        let r: Value = serde_json::to_value(&s.tweaks[6]).unwrap();
        assert_eq!(r["id"], "foreground");
        assert_eq!(
            (&r["group"], &r["level"], &r["starts"]),
            (&json!("graphics"), &json!("advanced"), &json!("restart"))
        );
        assert_eq!(r["writes"], json!(["Win32PrioritySeparation"]));
        assert_eq!(r["choices"].as_array().unwrap().len(), 3);
        assert_eq!((&r["value"], &r["fixed"], &r["needsAdmin"]), (&json!("default"), &json!(false), &json!(true)));
        // What this PC doesn't have shows up with the reason.
        pretend::put("tweaks:networks", &Vec::<(String, String)>::new());
        let nagle = status(&ctx, ()).unwrap().tweaks.into_iter().find(|r| r.id == Tweak::Nagle).unwrap();
        assert!(nagle.fixed && nagle.value.is_none() && nagle.note.is_some());
    }

    #[test]
    fn what_was_promised_is_what_happens() {
        let _windows = tweaks::factory_windows();
        let ctx = admin("opt-preview");
        // The settings of a plan come before the plan, which this Windows hides: it only exists after it is turned on.
        let all = [
            (Tweak::UsbSuspend, Choice::On),
            (Tweak::PcieSavings, Choice::On),
            (Tweak::CoreParking, Choice::On),
            (Tweak::Turbo, Choice::Efficient),
            (Tweak::PowerPlan, Choice::High),
            (Tweak::GameMode, Choice::On),
            (Tweak::Mpo, Choice::Stable),
            (Tweak::Nagle, Choice::Short),
        ];
        let plan = preview(&ctx, items(&all)).unwrap();
        assert_eq!(plan[0].id, Tweak::PowerPlan, "first, because the others write to the plan in use");
        let of = |t| plan.iter().find(|p| p.id == t).unwrap();
        assert!(of(Tweak::GameMode).lines.is_empty() && of(Tweak::GameMode).reason.is_none(), "already like this");
        assert!(of(Tweak::Nagle).reason.is_some(), "it doesn't have that choice");
        assert_eq!(plan.iter().filter(|p| p.lines.is_empty()).count(), 2, "only those two: {plan:?}");
        assert_eq!(value(&ctx, Tweak::PowerPlan), Some(Choice::Balanced), "looking changes nothing");
        let r = set(&ctx, items(&all)).unwrap();
        assert_eq!((r.changed, r.needs_reboot, r.failed.len()), (6, true, 1));
        let mut done: Vec<Line> = vec![];
        for g in ctx.rollback.compared().into_iter().rev() {
            done.extend(g.lines.into_iter().map(|l| l.line));
        }
        assert_eq!(done, plan.into_iter().flat_map(|p| p.lines).collect::<Vec<_>>());
        // The other settings went to the plan that was turned on along with them.
        let high = copy_of(HIGH_PERFORMANCE).unwrap();
        assert!(ctx.rollback.list().iter().any(|e| e.change.target().to_string().contains(&high)));
        assert_eq!(status(&ctx, ()).unwrap().changes, 6);
        let back = undo_all(&ctx, ()).unwrap();
        assert_eq!((back.count, back.errors.len()), (6, 0));
        assert_eq!(value(&ctx, Tweak::PowerPlan), Some(Choice::Balanced));
        assert_eq!(crate::core::sys::power::active().unwrap(), BALANCED);
    }

    #[test]
    fn restoring_all_also_undoes_what_the_audit_applied_and_nothing_else() {
        let _windows = tweaks::factory_windows();
        let ctx = admin("opt-all");
        Tweak::GamesPriority.set(&ctx.rollback, "overview", true).unwrap();
        Tweak::AudioDucking.set(&ctx.rollback, "assistant", true).unwrap();
        let eco = crate::core::rollback::Change::mouse([0, 0, 0]).unwrap();
        ctx.rollback.apply("eco", Text::plain("Eco"), eco).unwrap();
        assert_eq!(status(&ctx, ()).unwrap().changes, 2);
        assert_eq!(undo_all(&ctx, ()).unwrap().count, 2);
        assert_eq!(ctx.rollback.active_count(None), 1);
        assert_eq!(undo_all(&ctx, ()).unwrap().count, 0);
        ctx.rollback.revert_all(None);
    }

    #[test]
    fn without_administrator_the_others_still_go_in() {
        let _windows = tweaks::factory_windows();
        let ctx = Ctx::with_rights(Paths::at(temp_dir("opt-user")), false);
        let both = items(&[(Tweak::Mpo, Choice::Off), (Tweak::DisableMouseAccel, Choice::On)]);
        let r = set(&ctx, both).unwrap();
        assert_eq!((r.changed, r.needs_reboot), (1, false));
        assert_eq!(r.failed[0].title, Text::from(Key::tweak_mpo));
        assert!(undo(&ctx, UndoArgs { tweak: Tweak::Mpo }).is_err());
        assert_eq!(undo(&ctx, UndoArgs { tweak: Tweak::DisableMouseAccel }).unwrap(), 1);
    }

    #[test]
    fn each_profile_goes_in_whole_and_comes_out() {
        let _windows = tweaks::factory_windows();
        let ctx = admin("opt-profiles");
        let one = |id: &str| status(&ctx, ()).unwrap().profiles.into_iter().find(|p| p.id == id).unwrap();
        for id in ["competitive", "daily", "cool", "private"] {
            let p = one(id);
            // HAGS depends on the graphics driver, which the tests don't have.
            assert!(p.left > 0 && p.left <= p.items.len(), "{id}");
            for i in &p.items {
                assert!(i.id.choices().contains(&i.value), "{id}: {i:?}");
            }
            let r = set(&ctx, Items { items: p.items }).unwrap();
            assert!(r.failed.iter().all(|f| f.title.is(Key::tweak_hags)), "{id}: {r:?}");
            assert_eq!((r.changed, one(id).left), (p.left, 0), "{id}");
            assert_eq!(undo_all(&ctx, ()).unwrap().count, p.left, "{id}");
        }
    }
}
