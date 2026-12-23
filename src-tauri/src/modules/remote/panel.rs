//! Servidor do painel no celular. Só mostra: nenhuma rota altera algo neste PC.
//!
//! A página não traz dados. As leituras saem por WebSocket, só para quem tem o código do QR Code e está na mesma rede.

use super::data::{self, Live};
use crate::core::httpd::{self, Reply, Request, Response};
use crate::core::ip::{self, Adapter};
use crate::core::win::now_ms;
use crate::core::{cpuinfo, fps, ApiError, Ctx, Res};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::json;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::CloseFrame;
use tungstenite::{Error, Message, WebSocket};

const PAGE: &str = include_str!("page.html");
const ICON: &[u8] = include_bytes!("../../../icons/icon.png");
/// Só o próprio endereço, sem imagens, estilos ou programas de fora.
const POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self' ws:; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
/// O código não vale mais. A página pede para ler o QR Code de novo.
const EXPIRED: u16 = 4001;
/// O painel foi desligado no PC.
const OFF: u16 = 4002;

struct Server {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

static RUN: Mutex<Option<Server>> = Mutex::new(None);
static CLIENTS: Mutex<Vec<Client>> = Mutex::new(Vec::new());

/// Um aparelho acompanhando o painel agora.
#[derive(Clone, Debug, Serialize)]
pub struct Client {
    id: u64,
    ip: String,
    device: &'static str,
    since: u64,
}

pub fn clients() -> Vec<Client> {
    CLIENTS.lock().clone()
}

/// Porta em uso, se o painel estiver ligado.
pub fn port() -> Option<u16> {
    RUN.lock().as_ref().map(|s| s.port)
}

pub fn start(ctx: &Arc<Ctx>, port: u16) -> Res<()> {
    let mut run = RUN.lock();
    if run.as_ref().is_some_and(|s| s.port == port) {
        return Ok(());
    }
    halt(run.take());
    let l = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).map_err(|e| busy(port, e))?;
    let stop = Arc::new(AtomicBool::new(false));
    let (ctx, s) = (ctx.clone(), stop.clone());
    let thread = std::thread::Builder::new().name("painel-remoto".into()).spawn(move || {
        let end = s.clone();
        // Nenhuma rota recebe dados: o corpo das requisições é recusado.
        httpd::serve(l, s, 0, move |r, s| answer(&ctx, &r, s, &end));
    })?;
    *run = Some(Server { port, stop, thread });
    Ok(())
}

pub fn stop() {
    halt(RUN.lock().take());
}

/// Espera a porta ser liberada, para poder ligar de novo na mesma.
fn halt(s: Option<Server>) {
    if let Some(s) = s {
        s.stop.store(true, Ordering::Relaxed);
        let _ = s.thread.join();
    }
}

fn busy(port: u16, e: std::io::Error) -> ApiError {
    let owner = ip::listener(port).and_then(fps::process_name);
    match (e.kind(), owner) {
        (_, Some(p)) => ApiError::new(format!("A porta {port} já está em uso por {p}. Escolha outra.")),
        (ErrorKind::AddrInUse, None) => ApiError::new(format!("A porta {port} já está em uso. Escolha outra.")),
        // Hyper-V e WSL reservam faixas inteiras de portas.
        (ErrorKind::PermissionDenied, None) => {
            ApiError::new(format!("O Windows reservou a porta {port}. Escolha outra."))
        }
        _ => ApiError::from(e).context(&format!("A porta {port} não abriu")),
    }
}

/// O endereço pertence a este PC ou a uma das redes em que ele está?
fn is_neighbor(peer: IpAddr, adapters: &[Adapter]) -> bool {
    let IpAddr::V4(p) = peer else { return false };
    p.is_loopback()
        || adapters.iter().any(|a| {
            let mask = u32::MAX.checked_shl(32 - a.prefix.min(32) as u32).unwrap_or(0);
            a.prefix > 0 && u32::from(p) & mask == u32::from(a.ip) & mask
        })
}

/// Compara sem parar no primeiro caractere diferente.
fn same_code(a: &str, b: &str) -> bool {
    !a.is_empty() && a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |x, (a, b)| x | (a ^ b)) == 0
}

fn answer(ctx: &Arc<Ctx>, r: &Request, s: &TcpStream, stop: &AtomicBool) -> Reply {
    let http = |mut x: Response| {
        x.headers.push(("Content-Security-Policy", POLICY.into()));
        x.headers.push(("Referrer-Policy", "no-referrer".into()));
        Reply::Http(x)
    };
    let Ok(peer) = s.peer_addr() else {
        return http(Response::text(400, "Requisição inválida"));
    };
    if !is_neighbor(peer.ip(), &ip::adapters()) {
        return http(Response::text(403, "O painel só atende a rede local."));
    }
    match (r.method.as_str(), r.path.as_str()) {
        ("GET", "/") => http(Response::html(PAGE)),
        ("GET", "/icon.png") => http(Response::new(200, "image/png", ICON)),
        ("GET", "/live") => match httpd::websocket(r, s) {
            Some(ws) => {
                let device = device(r.headers.get("user-agent").map_or("", String::as_str));
                let code = r.query.get("k").cloned().unwrap_or_default();
                let _ = follow(ctx, ws, stop, &code, peer.ip(), device);
                Reply::Taken
            }
            None => http(Response::text(400, "Esperado um WebSocket")),
        },
        _ => http(Response::text(404, "Não encontrado")),
    }
}

fn device(agent: &str) -> &'static str {
    [
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android"),
        ("Windows", "PC com Windows"),
        ("Macintosh", "Mac"),
        ("Linux", "PC com Linux"),
    ]
    .into_iter()
    .find(|(k, _)| agent.contains(k))
    .map_or("Navegador", |(_, v)| v)
}

/// Sai da lista de aparelhos quando a conexão termina, qualquer que seja o motivo.
struct Listed(u64);

impl Listed {
    fn new(ip: IpAddr, device: &'static str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        CLIENTS.lock().push(Client { id, ip: ip.to_string(), device, since: now_ms() });
        Self(id)
    }
}

impl Drop for Listed {
    fn drop(&mut self) {
        CLIENTS.lock().retain(|c| c.id != self.0);
    }
}

fn close(ws: &mut WebSocket<TcpStream>, code: u16) -> Result<(), Error> {
    ws.close(Some(CloseFrame { code: CloseCode::from(code), reason: "".into() }))?;
    ws.flush()
}

/// Envia uma leitura por segundo até o celular sair, o painel ser desligado ou o código mudar.
fn follow(
    ctx: &Arc<Ctx>,
    mut ws: WebSocket<TcpStream>,
    stop: &AtomicBool,
    code: &str,
    ip: IpAddr,
    device: &'static str,
) -> Result<(), Error> {
    let valid = || same_code(code, &ctx.config().remote.code);
    if !valid() {
        return close(&mut ws, EXPIRED);
    }
    let _listed = Listed::new(ip, device);
    let _steady = ctx.hub.steady();
    let feed = data::feed(ctx);
    ws.send(Message::text(hello(ctx)))?;
    let mut seen = 0;
    loop {
        if stop.load(Ordering::Relaxed) {
            return close(&mut ws, OFF);
        }
        if !valid() {
            return close(&mut ws, EXPIRED);
        }
        data::keep_fps(ctx);
        if let Some(s) = feed.next(&mut seen, Duration::from_millis(500)) {
            ws.send(Message::text(serde_json::to_string(&Live::of(&s)).unwrap_or_default()))?;
        }
        // Recebe o que chegou (fechamento ou ping) sem esperar.
        ws.get_ref().set_nonblocking(true)?;
        let got = ws.read();
        ws.get_ref().set_nonblocking(false)?;
        match got {
            Ok(_) => {}
            Err(Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
    }
}

/// Nome das peças e os dois últimos minutos, para os gráficos já nascerem preenchidos.
fn hello(ctx: &Ctx) -> String {
    let s = ctx.hub.latest();
    let history = ctx.hub.history();
    let recent = &history[history.len().saturating_sub(120)..];
    let round = |v: Option<f32>| v.map(|v| v.round() as i32);
    json!({
        "pc": std::env::var("COMPUTERNAME").unwrap_or_default(),
        "cpu": cpuinfo::read().name,
        "gpu": s.gpu().map(|g| &g.name),
        "past": recent.iter().map(|p| [round(p.cpu_load), round(p.gpu_load)]).collect::<Vec<_>>(),
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(ip: &str, prefix: u8) -> Adapter {
        Adapter {
            name: "Wi-Fi".into(),
            description: String::new(),
            kind: "wifi",
            index: 1,
            ip: ip.parse().unwrap(),
            prefix,
            gateway: None,
            mac: None,
            link_bps: 0,
        }
    }

    #[test]
    fn so_a_rede_local_entra() {
        let l = [adapter("192.168.0.10", 24), adapter("10.5.0.2", 32)];
        let ok = |ip: &str| is_neighbor(ip.parse().unwrap(), &l);
        assert!(ok("192.168.0.77") && ok("127.0.0.1"));
        assert!(!ok("192.168.1.77") && !ok("8.8.8.8") && !ok("::1") && !ok("10.5.0.3"));
        // Máscara zero não libera a internet inteira.
        assert!(!is_neighbor("8.8.8.8".parse().unwrap(), &[adapter("192.168.0.10", 0)]));
    }

    #[test]
    fn codigo_vazio_nunca_vale() {
        assert!(same_code("abc", "abc"));
        assert!(!same_code("abc", "abd") && !same_code("abc", "abcd") && !same_code("", ""));
    }

    #[test]
    fn reconhece_o_aparelho() {
        assert_eq!(device("Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X)"), "iPhone");
        assert_eq!(device("Mozilla/5.0 (Linux; Android 15; Pixel 9)"), "Android");
        assert_eq!(device("curl/8"), "Navegador");
    }
}
