//! Windows Firewall: whether another device on the network can reach a program, and the rule that allows it.

use crate::core::cmdline::expand;
use crate::core::error::{ApiError, Res};
use crate::i18n::Key;
use serde::Serialize;
use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::{VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::NetworkManagement::WindowsFirewall::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Ole::IEnumVARIANT;
use windows::Win32::System::Variant::VARIANT;

/// Name of the rule that alkaline creates. Always in English: the name is how the rule is found again.
const NAME: &str = "alkaline: remote dashboard";
const PREFIX: &str = "alkaline: ";
const ANY: i32 = NET_FW_IP_PROTOCOL_ANY.0;
const TCP: i32 = NET_FW_IP_PROTOCOL_TCP.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// A rule allows it, or the firewall of this type of network is off.
    Open,
    /// A rule blocks it. That is what is left when the person cancels the Windows prompt.
    Blocked,
    /// No rule. Windows asks when the program starts listening.
    Ask,
}

/// Enabled incoming rule.
#[derive(Clone, Debug, Default)]
struct Rule {
    app: String,
    allow: bool,
    profiles: i32,
    protocol: i32,
    ports: String,
}

impl Rule {
    fn covers(&self, exe: &str, port: u16, profile: i32) -> bool {
        let ports = self.ports.trim();
        let listed = ports.split(',').any(|p| match p.trim().split_once('-') {
            Some((a, b)) => matches!((a.parse::<u16>(), b.parse::<u16>()), (Ok(a), Ok(b)) if (a..=b).contains(&port)),
            None => p.trim().parse() == Ok(port),
        });
        let any = ports.is_empty() || ports == "*";
        let mine = self.app.eq_ignore_ascii_case(exe);
        // Without a program, the rule only counts when it mentions the port; many Windows rules come without either.
        (mine && (any || listed) || self.app.is_empty() && listed)
            && self.profiles & profile != 0
            && (self.protocol == TCP || self.protocol == ANY)
    }
}

/// In Windows, blocking always wins over allowing.
fn decide(rules: &[Rule], exe: &str, port: u16, profile: i32) -> Access {
    let found: Vec<bool> = rules.iter().filter(|r| r.covers(exe, port, profile)).map(|r| r.allow).collect();
    match found.as_slice() {
        [] => Access::Ask,
        l if l.contains(&false) => Access::Blocked,
        _ => Access::Open,
    }
}

unsafe fn policy() -> Res<INetFwPolicy2> {
    Ok(CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER)?)
}

/// Goes through the incoming rules that mention `exe` or no program at all.
unsafe fn each(p: &INetFwPolicy2, exe: &str, mut f: impl FnMut(&INetFwRule, String) -> Res<()>) -> Res<()> {
    let e: IEnumVARIANT = p.Rules()?._NewEnum()?.cast()?;
    let mut buf: [VARIANT; 32] = Default::default();
    loop {
        let mut n = 0;
        let _ = e.Next(&mut buf, &mut n);
        if n == 0 {
            return Ok(());
        }
        for v in &mut buf[..n as usize] {
            let v = std::mem::take(v);
            let Ok(rule) = windows::core::IUnknown::try_from(&v).and_then(|u| u.cast::<INetFwRule>()) else { continue };
            if rule.Direction().ok() != Some(NET_FW_RULE_DIR_IN) {
                continue;
            }
            let app = expand(&rule.ApplicationName().unwrap_or_default().to_string());
            if app.is_empty() || app.eq_ignore_ascii_case(exe) {
                f(&rule, app)?;
            }
        }
    }
}

/// The switches of one type of network where this PC is.
#[derive(Clone, Copy, Debug)]
struct Profile {
    kind: i32,
    enabled: bool,
    /// Blocks every connection, also the ones with a rule.
    closed: bool,
    /// Accepts what has no rule.
    allows: bool,
}

/// This PC may be on several networks at once, of different types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Does it work everywhere? The most restricted type counts: public, then private, then domain.
    Strictest,
    /// Does anybody get in? One open network is enough.
    Widest,
}

/// `on` goes from the most restricted type to the least.
fn judge(on: &[Profile], rules: &[Rule], exe: &str, port: u16, look: Look) -> Access {
    let of = |p: &Profile| {
        if !p.enabled {
            return Access::Open;
        }
        if p.closed {
            return Access::Blocked;
        }
        match decide(rules, exe, port, p.kind) {
            Access::Ask if p.allows => Access::Open,
            a => a,
        }
    };
    let all = on.iter().map(of);
    let open = |a: &Access| *a == Access::Open;
    match look {
        Look::Strictest => all.into_iter().next(),
        Look::Widest => all.clone().find(open).or_else(|| all.into_iter().find(|a| *a == Access::Blocked)),
    }
    .unwrap_or(Access::Ask)
}

/// Can another device on the network reach `exe` on port `port`?
pub fn access(exe: &str, port: u16, look: Look) -> Res<Access> {
    let exe = exe.to_string();
    super::with_com(move || unsafe {
        let p = policy()?;
        let now = match p.CurrentProfileTypes()? {
            0 => NET_FW_PROFILE2_PUBLIC.0,
            n => n,
        };
        let mut on = vec![];
        let types = [NET_FW_PROFILE2_PUBLIC, NET_FW_PROFILE2_PRIVATE, NET_FW_PROFILE2_DOMAIN];
        for k in types.into_iter().filter(|k| now & k.0 != 0) {
            on.push(Profile {
                kind: k.0,
                enabled: p.get_FirewallEnabled(k)? == VARIANT_TRUE,
                closed: p.get_BlockAllInboundTraffic(k)? == VARIANT_TRUE,
                allows: p.get_DefaultInboundAction(k)? == NET_FW_ACTION_ALLOW,
            });
        }
        let mut rules = vec![];
        each(&p, &exe, |r, app| {
            if r.Enabled()? == VARIANT_TRUE && r.ServiceName().unwrap_or_default().is_empty() {
                rules.push(Rule {
                    app,
                    allow: r.Action()? == NET_FW_ACTION_ALLOW,
                    profiles: r.Profiles()?,
                    protocol: r.Protocol()?,
                    ports: r.LocalPorts().unwrap_or_default().to_string(),
                });
            }
            Ok(())
        })?;
        Ok(judge(&on, &rules, &exe, port, look))
    })
}

/// Turns the rules that block `exe` on or off. Returns how many changed.
unsafe fn set_blocks(p: &INetFwPolicy2, exe: &str, on: bool) -> Res<usize> {
    #[cfg(test)]
    crate::core::pretend::stop("the firewall");
    let want = if on { VARIANT_TRUE } else { VARIANT_FALSE };
    let mut n = 0;
    each(p, exe, |r, app| {
        if !app.is_empty() && r.Action()? == NET_FW_ACTION_BLOCK && r.Enabled()? != want {
            r.SetEnabled(want)?;
            n += 1;
        }
        Ok(())
    })?;
    Ok(n)
}

/// Are there enabled rules blocking `exe`?
pub fn has_blocks(exe: &str) -> Res<bool> {
    let exe = exe.to_string();
    super::with_com(move || unsafe {
        let mut found = false;
        each(&policy()?, &exe, |r, app| {
            found |= !app.is_empty() && r.Action()? == NET_FW_ACTION_BLOCK && r.Enabled()? == VARIANT_TRUE;
            Ok(())
        })?;
        Ok(found)
    })
}

/// Allows TCP connections to `exe`, only from the local network. Requires Administrator.
pub fn allow(exe: &str) -> Res<()> {
    #[cfg(test)]
    crate::core::pretend::stop("the firewall");
    let exe = exe.to_string();
    super::with_com(move || unsafe {
        let p = policy()?;
        set_blocks(&p, &exe, false)?;
        let r: INetFwRule = CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?;
        r.SetName(&BSTR::from(NAME))?;
        r.SetDescription(&BSTR::from("Lets the phones and PCs of your local network open the dashboard and the AI chat of alkaline, while they are on."))?;
        r.SetApplicationName(&BSTR::from(exe))?;
        r.SetProtocol(TCP)?;
        r.SetDirection(NET_FW_RULE_DIR_IN)?;
        r.SetRemoteAddresses(&BSTR::from("LocalSubnet"))?;
        r.SetProfiles(NET_FW_PROFILE2_ALL.0)?;
        r.SetAction(NET_FW_ACTION_ALLOW)?;
        r.SetEnabled(VARIANT_TRUE)?;
        let rules = p.Rules()?;
        let _ = rules.Remove(&BSTR::from(NAME));
        rules.Add(&r)?;
        Ok(())
    })
    .map_err(|e: ApiError| e.context(Key::firewall_refused))
}

/// Undoes [`allow`]. `blocked` = there were enabled blocking rules before.
pub fn disallow(exe: &str, blocked: bool) -> Res<()> {
    #[cfg(test)]
    crate::core::pretend::stop("the firewall");
    let exe = exe.to_string();
    super::with_com(move || unsafe {
        let p = policy()?;
        // An older version may have written the name in another language.
        let mut mine = vec![];
        each(&p, &exe, |r, app| {
            let name = r.Name()?;
            if !app.is_empty() && name.to_string().starts_with(PREFIX) {
                mine.push(name);
            }
            Ok(())
        })?;
        let rules = p.Rules()?;
        for name in &mine {
            rules.Remove(name)?;
        }
        if blocked {
            set_blocks(&p, &exe, true)?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Apps\alkaline.exe";

    fn rule(app: &str, allow: bool, protocol: i32, ports: &str) -> Rule {
        Rule { app: app.into(), allow, profiles: NET_FW_PROFILE2_ALL.0, protocol, ports: ports.into() }
    }

    #[test]
    fn one_open_network_is_enough_to_be_exposed() {
        let (public, private) = (NET_FW_PROFILE2_PUBLIC.0, NET_FW_PROFILE2_PRIVATE.0);
        let on = |kind: i32| Profile { kind, enabled: true, closed: false, allows: false };
        // Allowed at home. A virtual network, as the one of VirtualBox, is public.
        let home = [Rule { profiles: private, ..rule(EXE, true, TCP, "*") }];
        let both = [on(public), on(private)];
        assert_eq!(judge(&both, &home, EXE, 11434, Look::Strictest), Access::Ask, "a phone may be on either");
        assert_eq!(judge(&both, &home, EXE, 11434, Look::Widest), Access::Open);
        // Blocked on one and without a rule on the other: nobody gets in.
        let blocked = [Rule { profiles: private, ..rule(EXE, false, TCP, "*") }];
        assert_eq!(judge(&both, &blocked, EXE, 11434, Look::Widest), Access::Blocked);
        // Each network has its own switches.
        let off = [on(public), Profile { enabled: false, ..on(private) }];
        assert_eq!(judge(&off, &[], EXE, 11434, Look::Widest), Access::Open);
        assert_eq!(judge(&off, &[], EXE, 11434, Look::Strictest), Access::Ask);
        let closed = Profile { closed: true, ..on(private) };
        assert_eq!(judge(&[closed], &home, EXE, 11434, Look::Widest), Access::Blocked);
        assert_eq!(judge(&[Profile { allows: true, ..on(public) }], &[], EXE, 11434, Look::Strictest), Access::Open);
    }

    #[test]
    fn firewall_rules() {
        let (public, private) = (NET_FW_PROFILE2_PUBLIC.0, NET_FW_PROFILE2_PRIVATE.0);
        let see = |r: &[Rule], profile| decide(r, EXE, 7070, profile);
        assert_eq!(see(&[], public), Access::Ask);
        let mine = rule(r"c:\apps\ALKALINE.exe", true, TCP, "*");
        assert_eq!(see(std::slice::from_ref(&mine), public), Access::Open);
        // Blocking wins over allowing.
        assert_eq!(see(&[mine.clone(), rule(EXE, false, TCP, "*")], public), Access::Blocked);
        // Allowed only on the private network: on a public one, Windows still blocks it.
        let home = Rule { profiles: private, ..mine };
        assert_eq!(see(std::slice::from_ref(&home), private), Access::Open);
        assert_eq!(see(&[home], public), Access::Ask);
        // UDP, another program and another port don't count.
        assert_eq!(see(&[rule(EXE, true, 17, "*"), rule(r"C:\x.exe", true, TCP, "*")], public), Access::Ask);
        assert_eq!(see(&[rule("", true, TCP, "80,443")], public), Access::Ask);
        assert_eq!(see(&[rule("", true, TCP, "80,7000-7100")], public), Access::Open);
        assert_eq!(see(&[rule("", true, ANY, "")], public), Access::Ask);
    }
}
