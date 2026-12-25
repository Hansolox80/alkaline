//! Remote dashboard: the phone on the same network and a display on the serial port. Both start turned off.

mod data;
mod display;
mod panel;

use crate::core::lan::{self, Address};
use crate::core::rollback::Change;
use crate::core::serial::{self, Port};
use crate::core::sys::firewall::Access;
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::msg;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const MODULE: &str = "remote";
/// Speeds accepted by common microcontrollers.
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Phone {
    on: bool,
    port: u16,
    restore_on_start: bool,
    addresses: Vec<Address>,
    clients: Vec<panel::Client>,
    /// `null` = Windows didn't say.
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
    /// `null` = off.
    live: Option<display::Live>,
}

#[derive(Serialize)]
pub struct Status {
    phone: Phone,
    display: Display,
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let c = ctx.config();
    let on = panel::port().is_some();
    let addresses = if on { lan::addresses(c.remote.port, &c.remote.code) } else { vec![] };
    Ok(Status {
        phone: Phone {
            on,
            port: c.remote.port,
            restore_on_start: c.remote.restore_on_start,
            addresses,
            clients: panel::clients(),
            firewall: on.then(|| lan::firewall_now(c.remote.port, false)).flatten(),
        },
        display: Display {
            port: c.serial.port.clone(),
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

pub fn enable(ctx: &Arc<Ctx>, a: OnArgs) -> Res<Status> {
    if a.on {
        let c = ctx.config();
        if c.remote.code.is_empty() {
            let code = lan::new_code()?;
            ctx.update_config(|c| c.remote.code = code)?;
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
            return Err(ApiError::invalid(msg::remote_bad_port()));
        }
        // With the dashboard on, the new port has to work before it's saved.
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

/// Changes the code: whoever had the old one is disconnected and has to scan the new QR code.
pub fn renew(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let code = lan::new_code()?;
    ctx.update_config(|c| c.remote.code = code)?;
    status(ctx, ())
}

/// Creates the rule in Windows Firewall. It shows up in "Restore" and can be undone.
pub fn allow(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    ctx.require_admin(msg::remote_firewall_admin())?;
    let exe = std::env::current_exe()?.to_string_lossy().into_owned();
    ctx.rollback.apply(MODULE, msg::remote_firewall(), Change::firewall(&exe)?)?;
    lan::firewall_now(ctx.config().remote.port, true);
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
        return Err(ApiError::invalid(msg::remote_no_com()));
    }
    if a.baud.is_some_and(|b| !BAUDS.contains(&b)) {
        return Err(ApiError::invalid(msg::remote_bad_baud()));
    }
    let c = ctx.update_config(|c| {
        c.serial.port = a.port.unwrap_or(std::mem::take(&mut c.serial.port));
        c.serial.baud = a.baud.unwrap_or(c.serial.baud);
        c.serial.restore_on_start = a.restore_on_start.unwrap_or(c.serial.restore_on_start);
    })?;
    if a.on.unwrap_or(display::live().is_some()) {
        if c.serial.port.is_empty() {
            return Err(ApiError::invalid(msg::remote_no_display()));
        }
        display::start(ctx, &c.serial.port, c.serial.baud);
    } else {
        display::stop();
    }
    status(ctx, ())
}

#[cfg(test)]
mod tests;
