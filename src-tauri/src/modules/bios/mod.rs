//! Dados do PC que acompanham o guia de BIOS: o que já está ativo, a tecla de entrada e o reinício direto.
//! O texto do guia fica na interface (`src/modules/bios`).

use crate::core::sys::firmware::{self, SetupKey};
use crate::core::sys::{devices, power};
use crate::core::{cpuinfo, smbios, Ctx, Res};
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
    /// Em uso e nominal do kit, em MT/s.
    current: u32,
    rated: u32,
    kind: Option<&'static str>,
}

#[derive(Serialize)]
pub struct Bar {
    gpu: String,
    /// `None` quando o Windows não informa.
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
    ctx.require_admin("Reiniciar direto na BIOS")?;
    firmware::restart_to_setup()
}
