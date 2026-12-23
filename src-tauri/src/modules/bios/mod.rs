//! Data about the PC that goes with the BIOS guide: what is already active, the key to enter it and the direct restart.
//! The text of the guide lives in the interface (`src/modules/bios`).

use crate::core::sys::firmware::{self, SetupKey};
use crate::core::sys::{devices, power};
use crate::core::{cpuinfo, smbios, Ctx, Res};
use crate::i18n::Key;
use serde::Serialize;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Maker {
    Intel,
    Amd,
    Other,
}

#[derive(Serialize)]
pub struct Ram {
    /// In use and nominal speed of the kit, in MT/s.
    current: u32,
    rated: u32,
    kind: Option<&'static str>,
}

#[derive(Serialize)]
pub struct Bar {
    gpu: String,
    /// `None` when Windows doesn't say.
    on: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    system: Option<String>,
    board: Option<String>,
    version: Option<String>,
    date: Option<String>,
    notebook: bool,
    cpu: String,
    maker: Maker,
    family: u32,
    model: u32,
    microcode: Option<String>,
    key: Option<SetupKey>,
    ram: Option<Ram>,
    rebar: Vec<Bar>,
    virtualization: bool,
    uefi: Option<bool>,
    secure_boot: Option<bool>,
}

pub fn info(ctx: &Arc<Ctx>, _: ()) -> Res<Info> {
    static S: OnceLock<(smbios::Smbios, cpuinfo::CpuInfo)> = OnceLock::new();
    let (s, c) = S.get_or_init(|| (smbios::read(), cpuinfo::read()));
    let notebook = s.is_portable || power::status().has_battery;
    let adapters = ctx.hub.gpus.lock().adapters.clone();
    let join = |a: &Option<String>, b: &Option<String>| match (a, b) {
        (Some(a), Some(b)) if b.starts_with(a.as_str()) => Some(b.clone()),
        (Some(a), Some(b)) => Some(format!("{a} {b}")),
        (a, b) => a.clone().or_else(|| b.clone()),
    };
    Ok(Info {
        system: join(&s.system_maker, &s.system_product),
        board: join(&s.board_maker, &s.board_product),
        version: s.bios_version.clone(),
        date: s.bios_date.clone(),
        notebook,
        cpu: c.name.clone(),
        maker: match c.vendor.as_str() {
            "GenuineIntel" => Maker::Intel,
            "AuthenticAMD" => Maker::Amd,
            _ => Maker::Other,
        },
        family: c.family,
        model: c.model,
        microcode: c.microcode.clone(),
        key: firmware::setup_key(s.system_maker.as_deref(), s.board_maker.as_deref(), notebook),
        ram: s.ram_speed().map(|(current, rated)| Ram {
            current,
            rated,
            kind: s.memory.iter().find_map(|m| m.size.and(m.kind)),
        }),
        rebar: adapters
            .iter()
            .filter(|a| !a.integrated)
            .map(|a| Bar { gpu: a.name.clone(), on: devices::resizable_bar(a) })
            .collect(),
        virtualization: c.virtualization,
        uefi: firmware::is_uefi(),
        secure_boot: firmware::secure_boot(),
    })
}

pub fn restart(ctx: &Arc<Ctx>, _: ()) -> Res<()> {
    ctx.require_admin(Key::bios_restarting)?;
    firmware::restart_to_setup()
}
