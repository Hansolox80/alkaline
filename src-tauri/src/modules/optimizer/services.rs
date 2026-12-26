//! Optional Windows services: a short list of the ones that a PC lives well without, each with what stops working.
//!
//! What Windows needs to start, to update itself and to stay protected never shows up here.

use super::{replace, Changed};
use crate::core::rollback::Change;
use crate::core::sys::printers;
use crate::core::sys::services::{self, Start};
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Arg, Key, Text};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const SPOOLER: &str = "Spooler";

/// (name, what it does and what stops without it). Microsoft lists each of them as safe to disable on a PC that doesn't use
/// it, except for SysMain, which it recommends keeping: the text says when it makes sense.
const KNOWN: [(&str, Key); 16] = [
    ("DiagTrack", Key::service_diagtrack),
    ("SysMain", Key::service_sysmain),
    ("WSearch", Key::service_wsearch),
    (SPOOLER, Key::service_spooler),
    ("lfsvc", Key::service_location),
    ("MapsBroker", Key::service_maps),
    ("WMPNetworkSvc", Key::service_media),
    ("TrkWks", Key::service_links),
    ("Fax", Key::service_fax),
    ("wisvc", Key::service_insider),
    ("RetailDemo", Key::service_retail),
    ("WalletService", Key::service_wallet),
    ("XblAuthManager", Key::service_xbox_sign_in),
    ("XblGameSave", Key::service_xbox_saves),
    ("XboxNetApiSvc", Key::service_xbox_network),
    ("XboxGipSvc", Key::service_xbox_accessories),
];

#[derive(Debug, Serialize)]
pub struct Row {
    name: &'static str,
    /// In the language of Windows.
    label: String,
    about: Key,
    start: Start,
    running: bool,
    changed: Option<Changed>,
    /// Why it shouldn't be disabled on this PC.
    keep: Option<Text>,
}

#[derive(Debug, Serialize)]
pub struct Named {
    id: Start,
    name: Key,
}

#[derive(Debug, Serialize)]
pub struct Status {
    services: Vec<Row>,
    choices: Vec<Named>,
}

/// Only the ones that this Windows has.
pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let row = |(name, about): &(&'static str, Key)| {
        let now = services::state(name).ok()??;
        Some(Row {
            name,
            label: services::label(name),
            about: *about,
            start: now.start,
            running: now.running,
            changed: super::changed(ctx, |c| matches!(c, Change::Service { name: n, .. } if n == name)),
            keep: keep(name),
        })
    };
    let choices = [Start::Automatic, Start::Delayed, Start::Manual, Start::Disabled];
    Ok(Status {
        services: KNOWN.iter().filter_map(row).collect(),
        choices: choices.map(|id| Named { id, name: id.name() }).into(),
    })
}

/// Without the spooler nothing prints.
fn keep(name: &str) -> Option<Text> {
    let paper = if name == SPOOLER { printers::real() } else { vec![] };
    let names = paper.iter().map(Text::plain).collect();
    (!paper.is_empty()).then(|| msg::service_has_printer(Arg::List(names)))
}

#[derive(Deserialize)]
pub struct SetArgs {
    name: String,
    start: Start,
}

pub fn set(ctx: &Arc<Ctx>, a: SetArgs) -> Res<()> {
    let name = KNOWN.iter().map(|(n, _)| *n).find(|n| *n == a.name);
    let name = name.ok_or_else(|| ApiError::invalid(msg::service_missing(&a.name)))?;
    ctx.require_admin(msg::rollback_service(services::label(name)))?;
    if let Some(why) = keep(name).filter(|_| a.start == Start::Disabled) {
        return Err(ApiError::unsupported(why));
    }
    let title = msg::service_title(services::label(name), a.start.name());
    replace(ctx, title, || Change::service(name, a.start))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::pretend;
    use crate::core::sys::services::State;
    use crate::core::sys::tweaks::TEST;
    use std::collections::HashSet;

    fn put(name: &str, start: Start, running: bool) {
        pretend::put(&format!("service:{name}"), &Some(State { start, running }));
    }
    fn now(name: &str) -> State {
        services::state(name).unwrap().unwrap()
    }

    #[test]
    fn nothing_that_windows_needs_is_in_the_list() {
        // Security, updates, sound, network, sign-in and the start of Windows itself.
        const NEVER: [&str; 24] = [
            "WinDefend",
            "WdNisSvc",
            "SecurityHealthService",
            "wscsvc",
            "mpssvc",
            "BFE",
            "wuauserv",
            "UsoSvc",
            "BITS",
            "WaaSMedicSvc",
            "CryptSvc",
            "TrustedInstaller",
            "RpcSs",
            "RpcEptMapper",
            "DcomLaunch",
            "LSM",
            "SamSs",
            "EventLog",
            "Audiosrv",
            "Dhcp",
            "Dnscache",
            "ProfSvc",
            "PlugPlay",
            "Schedule",
        ];
        assert!(KNOWN.iter().all(|(n, _)| !NEVER.iter().any(|x| x.eq_ignore_ascii_case(n))));
        assert_eq!(KNOWN.iter().map(|(n, _)| n).collect::<HashSet<_>>().len(), KNOWN.len());
        assert_eq!(KNOWN.iter().map(|(_, k)| k).collect::<HashSet<_>>().len(), KNOWN.len(), "each has its own text");
    }

    #[test]
    fn changing_a_service_keeps_the_first_state_and_gives_it_back() {
        let _one = TEST.lock();
        let ctx = Ctx::with_rights(Paths::at(temp_dir("services")), true);
        put("MapsBroker", Start::Delayed, true);
        let to = |start| set(&ctx, SetArgs { name: "MapsBroker".into(), start }).unwrap();
        to(Start::Manual);
        to(Start::Disabled);
        assert_eq!(now("MapsBroker"), State { start: Start::Disabled, running: false });
        let row = |ctx| status(ctx, ()).unwrap().services.into_iter().find(|s| s.name == "MapsBroker").unwrap();
        assert_eq!(ctx.rollback.active_count(None), 1, "one line, not one for each step");
        ctx.rollback.revert_group(row(&ctx).changed.unwrap().id).unwrap();
        assert_eq!(now("MapsBroker"), State { start: Start::Delayed, running: true });
        to(Start::Disabled);
        // Choosing what it was before undoes the change.
        to(Start::Delayed);
        assert_eq!(now("MapsBroker"), State { start: Start::Delayed, running: true });
        assert!(row(&ctx).changed.is_none() && ctx.rollback.active_count(None) == 0);
        // A program that brought the service may have been removed in the meantime.
        to(Start::Disabled);
        pretend::put("service:MapsBroker", &None::<State>);
        assert_eq!(ctx.rollback.revert_all(None), (1, vec![]));
        pretend::forget("service:");
    }

    #[test]
    fn the_spooler_stays_while_there_is_a_printer() {
        let _one = TEST.lock();
        let ctx = Ctx::with_rights(Paths::at(temp_dir("spooler")), true);
        put(SPOOLER, Start::Automatic, true);
        let off = || set(&ctx, SetArgs { name: SPOOLER.into(), start: Start::Disabled });
        printers::pretend(&[("epson l3250", "WSD-1a2b")]);
        let e = off().unwrap_err();
        assert!(e.code == "unsupported" && e.message.to_string().contains("epson l3250"), "{e:?}");
        assert_eq!(now(SPOOLER).start, Start::Automatic);
        printers::pretend(&[("microsoft print to pdf", "PORTPROMPT:")]);
        off().unwrap();
        assert_eq!(now(SPOOLER).start, Start::Disabled);
        printers::pretend(&[]);
        ctx.rollback.revert_all(None);
        pretend::forget("service:");
    }

    #[test]
    fn only_the_ones_in_the_list_can_be_changed() {
        let _one = TEST.lock();
        let ctx = Ctx::with_rights(Paths::at(temp_dir("services-other")), true);
        put("WinDefend", Start::Automatic, true);
        let e = set(&ctx, SetArgs { name: "WinDefend".into(), start: Start::Disabled }).unwrap_err();
        assert_eq!((e.code, now("WinDefend").start), ("invalid", Start::Automatic));
        let user = Ctx::with_rights(Paths::at(temp_dir("services-user")), false);
        put("MapsBroker", Start::Manual, false);
        let e = set(&user, SetArgs { name: "MapsBroker".into(), start: Start::Disabled }).unwrap_err();
        assert_eq!(e.code, "requires_admin");
        pretend::forget("service:");
    }
}
