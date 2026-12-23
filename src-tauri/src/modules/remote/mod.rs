//! Painel remoto: o celular na mesma rede e um display na porta serial. Os dois nascem desligados.

mod data;
mod display;
mod panel;

use crate::core::ip::{self, Adapter};
use crate::core::rollback::Change;
use crate::core::serial::{self, Port};
use crate::core::sys::firewall::{self, Access};
use crate::core::{ApiError, Ctx, Res};
use parking_lot::Mutex;
use qrcode::{Color, EcLevel, QrCode};
use serde::{Deserialize, Serialize};
use std::fmt::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MODULE: &str = "remote";
/// Velocidades aceitas pelos microcontroladores comuns.
const BAUDS: [u32; 7] = [9_600, 19_200, 38_400, 57_600, 115_200, 230_400, 921_600];

pub fn start(ctx: &Arc<Ctx>) {
    let c = ctx.config();
    if c.remote.restore_on_start && !c.remote.code.is_empty() {
        let _ = panel::start(ctx, c.remote.port);
    }
    if c.serial.restore_on_start && !c.serial.port.is_empty() {
        display::start(ctx, &c.serial.port, c.serial.baud);
    }
}

pub fn stop() {
    panel::stop();
    display::stop();
}

/// Desenho do QR Code: caminho SVG com um quadrado por módulo.
#[derive(Serialize)]
struct Qr {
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
struct Address {
    /// Nome da conexão no Windows, como "Wi-Fi".
    name: String,
    kind: &'static str,
    url: String,
    qr: Option<Qr>,
}

/// A conexão usada para a internet vem primeiro, depois as que têm roteador.
fn ranked(mut l: Vec<Adapter>, main: Option<u32>) -> Vec<Adapter> {
    // 169.254.x.x é o endereço que o Windows inventa quando a rede não respondeu.
    l.retain(|a| !a.ip.is_link_local());
    l.sort_by_key(|a| (main != Some(a.index), a.gateway.is_none()));
    l
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Phone {
    on: bool,
    port: u16,
    restore_on_start: bool,
    addresses: Vec<Address>,
    clients: Vec<panel::Client>,
    /// `null` = o Windows não informou.
    firewall: Option<Access>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Display {
    port: String,
    baud: u32,
    restore_on_start: bool,
    ports: Vec<Port>,
    bauds: [u32; 7],
    /// `null` = desligado.
    live: Option<display::Live>,
}

#[derive(Serialize)]
pub struct Status {
    phone: Phone,
    display: Display,
}

/// Ler as regras do firewall leva alguns décimos de segundo; o resultado vale por 5 s.
fn firewall_now(port: u16, fresh: bool) -> Option<Access> {
    static LAST: Mutex<Option<(Instant, u16, Option<Access>)>> = Mutex::new(None);
    let mut g = LAST.lock();
    if let Some((t, p, a)) = *g {
        if !fresh && p == port && t.elapsed() < Duration::from_secs(5) {
            return a;
        }
    }
    let a = std::env::current_exe().ok().and_then(|e| firewall::access(&e.to_string_lossy(), port).ok());
    *g = Some((Instant::now(), port, a));
    a
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let c = ctx.config();
    let on = panel::port().is_some();
    let addresses = if on {
        ranked(ip::adapters(), ip::default_adapter().map(|a| a.index))
            .into_iter()
            .map(|a| {
                // O código vai depois do #: o navegador não o manda na requisição nem o grava em registros de servidor.
                let url = format!("http://{}:{}/#{}", a.ip, c.remote.port, c.remote.code);
                Address { name: a.name, kind: a.kind, qr: qr(&url), url }
            })
            .collect()
    } else {
        vec![]
    };
    Ok(Status {
        phone: Phone {
            on,
            port: c.remote.port,
            restore_on_start: c.remote.restore_on_start,
            addresses,
            clients: panel::clients(),
            firewall: on.then(|| firewall_now(c.remote.port, false)).flatten(),
        },
        display: Display {
            port: c.serial.port,
            baud: c.serial.baud,
            restore_on_start: c.serial.restore_on_start,
            ports: serial::ports(),
            bauds: BAUDS,
            live: display::live(),
        },
    })
}

#[derive(Deserialize)]
pub struct OnArgs {
    on: bool,
}

/// 128 bits do gerador do Windows. Vale até a pessoa pedir outro.
fn new_code() -> Res<String> {
    let mut b = [0u8; 16];
    crate::core::win::random(&mut b)?;
    Ok(b.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn enable(ctx: &Arc<Ctx>, a: OnArgs) -> Res<Status> {
    if a.on {
        let mut c = ctx.config();
        if c.remote.code.is_empty() {
            let code = new_code()?;
            c = ctx.update_config(|c| c.remote.code = code)?;
        }
        panel::start(ctx, c.remote.port)?;
    } else {
        panel::stop();
    }
    status(ctx, ())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigArgs {
    #[serde(default)]
    port: Option<u16>,
    #[serde(default)]
    restore_on_start: Option<bool>,
}

pub fn config(ctx: &Arc<Ctx>, a: ConfigArgs) -> Res<Status> {
    if let Some(port) = a.port {
        if port < 1024 {
            return Err(ApiError::invalid("Use uma porta de 1024 a 65535."));
        }
        // Com o painel ligado, a porta nova precisa funcionar antes de ser salva.
        if let Some(old) = panel::port().filter(|p| *p != port) {
            if let Err(e) = panel::start(ctx, port) {
                panel::start(ctx, old)?;
                return Err(e);
            }
        }
    }
    ctx.update_config(|c| {
        c.remote.port = a.port.unwrap_or(c.remote.port);
        c.remote.restore_on_start = a.restore_on_start.unwrap_or(c.remote.restore_on_start);
    })?;
    status(ctx, ())
}

/// Troca o código: quem tinha o antigo é desconectado e precisa ler o novo QR Code.
pub fn renew(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let code = new_code()?;
    ctx.update_config(|c| c.remote.code = code)?;
    status(ctx, ())
}

/// Cria a regra no Firewall do Windows. Aparece em "Restaurar" e pode ser desfeita.
pub fn allow(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    ctx.require_admin("Liberar o painel no Firewall do Windows")?;
    let exe = std::env::current_exe()?.to_string_lossy().into_owned();
    ctx.rollback.apply(MODULE, "Painel remoto liberado no Firewall do Windows", Change::firewall(&exe)?)?;
    firewall_now(ctx.config().remote.port, true);
    status(ctx, ())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayArgs {
    #[serde(default)]
    on: Option<bool>,
    #[serde(default)]
    port: Option<String>,
    #[serde(default)]
    baud: Option<u32>,
    #[serde(default)]
    restore_on_start: Option<bool>,
}

pub fn display(ctx: &Arc<Ctx>, a: DisplayArgs) -> Res<Status> {
    if a.port.as_ref().is_some_and(|p| serial::number(p).is_none()) {
        return Err(ApiError::invalid("Escolha uma porta COM."));
    }
    if a.baud.is_some_and(|b| !BAUDS.contains(&b)) {
        return Err(ApiError::invalid("Velocidade fora da lista."));
    }
    let c = ctx.update_config(|c| {
        c.serial.port = a.port.unwrap_or(std::mem::take(&mut c.serial.port));
        c.serial.baud = a.baud.unwrap_or(c.serial.baud);
        c.serial.restore_on_start = a.restore_on_start.unwrap_or(c.serial.restore_on_start);
    })?;
    if a.on.unwrap_or(display::live().is_some()) {
        if c.serial.port.is_empty() {
            return Err(ApiError::invalid("Escolha a porta do display antes de ligar."));
        }
        display::start(ctx, &c.serial.port, c.serial.baud);
    } else {
        display::stop();
    }
    status(ctx, ())
}

#[cfg(test)]
mod tests;
