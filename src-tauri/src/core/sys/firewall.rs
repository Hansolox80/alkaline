//! Firewall do Windows: se outro aparelho da rede consegue chegar a um programa, e a regra que permite isso.

use crate::core::cmdline::expand;
use crate::core::error::{ApiError, Res};
use serde::Serialize;
use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::{VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::NetworkManagement::WindowsFirewall::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Ole::IEnumVARIANT;
use windows::Win32::System::Variant::VARIANT;

/// Nome da regra criada pelo alkaline.
const NAME: &str = "alkaline: painel remoto";
const ANY: i32 = NET_FW_IP_PROTOCOL_ANY.0;
const TCP: i32 = NET_FW_IP_PROTOCOL_TCP.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Uma regra permite, ou o firewall deste tipo de rede está desligado.
    Open,
    /// Uma regra bloqueia. É o que sobra quando a pessoa cancela a pergunta do Windows.
    Blocked,
    /// Nenhuma regra. O Windows pergunta quando o programa começa a escutar.
    Ask,
}

/// Regra de entrada ligada.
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
        // Sem programa, a regra só conta quando cita a porta; muitas regras do Windows vêm sem os dois.
        (mine && (any || listed) || self.app.is_empty() && listed)
            && self.profiles & profile != 0
            && (self.protocol == TCP || self.protocol == ANY)
    }
}

/// No Windows, bloquear sempre vence permitir.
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

/// Percorre as regras de entrada que citam `exe` ou nenhum programa.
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

/// Outro aparelho da rede consegue chegar a `exe` na porta `port`?
pub fn access(exe: &str, port: u16) -> Res<Access> {
    let exe = exe.to_string();
    super::with_com(move || unsafe {
        let p = policy()?;
        // Com mais de uma rede ligada vale o tipo mais restrito: pública, depois particular, depois domínio.
        let now = p.CurrentProfileTypes()?;
        let kind = [NET_FW_PROFILE2_PUBLIC, NET_FW_PROFILE2_PRIVATE, NET_FW_PROFILE2_DOMAIN]
            .into_iter()
            .find(|k| now & k.0 != 0)
            .unwrap_or(NET_FW_PROFILE2_PUBLIC);
        if p.get_FirewallEnabled(kind)? == VARIANT_FALSE {
            return Ok(Access::Open);
        }
        if p.get_BlockAllInboundTraffic(kind)? == VARIANT_TRUE {
            return Ok(Access::Blocked);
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
        Ok(match decide(&rules, &exe, port, kind.0) {
            Access::Ask if p.get_DefaultInboundAction(kind)? == NET_FW_ACTION_ALLOW => Access::Open,
            a => a,
        })
    })
}

/// Liga ou desliga as regras de bloqueio de `exe`. Devolve quantas mudaram.
unsafe fn set_blocks(p: &INetFwPolicy2, exe: &str, on: bool) -> Res<usize> {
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

/// Há regras ligadas que bloqueiam `exe`?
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

/// Permite conexões TCP para `exe`, só da rede local. Exige Admin.
pub fn allow(exe: &str) -> Res<()> {
    let exe = exe.to_string();
    super::with_com(move || unsafe {
        let p = policy()?;
        set_blocks(&p, &exe, false)?;
        let r: INetFwRule = CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?;
        r.SetName(&BSTR::from(NAME))?;
        r.SetDescription(&BSTR::from("Deixa o celular abrir o painel do alkaline na mesma rede."))?;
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
    .map_err(|e: ApiError| e.context("O Firewall do Windows não aceitou a regra"))
}

/// Desfaz [`allow`]. `blocked` = havia bloqueios ligados antes.
pub fn disallow(exe: &str, blocked: bool) -> Res<()> {
    let exe = exe.to_string();
    super::with_com(move || unsafe {
        let p = policy()?;
        p.Rules()?.Remove(&BSTR::from(NAME))?;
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
    fn regras_do_firewall() {
        let (public, private) = (NET_FW_PROFILE2_PUBLIC.0, NET_FW_PROFILE2_PRIVATE.0);
        let see = |r: &[Rule], profile| decide(r, EXE, 7070, profile);
        assert_eq!(see(&[], public), Access::Ask);
        let mine = rule(r"c:\apps\ALKALINE.exe", true, TCP, "*");
        assert_eq!(see(std::slice::from_ref(&mine), public), Access::Open);
        // Bloquear vence permitir.
        assert_eq!(see(&[mine.clone(), rule(EXE, false, TCP, "*")], public), Access::Blocked);
        // Liberada só para a rede particular: na pública, o Windows ainda bloqueia.
        let home = Rule { profiles: private, ..mine };
        assert_eq!(see(std::slice::from_ref(&home), private), Access::Open);
        assert_eq!(see(&[home], public), Access::Ask);
        // UDP, outro programa e outra porta não contam.
        assert_eq!(see(&[rule(EXE, true, 17, "*"), rule(r"C:\x.exe", true, TCP, "*")], public), Access::Ask);
        assert_eq!(see(&[rule("", true, TCP, "80,443")], public), Access::Ask);
        assert_eq!(see(&[rule("", true, TCP, "80,7000-7100")], public), Access::Open);
        assert_eq!(see(&[rule("", true, ANY, "")], public), Access::Ask);
    }
}
