//! Network traffic by process, from the kernel events. Requires Administrator.

use super::error::Res;
use super::etw::{Event, Provider, Session};
use super::lease::Leased;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use windows::core::GUID;

const KERNEL_NETWORK: GUID = GUID::from_u128(0x7dd42a49_5329_4832_8dfd_43d979153a88);
/// Data sent and received over TCP and UDP, IPv4 and IPv6.
const IDS: &[u16] = &[10, 11, 26, 27, 42, 43, 58, 59];

/// Bytes `[received, sent]` by PID since the measurement started.
pub type Totals = HashMap<u32, [u64; 2]>;

pub struct NetMon {
    totals: Arc<Mutex<Totals>>,
    _session: Session,
}

static LIVE: Leased<NetMon> = Leased::new(Duration::from_secs(6));

impl NetMon {
    fn start() -> Res<Self> {
        let totals = Arc::new(Mutex::new(Totals::new()));
        let sink = totals.clone();
        let p = Provider { guid: KERNEL_NETWORK, keywords: 0x30, level: 4, ids: IDS };
        let session = Session::start("rede", &[p], move |e| {
            if let Some((pid, sent, bytes)) = decode(e) {
                sink.lock().entry(pid).or_default()[sent as usize] += bytes;
            }
        })?;
        Ok(Self { totals, _session: session })
    }
}

/// `(pid, is it sending, bytes)`; the PC's own internal traffic is ignored.
fn decode(e: &Event) -> Option<(u32, bool, u64)> {
    if e.provider != KERNEL_NETWORK || !IDS.contains(&e.id) {
        return None;
    }
    let (pid, size) = (e.read::<u32>(0)?, e.read::<u32>(4)?);
    let local = match e.id {
        10 | 11 | 42 | 43 => e.read::<u8>(8)? == 127,
        _ => e.read::<[u8; 16]>(8)? == std::net::Ipv6Addr::LOCALHOST.octets(),
    };
    (!local).then_some((pid, matches!(e.id, 10 | 26 | 42 | 58), size as u64))
}

/// Accumulated totals. The measurement starts on the first request and stops by itself when nobody asks anymore.
pub fn totals() -> Res<Totals> {
    Ok(LIVE.get(NetMon::start)?.totals.lock().clone())
}

pub fn stop() {
    LIVE.release();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_sending_and_ignores_loopback() {
        let run = |id: u16, addr: &[u8]| {
            let mut d = 77u32.to_le_bytes().to_vec();
            d.extend(1500u32.to_le_bytes());
            d.extend(addr);
            decode(&Event {
                provider: KERNEL_NETWORK,
                id,
                opcode: 0,
                pid: 0,
                qpc: 0,
                cpu: 0,
                is_32bit: false,
                data: &d,
            })
        };
        assert_eq!(run(10, &[8, 8, 8, 8]), Some((77, true, 1500)));
        assert_eq!(run(43, &[8, 8, 8, 8]), Some((77, false, 1500)));
        assert_eq!(run(11, &[127, 0, 0, 1]), None);
        assert_eq!(run(27, &std::net::Ipv6Addr::LOCALHOST.octets()), None);
        assert_eq!(run(99, &[8, 8, 8, 8]), None);
    }
}
