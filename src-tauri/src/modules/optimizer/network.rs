//! Tools for the network: which servers look up the names (DNS), and the power saving of the cards.

use super::{changed, replace, Changed, MODULE};
use crate::core::ip::{self, Adapter};
use crate::core::rollback::Change;
use crate::core::sys::dns::{self, Servers};
use crate::core::sys::nic::{self, Saving};
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Key, Text};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

/* ───────────── DNS ───────────── */

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    /// The servers that the router gives.
    Automatic,
    Cloudflare,
    Google,
    Quad9,
    /// Servers that the person chose somewhere else.
    Other,
}

struct Preset {
    id: Choice,
    name: &'static str,
    about: Key,
    v4: [&'static str; 2],
    v6: [&'static str; 2],
}

/// Addresses that each company publishes.
const PRESETS: [Preset; 3] = [
    Preset {
        id: Choice::Cloudflare,
        name: "Cloudflare",
        about: Key::dns_cloudflare,
        v4: ["1.1.1.1", "1.0.0.1"],
        v6: ["2606:4700:4700::1111", "2606:4700:4700::1001"],
    },
    Preset {
        id: Choice::Google,
        name: "Google",
        about: Key::dns_google,
        v4: ["8.8.8.8", "8.8.4.4"],
        v6: ["2001:4860:4860::8888", "2001:4860:4860::8844"],
    },
    Preset {
        id: Choice::Quad9,
        name: "Quad9",
        about: Key::dns_quad9,
        v4: ["9.9.9.9", "149.112.112.112"],
        v6: ["2620:fe::fe", "2620:fe::9"],
    },
];

impl Preset {
    fn servers(&self, v6: bool) -> Servers {
        let all = |l: [&str; 2]| l.map(String::from).to_vec();
        Servers { v4: all(self.v4), v6: if v6 { all(self.v6) } else { vec![] } }
    }
}

fn choice_of(s: &Servers) -> Choice {
    if s.is_automatic() {
        return Choice::Automatic;
    }
    PRESETS.iter().find(|p| s.v4.first().is_some_and(|a| p.v4.contains(&a.as_str()))).map_or(Choice::Other, |p| p.id)
}

#[derive(Debug, Serialize)]
pub struct Option_ {
    id: Choice,
    name: Text,
    about: Key,
    servers: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct DnsStatus {
    /// Name of the connection that reaches the internet. `None` without a network.
    connection: Option<String>,
    choice: Choice,
    /// Servers in use now, in order.
    servers: Vec<IpAddr>,
    options: Vec<Option_>,
    /// Why it can't be changed here.
    reason: Option<Text>,
    changed: Option<Changed>,
}

/// The connection in use, and why it can't be changed, if it can't.
fn connection() -> (Option<Adapter>, Option<Text>) {
    let a = ip::default_adapter();
    let reason = match &a {
        None => Some(msg::net_offline()),
        // A VPN brings its own servers, so that nothing leaks outside of it.
        Some(a) if !matches!(a.kind, "wifi" | "ethernet" | "mobile") => Some(msg::dns_vpn(&a.name)),
        Some(_) => None,
    };
    (a, reason)
}

pub fn dns_status(ctx: &Arc<Ctx>, _: ()) -> Res<DnsStatus> {
    let (adapter, reason) = connection();
    let guid = adapter.as_ref().map(|a| a.guid.as_str()).unwrap_or_default();
    let automatic = Option_ {
        id: Choice::Automatic,
        name: Key::dns_automatic.into(),
        about: Key::dns_automatic_about,
        servers: vec![],
    };
    let presets =
        PRESETS.iter().map(|p| Option_ { id: p.id, name: Text::plain(p.name), about: p.about, servers: p.v4.to_vec() });
    Ok(DnsStatus {
        choice: choice_of(&dns::chosen(guid)),
        servers: ip::names_of(guid).servers,
        options: std::iter::once(automatic).chain(presets).collect(),
        changed: changed(ctx, |c| matches!(c, Change::Dns { adapter, .. } if adapter == guid)),
        connection: adapter.map(|a| a.name),
        reason,
    })
}

#[derive(Deserialize)]
pub struct DnsArgs {
    choice: Choice,
}

pub fn set_dns(ctx: &Arc<Ctx>, a: DnsArgs) -> Res<()> {
    let (adapter, reason) = connection();
    if let Some(why) = reason {
        return Err(ApiError::unsupported(why));
    }
    ctx.require_admin(msg::dns_title())?;
    let adapter = adapter.ok_or_else(|| ApiError::unsupported(msg::net_offline()))?;
    let v6 = ip::names_of(&adapter.guid).v6;
    choose(ctx, &adapter.guid, &adapter.name, a.choice, v6)
}

fn choose(ctx: &Arc<Ctx>, guid: &str, name: &str, to: Choice, v6: bool) -> Res<()> {
    let (servers, label) = match PRESETS.iter().find(|p| p.id == to) {
        Some(p) => (p.servers(v6), Text::plain(p.name)),
        None if to == Choice::Automatic => (Servers::default(), Key::dns_automatic.into()),
        None => return Err(ApiError::invalid(msg::tweak_no_choice())),
    };
    let title = msg::dns_chosen(name, label);
    replace(ctx, title, || Ok(Change::dns(guid, name, servers.clone())))
}

/// Windows forgets the names that it already looked up.
pub fn flush_dns(_: &Arc<Ctx>, _: ()) -> Res<()> {
    dns::flush()
}

#[derive(Debug, Serialize)]
pub struct Timing {
    /// The server that is in use now, or the first one of an option.
    id: Option<Choice>,
    server: IpAddr,
    /// Median of the answers, in ms. `None` when it didn't answer.
    ms: Option<f64>,
    /// Questions without an answer, out of `asked`.
    lost: usize,
    asked: usize,
}

/// Names that any server knows by heart: what this times is the way there and back, not the search.
const ASK: [&str; 3] = ["www.microsoft.com", "www.google.com", "www.wikipedia.org"];
const ROUNDS: usize = 4;

/// Asks each server for a few names, all of them at the same time. It's the only thing here that uses the network, and only
/// when the person asks.
pub fn test_dns(_: &Arc<Ctx>, _: ()) -> Res<Vec<Timing>> {
    let (adapter, _) = connection();
    let adapter = adapter.ok_or_else(|| ApiError::unsupported(msg::net_offline()))?;
    let mut all: Vec<(Option<Choice>, IpAddr)> = vec![];
    // The one in use comes first, even when it's one of the options.
    all.extend(ip::names_of(&adapter.guid).servers.first().map(|ip| (None, *ip)));
    all.extend(PRESETS.iter().filter_map(|p| Some((Some(p.id), p.v4[0].parse().ok()?))));
    Ok(time_all(&all, 53))
}

fn time_all(all: &[(Option<Choice>, IpAddr)], port: u16) -> Vec<Timing> {
    std::thread::scope(|s| {
        let each: Vec<_> = all.iter().map(|(id, ip)| s.spawn(move || time(*id, SocketAddr::new(*ip, port)))).collect();
        each.into_iter().filter_map(|t| t.join().ok()).collect()
    })
}

fn time(id: Option<Choice>, server: SocketAddr) -> Timing {
    let (mut got, mut lost) = (vec![], 0);
    for name in ASK.iter().cycle().take(ASK.len() * ROUNDS) {
        match ip::dns_time(server, name, Duration::from_millis(1000)) {
            Some(ms) => got.push(ms),
            None => lost += 1,
        }
        // Blocked by the network, or down.
        if lost >= 2 && got.is_empty() {
            break;
        }
    }
    got.sort_by(f64::total_cmp);
    Timing { id, server: server.ip(), ms: got.get(got.len() / 2).copied(), lost, asked: got.len() + lost }
}

/* ───────────── Power saving of the cards ───────────── */

#[derive(Debug, Serialize)]
pub struct Card {
    #[serde(flatten)]
    card: nic::Card,
    savings: Vec<Saving>,
}

/// Only the cards that have something to turn off.
pub fn cards(_: &Arc<Ctx>, _: ()) -> Res<Vec<Card>> {
    let all = nic::cards().into_iter().map(|card| Card { savings: nic::savings(&card.id), card });
    Ok(all.filter(|c| !c.savings.is_empty()).collect())
}

#[derive(Deserialize)]
pub struct CardArgs {
    card: String,
    /// Which options.
    options: Vec<String>,
    saving: bool,
}

/// Takes effect when Windows restarts: turning the card off and on would cut the connection of whoever is using it.
pub fn set_card(ctx: &Arc<Ctx>, a: CardArgs) -> Res<()> {
    let card = nic::cards().into_iter().find(|c| c.id == a.card);
    let card = card.ok_or_else(|| ApiError::invalid(msg::nic_gone()))?;
    ctx.require_admin(msg::nic_title(&card.name))?;
    let now = nic::savings(&card.id);
    let mut new = vec![];
    for option in now.iter().filter(|s| s.on != a.saving && a.options.iter().any(|o| o == s.id)) {
        // What alkaline turned off comes back exactly as it was.
        let was = |e: &&crate::core::rollback::Entry| matches!(&e.change, Change::Adapter { adapter, option: o, .. } if *adapter == card.id && o == option.id);
        if let Some(e) = ctx.rollback.active_of(MODULE).iter().rfind(was) {
            ctx.rollback.revert(e.id)?;
        }
        if nic::savings(&card.id).iter().any(|s| s.id == option.id && s.on != a.saving) {
            new.push(Change::adapter(&card.id, &card.name, option.id, a.saving)?);
        }
    }
    let title = if a.saving { msg::nic_title(&card.name) } else { msg::nic_title_off(&card.name) };
    ctx.rollback.apply_many(MODULE, title, new, true)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::sys::nic::example::{plug, unplug, WIFI, WIRED};
    use crate::core::sys::tweaks::TEST;
    use std::net::UdpSocket;

    fn admin(tag: &str) -> Arc<Ctx> {
        Ctx::with_rights(Paths::at(temp_dir(tag)), true)
    }

    #[test]
    fn recognizes_the_servers_of_each_option() {
        for p in &PRESETS {
            assert!(p.v4.iter().chain(&p.v6).all(|a| a.parse::<IpAddr>().is_ok()), "{}", p.name);
            assert_eq!(choice_of(&p.servers(true)), p.id);
            assert_eq!(choice_of(&p.servers(false)), p.id);
        }
        assert_eq!(choice_of(&Servers::default()), Choice::Automatic);
        let own = Servers { v4: vec!["192.168.0.2".into()], v6: vec![] };
        assert_eq!(choice_of(&own), Choice::Other);
        assert_eq!(choice_of(&Servers { v4: vec![], v6: vec!["::1".into()] }), Choice::Other);
    }

    #[test]
    fn changing_the_servers_twice_still_goes_back_to_the_first_ones() {
        let _one = TEST.lock();
        let ctx = admin("dns");
        let guid = "{00000000-0000-0000-0000-00000000d1d1}";
        let own = Servers { v4: vec!["192.168.0.2".into()], v6: vec![] };
        dns::set(guid, &own).unwrap();
        choose(&ctx, guid, "Wi-Fi", Choice::Cloudflare, false).unwrap();
        choose(&ctx, guid, "Wi-Fi", Choice::Quad9, true).unwrap();
        assert_eq!(dns::chosen(guid), PRESETS[2].servers(true));
        assert_eq!(ctx.rollback.active_count(None), 1);
        ctx.rollback.revert_all(None);
        assert_eq!(dns::chosen(guid), own);
        choose(&ctx, guid, "Wi-Fi", Choice::Automatic, false).unwrap();
        assert!(dns::chosen(guid).is_automatic());
        assert!(choose(&ctx, guid, "Wi-Fi", Choice::Other, false).is_err());
        ctx.rollback.revert_all(None);
        assert_eq!(dns::chosen(guid), own);
        dns::set(guid, &Servers::default()).unwrap();
    }

    #[test]
    fn times_each_server_and_gives_up_on_the_one_that_does_not_answer() {
        let s = UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = s.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let mut buf = [0u8; 512];
            // The third question gets lost.
            for i in 0.. {
                let Ok((n, from)) = s.recv_from(&mut buf) else { return };
                (buf[2], buf[3]) = (0x81, 0x80);
                if i != 2 {
                    let _ = s.send_to(&buf[..n], from);
                }
            }
        });
        let here: IpAddr = "127.0.0.1".parse().unwrap();
        let r = time_all(&[(Some(Choice::Google), here)], port);
        assert_eq!((r[0].id, r[0].server, r[0].lost, r[0].asked), (Some(Choice::Google), here, 1, 12));
        assert!(r[0].ms.is_some_and(|ms| ms < 1000.0));
        // Nobody listens on this address.
        let r = time(None, "127.0.0.1:9".parse().unwrap());
        assert_eq!((r.ms, r.lost, r.asked), (None, 2, 2));
    }

    #[test]
    fn turns_the_savings_of_a_card_off_and_gives_them_back() {
        let _one = TEST.lock();
        plug();
        let ctx = admin("nic");
        let on =
            |id: &str| -> Vec<&'static str> { nic::savings(id).into_iter().filter(|s| s.on).map(|s| s.id).collect() };
        let all = |card: &str, options: &[&str], saving| CardArgs {
            card: card.into(),
            options: options.iter().map(|o| (*o).into()).collect(),
            saving,
        };
        assert_eq!(cards(&ctx, ()).unwrap().len(), 2);
        let first = on(WIRED);
        set_card(&ctx, all(WIRED, &["PnPCapabilities", "*EEE", "EnableGreenEthernet"], false)).unwrap();
        assert_eq!(on(WIRED), ["*PMARPOffload"]);
        assert_eq!(on(WIFI).len(), 2, "the other card stays as it is");
        assert!(ctx.rollback.active_count(None) == 1 && ctx.rollback.compared()[0].needs_reboot);
        // One of them back, and then the others.
        set_card(&ctx, all(WIRED, &["EnableGreenEthernet"], true)).unwrap();
        assert!(on(WIRED).contains(&"EnableGreenEthernet") && !on(WIRED).contains(&"PnPCapabilities"));
        ctx.rollback.revert_all(None);
        assert_eq!(on(WIRED), first);
        // Off since before alkaline: turning it on is a change of its own.
        set_card(&ctx, all(WIRED, &["*EEE"], true)).unwrap();
        assert!(on(WIRED).contains(&"*EEE") && ctx.rollback.active_count(None) == 1);
        ctx.rollback.revert_all(None);
        assert_eq!(on(WIRED), first);
        assert_eq!(set_card(&ctx, all("{x}", &["*EEE"], true)).unwrap_err().code, "invalid");
        unplug();
    }
}
