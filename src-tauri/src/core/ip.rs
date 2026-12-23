//! Consultas de rede de baixo nível: adaptadores, rota padrão, ping, ARP e nomes na rede local.

use super::error::{ApiError, Res};
use super::win::{pwstr, qpc, qpc_freq};
use serde::Serialize;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN, SOCKADDR_INET, SOCKET_ADDRESS};

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Adapter {
    pub name: String,
    pub description: String,
    /// "wifi", "ethernet", "mobile", "vpn" ou "other"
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

/// Adaptadores ligados com IPv4, exceto o loopback.
pub fn adapters() -> Vec<Adapter> {
    let mut size = 32 << 10;
    let mut buf: Vec<u64> = vec![];
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut out = vec![];
    unsafe {
        loop {
            buf.resize((size as usize).div_ceil(8), 0);
            let first = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
            match GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(first), &mut size) {
                0 => break,
                // ERROR_BUFFER_OVERFLOW
                111 => continue,
                _ => return out,
            }
        }
        let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while let Some(a) = p.as_ref() {
            p = a.Next;
            if a.OperStatus != IfOperStatusUp || a.IfType == 24 {
                continue;
            }
            let Some(u) = a.FirstUnicastAddress.as_ref() else { continue };
            let Some(ip) = ipv4(&u.Address) else { continue };
            let mac = &a.PhysicalAddress[..(a.PhysicalAddressLength as usize).min(8)];
            out.push(Adapter {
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
        }
    }
    out
}

/// Adaptador que o Windows usa para chegar à internet.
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

/// Resolve um nome com prazo. O resolvedor do Windows pode travar por muitos segundos sem rede.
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
    rx.recv_timeout(Duration::from_secs(5))
        .ok()
        .flatten()
        .ok_or_else(|| ApiError::new(format!("O endereço {host} não foi encontrado. Confira se está escrito certo.")))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Echo {
    Reply(f64),
    /// Um roteador do caminho respondeu porque o pacote atingiu o limite de saltos.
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

/// Ping ICMP pela API do Windows, que não exige Admin.
pub struct Pinger(HANDLE);

// SAFETY: o handle só é usado pela thread dona do Pinger.
unsafe impl Send for Pinger {}

impl Pinger {
    pub fn new() -> Res<Self> {
        Ok(Self(unsafe { IcmpCreateFile() }?))
    }

    pub fn ping(&self, to: Ipv4Addr, ttl: u8, timeout_ms: u32) -> Echo {
        let data = [0x61u8; 32];
        let opt = IP_OPTION_INFORMATION { Ttl: ttl, ..Default::default() };
        // u64 garante o alinhamento de ICMP_ECHO_REPLY.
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
            // O Windows arredonda para milissegundos inteiros; o relógio próprio dá as frações.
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

/// Tempo do aperto de mão TCP, para servidores que ignoram ping.
pub fn tcp_ping(to: Ipv4Addr, port: u16, timeout: Duration) -> Echo {
    let t = qpc();
    match TcpStream::connect_timeout(&SocketAddr::from((to, port)), timeout) {
        Ok(_) => Echo::Reply((qpc() - t) as f64 * 1000.0 / qpc_freq() as f64),
        // Porta fechada também é uma resposta do servidor.
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            Echo::Reply((qpc() - t) as f64 * 1000.0 / qpc_freq() as f64)
        }
        Err(_) => Echo::Lost,
    }
}

/// Endereço físico de um vizinho da rede local. Bloqueia cerca de 3 s quando ninguém responde.
pub fn arp(ip: Ipv4Addr, src: Ipv4Addr) -> Option<[u8; 6]> {
    let mut mac = [0u8; 8];
    let mut len = 8u32;
    let n = |i: Ipv4Addr| u32::from_ne_bytes(i.octets());
    let r = unsafe { SendARP(n(ip), n(src), mac.as_mut_ptr() as *mut _, &mut len) };
    (r == 0 && len == 6 && mac[..6] != [0; 6]).then(|| mac[..6].try_into().unwrap())
}

/* ───────────── Nomes na rede local ───────────── */

fn dns_name(name: &str) -> Vec<u8> {
    let mut v = vec![];
    for l in name.split('.').filter(|l| !l.is_empty()) {
        v.push(l.len().min(63) as u8);
        v.extend(&l.as_bytes()[..l.len().min(63)]);
    }
    v.push(0);
    v
}

/// Lê um nome DNS com ponteiros de compressão. Devolve o nome e onde ele termina.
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

/// Pergunta mDNS "qual é o nome deste IP?", com resposta direta para quem perguntou.
fn mdns_query(ip: Ipv4Addr) -> Vec<u8> {
    let mut q = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    q.extend(dns_name(&arpa(ip)));
    // PTR, classe IN com o bit de resposta unicast
    q.extend([0, 12, 0x80, 1]);
    q
}

/// Nome contido em uma resposta PTR.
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

/// Consulta de estado do nó NetBIOS, respondida por PCs Windows, NAS e impressoras.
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

/// Pergunta os nomes de vários aparelhos ao mesmo tempo por mDNS e NetBIOS.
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

/// Nome registrado no servidor DNS da rede (em geral, o roteador).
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

/// Percorre a tabela TCP (IPv4 e IPv6): porta local, estado e processo de cada linha.
fn tcp_rows(class: TCP_TABLE_CLASS, mut each: impl FnMut(u16, u32, u32)) {
    // (família, tamanho da linha, posição do estado, da porta local e do PID)
    for (af, row, state, port, pid) in [(2u32, 24usize, 0usize, 8usize, 20usize), (23, 56, 48, 20, 52)] {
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
        for i in 0..u(0).unwrap_or(0) as usize {
            let o = 4 + i * row;
            if let (Some(st), Some(port), Some(p)) = (u(o + state), u(o + port), u(o + pid)) {
                each((port as u16).swap_bytes(), st, p);
            }
        }
    }
}

/// Conexões TCP estabelecidas por processo.
pub fn tcp_owners() -> std::collections::HashMap<u32, u32> {
    let mut out = std::collections::HashMap::new();
    tcp_rows(TCP_TABLE_OWNER_PID_CONNECTIONS, |_, state, pid| {
        // 5 = MIB_TCP_STATE_ESTAB
        if state == 5 {
            *out.entry(pid).or_insert(0) += 1;
        }
    });
    out
}

/// O processo deste PC que espera conexões nesta porta.
pub fn listener(port: u16) -> Option<u32> {
    let mut found = None;
    tcp_rows(TCP_TABLE_OWNER_PID_LISTENER, |p, _, pid| {
        if p == port {
            found = Some(pid);
        }
    });
    found
}

/// Tentar conectar em uma porta fechada custa mais de um segundo no Windows; pergunte aqui antes.
pub fn is_listening(port: u16) -> bool {
    listener(port).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porta_com_servidor() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(is_listening(port));
        drop(l);
        assert!(!is_listening(port));
    }

    #[test]
    fn resolve_endereco_literal() {
        assert_eq!(resolve("8.8.8.8").unwrap(), Ipv4Addr::new(8, 8, 8, 8));
    }

    #[test]
    fn monta_e_le_resposta_mdns() {
        let ip = Ipv4Addr::new(192, 168, 0, 7);
        let q = mdns_query(ip);
        // Resposta: cabeçalho com 1 resposta, dono, PTR, IN, TTL, tamanho e nome.
        let mut r = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0];
        r.extend(dns_name("7.0.168.192.in-addr.arpa"));
        let name = dns_name("Celular-da-Ana.local");
        r.extend([0, 12, 0, 1, 0, 0, 0, 120, 0, name.len() as u8]);
        r.extend(&name);
        assert_eq!(parse_ptr(&r), Some((ip, "Celular-da-Ana".into())));
        assert_eq!(parse_ptr(&q), None);
        assert_eq!(parse_ptr(&r[..20]), None);
    }

    #[test]
    fn nome_com_ponteiro_em_laco_nao_trava() {
        let mut b = vec![0u8; 12];
        b.extend([0xC0, 12]);
        assert!(read_name(&b, 12).is_none());
    }

    #[test]
    fn le_nome_netbios() {
        let mut r = vec![0u8; 12];
        r.extend(&netbios_query()[12..46]);
        r.extend([0, 0x21, 0, 1, 0, 0, 0, 0, 0, 40, 2]);
        r.extend(b"CASA           \x00\x80\x00");
        r.extend(b"NOTEBOOK       \x00\x04\x00");
        assert_eq!(parse_netbios(&r).as_deref(), Some("NOTEBOOK"));
        assert_eq!(parse_netbios(&r[..30]), None);
    }

    #[test]
    fn consultas_nao_falham_sem_rede() {
        let _ = adapters();
        let _ = default_adapter();
        let _ = tcp_owners();
    }
}
