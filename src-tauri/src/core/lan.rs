//! What it takes to show something of this PC to a phone on the same network: address, QR code, access code and the
//! firewall. Used by the remote dashboard and by the shared AI chat, and both start turned off.

use super::ip::{self, Adapter};
use super::sys::firewall::{self, Access, Look};
use super::{fps, ApiError, Res};
use crate::i18n::msg;
use parking_lot::Mutex;
use qrcode::{Color, EcLevel, QrCode};
use serde::Serialize;
use std::fmt::Write;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::time::{Duration, Instant};

/// Drawing of the QR code: an SVG path with one square per module.
#[derive(Serialize)]
pub struct Qr {
    size: usize,
    path: String,
}

fn qr(text: &str) -> Option<Qr> {
    let c = QrCode::with_error_correction_level(text, EcLevel::M).ok()?;
    let size = c.width();
    let mut path = String::new();
    for (y, row) in c.to_colors().chunks(size).enumerate() {
        let mut x = 0;
        while x < size {
            let run = row[x..].iter().take_while(|c| **c == Color::Dark).count();
            if run > 0 {
                let _ = write!(path, "M{x} {y}h{run}v1h-{run}z");
            }
            x += run.max(1);
        }
    }
    Some(Qr { size, path })
}

#[derive(Serialize)]
pub struct Address {
    /// Name of the connection in Windows, such as "Wi-Fi".
    name: String,
    kind: &'static str,
    url: String,
    qr: Option<Qr>,
}

/// The connection used for the internet comes first, then the ones that have a router.
fn ranked(mut l: Vec<Adapter>, main: Option<u32>) -> Vec<Adapter> {
    // 169.254.x.x is the address that Windows makes up when the network didn't respond.
    l.retain(|a| !a.ip.is_link_local());
    l.sort_by_key(|a| (main != Some(a.index), a.gateway.is_none()));
    l
}

/// Where a page of this PC can be opened, one address per network.
pub fn addresses(port: u16, code: &str) -> Vec<Address> {
    ranked(ip::adapters(), ip::default_adapter().map(|a| a.index))
        .into_iter()
        .map(|a| {
            // The code goes after the #: the browser doesn't send it in the request or write it to server logs.
            let url = format!("http://{}:{port}/#{code}", a.ip);
            Address { name: a.name, kind: a.kind, qr: qr(&url), url }
        })
        .collect()
}

/// 128 bits from Windows' generator. Valid until the person asks for another one.
pub fn new_code() -> Res<String> {
    let mut b = [0u8; 16];
    super::win::random(&mut b)?;
    Ok(b.iter().map(|b| format!("{b:02x}")).collect())
}

/// Compares without stopping at the first different character.
pub fn same_code(a: &str, b: &str) -> bool {
    !a.is_empty() && a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |x, (a, b)| x | (a ^ b)) == 0
}

/// Does the address belong to this PC or to one of the networks it's on?
pub fn is_neighbor(peer: IpAddr) -> bool {
    near(peer, &ip::adapters())
}

fn near(peer: IpAddr, adapters: &[Adapter]) -> bool {
    let IpAddr::V4(p) = peer else { return false };
    p.is_loopback()
        || adapters.iter().any(|a| {
            let mask = u32::MAX.checked_shl(32 - a.prefix.min(32) as u32).unwrap_or(0);
            a.prefix > 0 && u32::from(p) & mask == u32::from(a.ip) & mask
        })
}

/// Opens the port to every network of this PC, or says who is using it. The automated tests stay inside the PC: a program
/// that listens to the network makes Windows create firewall rules for it.
pub fn listen(port: u16) -> Res<TcpListener> {
    let on = if cfg!(test) { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
    TcpListener::bind((on, port)).map_err(|e| busy(port, e))
}

pub fn busy(port: u16, e: std::io::Error) -> ApiError {
    let owner = ip::listener(port).and_then(fps::process_name);
    match (e.kind(), owner) {
        (_, Some(p)) => ApiError::new(msg::remote_port_used_by(port, p)),
        (ErrorKind::AddrInUse, None) => ApiError::new(msg::remote_port_used(port)),
        // Hyper-V and WSL reserve whole ranges of ports.
        (ErrorKind::PermissionDenied, None) => ApiError::new(msg::remote_port_reserved(port)),
        _ => ApiError::from(e).context(msg::remote_port_failed(port)),
    }
}

/// Does Windows Firewall let this app receive connections? Reading the rules takes a few tenths of a second; the result
/// is valid for 5 s. `None` = Windows didn't say.
pub fn firewall_now(port: u16, fresh: bool) -> Option<Access> {
    static LAST: Mutex<Option<(Instant, u16, Option<Access>)>> = Mutex::new(None);
    let mut g = LAST.lock();
    if let Some((t, p, a)) = *g {
        if !fresh && p == port && t.elapsed() < Duration::from_secs(5) {
            return a;
        }
    }
    let a =
        std::env::current_exe().ok().and_then(|e| firewall::access(&e.to_string_lossy(), port, Look::Strictest).ok());
    *g = Some((Instant::now(), port, a));
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(index: u32, ip: &str, prefix: u8, router: bool) -> Adapter {
        Adapter {
            name: format!("network {index}"),
            description: String::new(),
            kind: "ethernet",
            index,
            ip: ip.parse().unwrap(),
            prefix,
            gateway: router.then(|| "192.168.0.1".parse().unwrap()),
            mac: None,
            link_bps: 0,
            guid: String::new(),
        }
    }

    #[test]
    fn only_the_local_network_gets_in() {
        let l = [adapter(1, "192.168.0.10", 24, false), adapter(2, "10.5.0.2", 32, false)];
        let ok = |ip: &str| near(ip.parse().unwrap(), &l);
        assert!(ok("192.168.0.77") && ok("127.0.0.1"));
        assert!(!ok("192.168.1.77") && !ok("8.8.8.8") && !ok("::1") && !ok("10.5.0.3"));
        // A zero mask doesn't open it to the whole internet.
        assert!(!near("8.8.8.8".parse().unwrap(), &[adapter(1, "192.168.0.10", 0, false)]));
    }

    #[test]
    fn the_tests_never_listen_to_the_network() {
        let l = listen(0).unwrap();
        assert!(l.local_addr().unwrap().ip().is_loopback());
    }

    #[test]
    fn an_empty_code_is_never_valid() {
        assert!(same_code("abc", "abc"));
        assert!(!same_code("abc", "abd") && !same_code("abc", "abcd") && !same_code("", ""));
        let (a, b) = (new_code().unwrap(), new_code().unwrap());
        assert!(a.len() == 32 && a != b);
    }

    #[test]
    fn the_qr_code_has_one_square_per_module() {
        let q = qr("http://192.168.0.10:7070/#0123456789abcdef0123456789abcdef").unwrap();
        assert!(q.size >= 25 && q.path.starts_with("M0 0h7v1h-7z"), "top left corner: {}", &q.path[..20]);
    }

    #[test]
    fn the_network_with_internet_comes_first() {
        let l = vec![
            adapter(1, "192.168.56.1", 24, false),
            adapter(2, "10.0.0.5", 24, true),
            adapter(3, "192.168.0.7", 24, true),
            adapter(4, "169.254.1.1", 24, false),
        ];
        let order: Vec<u32> = ranked(l, Some(3)).iter().map(|a| a.index).collect();
        assert_eq!(order, [3, 2, 1], "an automatic address without a network stays out");
    }
}
