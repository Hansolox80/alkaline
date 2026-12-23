//! Devices connected to the same local network.

use crate::core::ip::{self, Adapter};
use crate::core::worker::{Status, Worker};
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use serde::Serialize;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

/// Networks larger than a /22 would take minutes; scans only this PC's /24 block.
const MAX_HOSTS: u32 = 1022;
const THREADS: usize = 96;

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    This,
    Router,
    Device,
}

#[derive(Clone, Debug, Serialize)]
pub struct Host {
    ip: Ipv4Addr,
    mac: Option<String>,
    /// Physical address drawn at random by the device for privacy (common on phones).
    random: bool,
    name: Option<String>,
    role: Role,
}

#[derive(Clone, Default, Serialize)]
pub struct State {
    progress: f64,
    range: Option<String>,
    hosts: Vec<Host>,
    error: Option<Text>,
}

static W: LazyLock<Worker<State>> = LazyLock::new(Default::default);

pub fn scan_start(_: &Arc<Ctx>, _: ()) -> Res<()> {
    W.start("varredura", State::default(), |w| {
        if let Err(e) = run(w) {
            w.update(|s| s.error = Some(e.message));
        }
    })
}

pub fn scan_status(_: &Arc<Ctx>, _: ()) -> Res<Status<State>> {
    Ok(W.status())
}

pub fn scan_stop(_: &Arc<Ctx>, _: ()) -> Res<()> {
    W.stop();
    Ok(())
}

fn targets(ip: Ipv4Addr, prefix: u8) -> (Vec<Ipv4Addr>, String) {
    let me = u32::from(ip);
    let block = |p: u8| {
        let mask = if p == 0 { 0 } else { u32::MAX << (32 - p.min(32)) };
        (me & mask, !mask)
    };
    let mut p = prefix.min(30);
    if block(p).1 > MAX_HOSTS + 1 {
        p = 24;
    }
    let (net, size) = block(p);
    let list = (1..size).map(|i| Ipv4Addr::from(net + i)).filter(|x| *x != ip).collect();
    (list, format!("{}/{p}", Ipv4Addr::from(net)))
}

fn run(w: &'static Worker<State>) -> Res<()> {
    let a: Adapter =
        ip::default_adapter().filter(|a| a.gateway.is_some()).ok_or_else(|| ApiError::new(msg::lan_none()))?;
    let (list, range) = targets(a.ip, a.prefix);
    w.update(|s| {
        s.range = Some(range);
        s.hosts.push(Host {
            ip: a.ip,
            mac: a.mac.clone(),
            random: false,
            name: std::env::var("COMPUTERNAME").ok(),
            role: Role::This,
        });
    });
    let next = AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..THREADS.min(list.len()) {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(ip) = list.get(i).filter(|_| !w.cancelled()) else { return };
                if let Some(mac) = ip::arp(*ip, a.ip) {
                    w.update(|s| {
                        s.hosts.push(Host {
                            ip: *ip,
                            mac: Some(ip::fmt_mac(&mac)),
                            random: mac[0] & 2 != 0,
                            name: None,
                            role: if Some(*ip) == a.gateway { Role::Router } else { Role::Device },
                        });
                        s.hosts.sort_by_key(|h| h.ip);
                    });
                }
                w.update(|s| s.progress = (i as f64 / list.len() as f64 * 0.85).max(s.progress));
            });
        }
    });
    if w.cancelled() {
        return Ok(());
    }
    let ips: Vec<Ipv4Addr> = w.update(|s| s.hosts.iter().filter(|h| h.role != Role::This).map(|h| h.ip).collect());
    let set = |ip: Ipv4Addr, name: String| {
        w.update(|s| {
            if let Some(h) = s.hosts.iter_mut().find(|h| h.ip == ip && h.name.is_none()) {
                h.name = Some(name);
            }
        })
    };
    ip::local_names(&ips, a.ip, Duration::from_millis(1800), set);
    w.update(|s| s.progress = 0.95);
    // Reverse DNS can take several seconds per address: loose threads with a common deadline.
    let missing: Vec<Ipv4Addr> = w.update(|s| s.hosts.iter().filter(|h| h.name.is_none()).map(|h| h.ip).collect());
    let (tx, rx) = std::sync::mpsc::channel();
    for ip in missing {
        let tx = tx.clone();
        std::thread::spawn(move || {
            if let Some(n) = ip::dns_reverse(ip) {
                let _ = tx.send((ip, n));
            }
        });
    }
    drop(tx);
    let end = std::time::Instant::now() + Duration::from_secs(4);
    while let Ok((ip, n)) = rx.recv_timeout(end.saturating_duration_since(std::time::Instant::now())) {
        set(ip, n.split('.').next().unwrap_or(&n).to_string());
    }
    w.update(|s| s.progress = 1.0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn works_out_the_range() {
        let (l, r) = targets(Ipv4Addr::new(192, 168, 1, 20), 24);
        assert_eq!((l.len(), r.as_str()), (253, "192.168.1.0/24"));
        assert!(!l.contains(&Ipv4Addr::new(192, 168, 1, 20)));
        assert_eq!((l[0], *l.last().unwrap()), (Ipv4Addr::new(192, 168, 1, 1), Ipv4Addr::new(192, 168, 1, 254)));
        // Huge networks are reduced to this PC's /24 block.
        assert_eq!(targets(Ipv4Addr::new(10, 1, 2, 3), 8).1, "10.1.2.0/24");
        assert_eq!(targets(Ipv4Addr::new(10, 1, 2, 3), 22).0.len(), 1021);
    }
}
