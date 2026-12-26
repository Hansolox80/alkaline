//! Low-level network queries: adapters, default route, ping, ARP and names on the local network.

use super::error::{ApiError, Res};
use super::win::{pwstr, qpc, qpc_freq};
use crate::i18n::msg;
use serde::Serialize;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6, SOCKADDR_INET, SOCKET_ADDRESS,
};

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Adapter {
    /// Identifier of the adapter in the Registry, `{…}`.
    #[serde(skip)]
    pub guid: String,
    pub name: String,
    pub description: String,
    /// "wifi", "ethernet", "mobile", "vpn" or "other"
    pub kind: &'static str,
    pub index: u32,
    pub ip: Ipv4Addr,
    pub prefix: u8,
    pub gateway: Option<Ipv4Addr>,
    pub mac: Option<String>,
    pub link_bps: u64,
}

pub fn fmt_mac(m: &[u8]) -> String {
    m.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

unsafe fn ipv4(a: &SOCKET_ADDRESS) -> Option<Ipv4Addr> {
    let s = a.lpSockaddr.as_ref()?;
    (s.sa_family == AF_INET)
        .then(|| Ipv4Addr::from((*(a.lpSockaddr as *const SOCKADDR_IN)).sin_addr.S_un.S_addr.to_ne_bytes()))
}

unsafe fn ip_of(a: &SOCKET_ADDRESS) -> Option<IpAddr> {
    if let Some(v4) = ipv4(a) {
        return Some(v4.into());
    }
    let s = a.lpSockaddr.as_ref()?;
    (s.sa_family == AF_INET6)
        .then(|| IpAddr::V6(std::net::Ipv6Addr::from((*(a.lpSockaddr as *const SOCKADDR_IN6)).sin6_addr.u.Byte)))
}

/// Goes through what Windows knows about each connected adapter, except loopback.
fn each_adapter(family: u32, flags: GET_ADAPTERS_ADDRESSES_FLAGS, mut f: impl FnMut(&IP_ADAPTER_ADDRESSES_LH)) {
    let mut size = 32 << 10;
    let mut buf: Vec<u64> = vec![];
    unsafe {
        loop {
            buf.resize((size as usize).div_ceil(8), 0);
            let first = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
            match GetAdaptersAddresses(family, flags, None, Some(first), &mut size) {
                0 => break,
                // ERROR_BUFFER_OVERFLOW
                111 => continue,
                _ => return,
            }
        }
        let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while let Some(a) = p.as_ref() {
            p = a.Next;
            if a.OperStatus == IfOperStatusUp && a.IfType != 24 {
                f(a);
            }
        }
    }
}

/// Connected adapters with IPv4, except loopback.
pub fn adapters() -> Vec<Adapter> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut out = vec![];
    each_adapter(AF_INET.0 as u32, flags, |a| unsafe {
        let Some(u) = a.FirstUnicastAddress.as_ref() else { return };
        let Some(ip) = ipv4(&u.Address) else { return };
        let mac = &a.PhysicalAddress[..(a.PhysicalAddressLength as usize).min(8)];
        out.push(Adapter {
            guid: a.AdapterName.to_string().unwrap_or_default(),
            name: pwstr(a.FriendlyName),
            description: pwstr(a.Description),
            kind: match a.IfType {
                6 => "ethernet",
                71 => "wifi",
                243 | 244 => "mobile",
                23 | 53 | 131 => "vpn",
                _ => "other",
            },
            index: a.Anonymous1.Anonymous.IfIndex,
            ip,
            prefix: u.OnLinkPrefixLength,
            gateway: a.FirstGatewayAddress.as_ref().and_then(|g| ipv4(&g.Address)),
            mac: (mac.len() == 6).then(|| fmt_mac(mac)),
            link_bps: if a.ReceiveLinkSpeed == u64::MAX { 0 } else { a.ReceiveLinkSpeed },
        });
    });
    out
}

/// How an adapter finds names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Names {
    /// Servers in use, in order, whether the router or the person chose them.
    pub servers: Vec<IpAddr>,
    /// The adapter also uses IPv6.
    pub v6: bool,
}

/// `adapter` is its identifier, `{…}`.
pub fn names_of(adapter: &str) -> Names {
    let flags = GAA_FLAG_SKIP_UNICAST | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    let mut out = Names::default();
    each_adapter(AF_UNSPEC.0 as u32, flags, |a| unsafe {
        if !a.AdapterName.to_string().is_ok_and(|n| n.eq_ignore_ascii_case(adapter)) {
            return;
        }
        out.v6 = a.Ipv6IfIndex != 0;
        let mut p = a.FirstDnsServerAddress;
        while let Some(d) = p.as_ref() {
            p = d.Next;
            out.servers.extend(ip_of(&d.Address).filter(|ip| !is_placeholder(ip)));
        }
    });
    out
}

/// Windows fills in these addresses, where nobody answers, while there is no IPv6 server.
fn is_placeholder(ip: &IpAddr) -> bool {
    matches!(ip, IpAddr::V6(v) if v.segments()[..4] == [0xFEC0, 0, 0, 0xFFFF])
}

/// Adapter that Windows uses to reach the internet.
pub fn default_adapter() -> Option<Adapter> {
    let list = adapters();
    let index = unsafe {
        let mut dest = SOCKADDR_INET::default();
        dest.Ipv4.sin_family = AF_INET;
        dest.Ipv4.sin_addr.S_un.S_addr = u32::from_ne_bytes([1, 1, 1, 1]);
        let (mut route, mut src) = (MIB_IPFORWARD_ROW2::default(), SOCKADDR_INET::default());
        GetBestRoute2(None, 0, None, &dest, 0, &mut route, &mut src).is_ok().then_some(route.InterfaceIndex)
    };
    index
        .and_then(|i| list.iter().find(|a| a.index == i).cloned())
        .or_else(|| list.into_iter().find(|a| a.gateway.is_some()))
}

/// Resolves a name with a deadline. The Windows resolver may hang for many seconds without a network.
pub fn resolve(host: &str) -> Res<Ipv4Addr> {
    if let Ok(ip) = host.parse() {
        return Ok(ip);
    }
    let h = host.to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let r = (h.as_str(), 0u16).to_socket_addrs().ok().and_then(|mut l| {
            l.find_map(|a| match a.ip() {
                IpAddr::V4(v) => Some(v),
                IpAddr::V6(_) => None,
            })
        });
        let _ = tx.send(r);
    });
    rx.recv_timeout(Duration::from_secs(5)).ok().flatten().ok_or_else(|| ApiError::new(msg::ip_not_found(host)))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Echo {
    Reply(f64),
    /// A router on the way answered because the packet reached its hop limit.
    Hop(Ipv4Addr, f64),
    Lost,
}

impl Echo {
    pub fn ms(self) -> Option<f64> {
        match self {
            Self::Reply(ms) | Self::Hop(_, ms) => Some(ms),
            Self::Lost => None,
        }
    }
}

/// ICMP ping through the Windows API, which doesn't need Administrator.
pub struct Pinger(HANDLE);

// SAFETY: only the thread that owns the Pinger uses the handle.
unsafe impl Send for Pinger {}

impl Pinger {
    pub fn new() -> Res<Self> {
        Ok(Self(unsafe { IcmpCreateFile() }?))
    }

    pub fn ping(&self, to: Ipv4Addr, ttl: u8, timeout_ms: u32) -> Echo {
        let data = [0x61u8; 32];
        let opt = IP_OPTION_INFORMATION { Ttl: ttl, ..Default::default() };
        // u64 guarantees the alignment of ICMP_ECHO_REPLY.
        let mut buf = [0u64; 32];
        let dest = u32::from_ne_bytes(to.octets());
        unsafe {
            let t = qpc();
            let n = IcmpSendEcho(
                self.0,
                dest,
                data.as_ptr() as *const _,
                data.len() as u16,
                Some(&opt),
                buf.as_mut_ptr() as *mut _,
                std::mem::size_of_val(&buf) as u32,
                timeout_ms,
            );
            let measured = (qpc() - t) as f64 * 1000.0 / qpc_freq() as f64;
            if n == 0 {
                return Echo::Lost;
            }
            let r = &*(buf.as_ptr() as *const ICMP_ECHO_REPLY);
            // Windows rounds to whole milliseconds; our own clock gives the fractions.
            let whole = r.RoundTripTime as f64;
            let ms = if (measured - whole).abs() <= 2.0 { measured } else { whole };
            match r.Status {
                0 => Echo::Reply(ms),
                // IP_TTL_EXPIRED_TRANSIT
                11013 => Echo::Hop(Ipv4Addr::from(r.Address.to_ne_bytes()), ms),
                _ => Echo::Lost,
            }
        }
    }
}

impl Drop for Pinger {
    fn drop(&mut self) {
        unsafe {
            let _ = IcmpCloseHandle(self.0);
        }
    }
}

/// Time of the TCP handshake, for servers that ignore ping.
pub fn tcp_ping(to: Ipv4Addr, port: u16, timeout: Duration) -> Echo {
    let t = qpc();
    match TcpStream::connect_timeout(&SocketAddr::from((to, port)), timeout) {
        Ok(_) => Echo::Reply((qpc() - t) as f64 * 1000.0 / qpc_freq() as f64),
        // A closed port is an answer from the server too.
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            Echo::Reply((qpc() - t) as f64 * 1000.0 / qpc_freq() as f64)
        }
        Err(_) => Echo::Lost,
    }
}

/// Physical address of a neighbor on the local network. Blocks for about 3 s when nobody answers.
pub fn arp(ip: Ipv4Addr, src: Ipv4Addr) -> Option<[u8; 6]> {
    let mut mac = [0u8; 8];
    let mut len = 8u32;
    let n = |i: Ipv4Addr| u32::from_ne_bytes(i.octets());
    let r = unsafe { SendARP(n(ip), n(src), mac.as_mut_ptr() as *mut _, &mut len) };
    (r == 0 && len == 6 && mac[..6] != [0; 6]).then(|| mac[..6].try_into().unwrap())
}

/* ───────────── Names on the local network ───────────── */

fn dns_name(name: &str) -> Vec<u8> {
    let mut v = vec![];
    for l in name.split('.').filter(|l| !l.is_empty()) {
        v.push(l.len().min(63) as u8);
        v.extend(&l.as_bytes()[..l.len().min(63)]);
    }
    v.push(0);
    v
}

/// Time that a DNS server takes to answer where `name` is, in ms. `None` when it doesn't answer in time, or refuses.
pub fn dns_time(server: SocketAddr, name: &str, timeout: Duration) -> Option<f64> {
    let id = (qpc() as u16).to_be_bytes();
    // One question, asking the server to do the whole search.
    let mut q = vec![id[0], id[1], 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    q.extend(dns_name(name));
    // Address (A), class IN.
    q.extend([0, 1, 0, 1]);
    let any: IpAddr =
        if server.is_ipv4() { Ipv4Addr::UNSPECIFIED.into() } else { std::net::Ipv6Addr::UNSPECIFIED.into() };
    let s = UdpSocket::bind((any, 0)).ok()?;
    s.connect(server).ok()?;
    let start = std::time::Instant::now();
    s.send(&q).ok()?;
    let mut buf = [0u8; 1500];
    loop {
        let left = timeout.checked_sub(start.elapsed()).filter(|d| !d.is_zero())?;
        s.set_read_timeout(Some(left)).ok()?;
        let n = s.recv(&mut buf).ok()?;
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        // Anything else is not the answer to this question.
        if n >= 12 && buf[..2] == id && buf[2] & 0x80 != 0 {
            // Found, or known not to exist.
            return matches!(buf[3] & 0x0F, 0 | 3).then_some(ms);
        }
    }
}

/// Reads a DNS name with compression pointers. Returns the name and where it ends.
fn read_name(b: &[u8], mut o: usize) -> Option<(String, usize)> {
    let (mut out, mut end, mut jumps) = (vec![], None, 0);
    loop {
        let n = *b.get(o)? as usize;
        if n & 0xC0 == 0xC0 {
            end.get_or_insert(o + 2);
            o = (n & 0x3F) << 8 | *b.get(o + 1)? as usize;
            jumps += 1;
            if jumps > 16 {
                return None;
            }
        } else if n == 0 {
            return Some((out.join("."), end.unwrap_or(o + 1)));
        } else {
            out.push(String::from_utf8_lossy(b.get(o + 1..o + 1 + n)?).into_owned());
            o += n + 1;
        }
    }
}

fn arpa(ip: Ipv4Addr) -> String {
    let [a, b, c, d] = ip.octets();
    format!("{d}.{c}.{b}.{a}.in-addr.arpa")
}

/// The mDNS question "what is the name of this IP?", with a direct answer to whoever asked.
fn mdns_query(ip: Ipv4Addr) -> Vec<u8> {
    let mut q = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    q.extend(dns_name(&arpa(ip)));
    // PTR, class IN with the unicast response bit
    q.extend([0, 12, 0x80, 1]);
    q
}

/// Name inside a PTR answer.
fn parse_ptr(b: &[u8]) -> Option<(Ipv4Addr, String)> {
    let be = |o: usize| Some(u16::from_be_bytes([*b.get(o)?, *b.get(o + 1)?]) as usize);
    let (qd, an) = (be(4)?, be(6)?);
    let mut o = 12;
    for _ in 0..qd {
        o = read_name(b, o)?.1 + 4;
    }
    for _ in 0..an {
        let (owner, e) = read_name(b, o)?;
        let (kind, len) = (be(e)?, be(e + 8)?);
        if kind == 12 {
            let mut n = owner.strip_suffix(".in-addr.arpa")?.split('.').rev().map(|x| x.parse::<u8>());
            let mut next = || n.next()?.ok();
            let ip = Ipv4Addr::new(next()?, next()?, next()?, next()?);
            return Some((ip, read_name(b, e + 10)?.0.trim_end_matches(".local").to_string()));
        }
        o = e + 10 + len;
    }
    None
}

/// NetBIOS node status query, answered by Windows PCs, NAS and printers.
fn netbios_query() -> Vec<u8> {
    let mut q = vec![0x61, 0x6C, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0x20, b'C', b'K'];
    q.extend([b'A'; 30]);
    q.extend([0, 0, 0x21, 0, 1]);
    q
}

fn parse_netbios(b: &[u8]) -> Option<String> {
    let mut o = read_name(b, 12)?.1 + 10;
    let n = *b.get(o)?;
    o += 1;
    for i in 0..n as usize {
        let e = b.get(o + i * 18..o + i * 18 + 18)?;
        let group = e[16] & 0x80 != 0;
        if e[15] == 0 && !group {
            let s = String::from_utf8_lossy(&e[..15]).trim().to_string();
            return (!s.is_empty()).then_some(s);
        }
    }
    None
}

/// Asks many devices for their names at the same time through mDNS and NetBIOS.
pub fn local_names(ips: &[Ipv4Addr], from: Ipv4Addr, wait: Duration, mut found: impl FnMut(Ipv4Addr, String)) {
    let Ok(s) = UdpSocket::bind((from, 0)) else { return };
    let _ = s.set_read_timeout(Some(Duration::from_millis(100)));
    let end = std::time::Instant::now() + wait;
    let nb = netbios_query();
    let mut buf = [0u8; 1500];
    for round in 0..2 {
        for ip in ips {
            let _ = s.send_to(&mdns_query(*ip), (Ipv4Addr::new(224, 0, 0, 251), 5353));
            let _ = s.send_to(&nb, (*ip, 137));
        }
        let stop = if round == 0 { std::time::Instant::now() + wait / 2 } else { end };
        while std::time::Instant::now() < stop {
            let Ok((n, SocketAddr::V4(a))) = s.recv_from(&mut buf) else { continue };
            match a.port() {
                137 => {
                    if let Some(name) = parse_netbios(&buf[..n]) {
                        found(*a.ip(), name);
                    }
                }
                _ => {
                    if let Some((ip, name)) = parse_ptr(&buf[..n]) {
                        found(ip, name);
                    }
                }
            }
        }
    }
}

/// Name registered in the network's DNS server (usually the router).
pub fn dns_reverse(ip: Ipv4Addr) -> Option<String> {
    use windows::Win32::Networking::WinSock::{GetNameInfoW, NI_NAMEREQD, SOCKADDR};
    let mut a = SOCKADDR_IN { sin_family: AF_INET, ..Default::default() };
    a.sin_addr.S_un.S_addr = u32::from_ne_bytes(ip.octets());
    let mut host = [0u16; 256];
    let r = unsafe {
        GetNameInfoW(
            &a as *const _ as *const SOCKADDR,
            windows::Win32::Networking::WinSock::socklen_t(std::mem::size_of::<SOCKADDR_IN>() as i32),
            Some(&mut host),
            None,
            NI_NAMEREQD as i32,
        )
    };
    let s = super::win::from_wide(&host);
    (r == 0 && !s.is_empty()).then_some(s)
}

/// One row of the TCP table: local address and port, state and process.
struct TcpRow {
    ip: IpAddr,
    port: u16,
    state: u32,
    pid: u32,
}

/// Walks through the TCP table (IPv4 and IPv6).
fn tcp_rows(class: TCP_TABLE_CLASS, mut each: impl FnMut(TcpRow)) {
    // (family, row size, position of the state, of the local address, of the local port and of the PID)
    for (af, row, state, ip, port, pid) in [(2u32, 24usize, 0usize, 4usize, 8usize, 20usize), (23, 56, 48, 0, 20, 52)] {
        let mut size = 64u32 << 10;
        let mut buf = vec![];
        for _ in 0..4 {
            buf.resize(size as usize, 0u8);
            let r = unsafe { GetExtendedTcpTable(Some(buf.as_mut_ptr() as *mut _), &mut size, false, af, class, 0) };
            // ERROR_INSUFFICIENT_BUFFER
            if r == 122 {
                continue;
            }
            if r != 0 {
                buf.clear();
            }
            break;
        }
        let u = |o: usize| super::win::read_pod::<u32>(&buf, o);
        let address = |o: usize| -> Option<IpAddr> {
            if af == 2 {
                super::win::read_pod::<[u8; 4]>(&buf, o).map(IpAddr::from)
            } else {
                super::win::read_pod::<[u8; 16]>(&buf, o).map(IpAddr::from)
            }
        };
        for i in 0..u(0).unwrap_or(0) as usize {
            let o = 4 + i * row;
            if let (Some(st), Some(port), Some(pid), Some(ip)) =
                (u(o + state), u(o + port), u(o + pid), address(o + ip))
            {
                each(TcpRow { ip, port: (port as u16).swap_bytes(), state: st, pid });
            }
        }
    }
}

/// Established TCP connections by process.
pub fn tcp_owners() -> std::collections::HashMap<u32, u32> {
    let mut out = std::collections::HashMap::new();
    tcp_rows(TCP_TABLE_OWNER_PID_CONNECTIONS, |r| {
        // 5 = MIB_TCP_STATE_ESTAB
        if r.state == 5 {
            *out.entry(r.pid).or_insert(0) += 1;
        }
    });
    out
}

/// A program on this PC that waits for connections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listener {
    pub port: u16,
    pub pid: u32,
    /// Accepts connections from other devices, and not only from this PC.
    pub open: bool,
}

/// Everyone that waits for connections. A program that listens on IPv4 and on IPv6 counts once.
pub fn listeners() -> Vec<Listener> {
    let mut out: Vec<Listener> = vec![];
    tcp_rows(TCP_TABLE_OWNER_PID_LISTENER, |r| {
        let open = !r.ip.is_loopback();
        match out.iter_mut().find(|l| l.port == r.port && l.pid == r.pid) {
            Some(l) => l.open |= open,
            None => out.push(Listener { port: r.port, pid: r.pid, open }),
        }
    });
    out
}

/// The process on this PC that waits for connections on this port.
pub fn listener(port: u16) -> Option<u32> {
    let mut found = None;
    tcp_rows(TCP_TABLE_OWNER_PID_LISTENER, |r| {
        if r.port == port {
            found = Some(r.pid);
        }
    });
    found
}

/// Trying to connect to a closed port takes over a second on Windows; ask here first.
pub fn is_listening(port: u16) -> bool {
    listener(port).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::shake;

    /// A DNS server that answers with `reply(question)`.
    fn name_server(reply: impl Fn(&[u8]) -> Vec<Vec<u8>> + Send + 'static) -> SocketAddr {
        let s = UdpSocket::bind("127.0.0.1:0").unwrap();
        let at = s.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut buf = [0u8; 512];
            let (n, from) = s.recv_from(&mut buf).unwrap();
            for r in reply(&buf[..n]) {
                s.send_to(&r, from).unwrap();
            }
        });
        at
    }

    #[test]
    fn times_the_answer_of_a_name_server() {
        let answer = |q: &[u8], code: u8| [&q[..2], &[0x81, 0x80 | code], &q[4..]].concat();
        let ask = |s| dns_time(s, "www.example.com", Duration::from_millis(400));
        // The question goes out whole, and a loose packet before the answer doesn't count.
        let good = name_server(move |q| {
            assert!(q.ends_with(b"\x03www\x07example\x03com\0\0\x01\0\x01"));
            let mut other = answer(q, 0);
            other[0] ^= 0xFF;
            vec![other, answer(q, 0)]
        });
        assert!(ask(good).is_some_and(|ms| ms > 0.0 && ms < 400.0));
        assert!(ask(name_server(move |q| vec![answer(q, 3)])).is_some(), "a name that doesn't exist is an answer");
        assert_eq!(ask(name_server(move |q| vec![answer(q, 5)])), None, "refused");
        assert_eq!(ask(name_server(|_| vec![])), None, "nobody answered");
    }

    #[test]
    fn the_servers_that_windows_makes_up_are_left_out() {
        assert!(is_placeholder(&"fec0:0:0:ffff::1".parse().unwrap()));
        assert!(!is_placeholder(&"2606:4700:4700::1111".parse().unwrap()));
        assert!(!is_placeholder(&"1.1.1.1".parse().unwrap()));
        assert_eq!(names_of("{00000000-0000-0000-0000-00000000dead}"), Names::default());
    }

    #[test]
    fn a_port_with_a_server() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(is_listening(port));
        let all = listeners();
        let mine = all.iter().find(|l| l.port == port).expect("it's in the list");
        // Wine doesn't tell the owner.
        assert!(!mine.open && (mine.pid == std::process::id() || mine.pid == 0), "{mine:?}");
        drop(l);
        assert!(!is_listening(port));
    }

    #[test]
    fn resolves_a_literal_address() {
        assert_eq!(resolve("8.8.8.8").unwrap(), Ipv4Addr::new(8, 8, 8, 8));
    }

    /// Header with 1 answer, owner, PTR, IN, TTL, size and name.
    fn mdns_answer() -> Vec<u8> {
        let mut r = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0];
        r.extend(dns_name("7.0.168.192.in-addr.arpa"));
        let name = dns_name("Anas-Phone.local");
        r.extend([0, 12, 0, 1, 0, 0, 0, 120, 0, name.len() as u8]);
        r.extend(&name);
        r
    }

    fn netbios_answer() -> Vec<u8> {
        let mut r = vec![0u8; 12];
        r.extend(&netbios_query()[12..46]);
        r.extend([0, 0x21, 0, 1, 0, 0, 0, 0, 0, 40, 2]);
        r.extend(b"HOME           \x00\x80\x00");
        r.extend(b"LAPTOP         \x00\x04\x00");
        r
    }

    /// Any device of the network can send these.
    #[test]
    fn a_damaged_answer_of_the_network_stops_nothing() {
        for good in [mdns_answer(), netbios_answer()] {
            shake::bytes(&good, |b| drop((parse_ptr(b), parse_netbios(b))));
        }
    }

    #[test]
    fn builds_and_reads_an_mdns_answer() {
        let ip = Ipv4Addr::new(192, 168, 0, 7);
        let (q, r) = (mdns_query(ip), mdns_answer());
        assert_eq!(parse_ptr(&r), Some((ip, "Anas-Phone".into())));
        assert_eq!(parse_ptr(&q), None);
        assert_eq!(parse_ptr(&r[..20]), None);
    }

    #[test]
    fn a_name_with_a_looping_pointer_does_not_hang() {
        let mut b = vec![0u8; 12];
        b.extend([0xC0, 12]);
        assert!(read_name(&b, 12).is_none());
    }

    #[test]
    fn reads_a_netbios_name() {
        let r = netbios_answer();
        assert_eq!(parse_netbios(&r).as_deref(), Some("LAPTOP"));
        assert_eq!(parse_netbios(&r[..30]), None);
    }

    #[test]
    fn queries_do_not_fail_without_a_network() {
        let _ = adapters();
        let _ = default_adapter();
        let _ = tcp_owners();
    }
}
