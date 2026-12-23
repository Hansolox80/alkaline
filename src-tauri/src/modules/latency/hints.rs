//! Guidance by driver. Matches the start of the file name, in lowercase.

use crate::i18n::Key;

const RULES: &[(&[&str], Key)] = &[
    (&["nvlddmkm", "nvpcf"], Key::hint_dpc_nvidia),
    (&["amdkmdag", "atikmdag", "amdkmpfd"], Key::hint_dpc_amd),
    (&["igdkmd", "igfx"], Key::hint_dpc_intel),
    (&["dxgkrnl", "dxgmms", "win32kfull", "win32kbase"], Key::hint_dpc_graphics),
    (
        &[
            "ndis", "tcpip", "netwtw", "netwbw", "rt640x64", "rtwlan", "e1", "e2", "killer", "bcmwl", "athw",
            "qcamain", "mtkwl",
        ],
        Key::hint_dpc_network,
    ),
    (
        &["storport", "stornvme", "storahci", "iastor", "iastorac", "iastorvd", "amd_raid", "rcraid"],
        Key::hint_dpc_storage,
    ),
    (&["acpi"], Key::hint_dpc_acpi),
    (&["hdaudbus", "portcls", "rtkvhd", "nahimic", "usbaudio", "ctaud", "ks"], Key::hint_dpc_audio),
    (&["usbport", "usbxhci", "usbhub", "ucx", "wdf01000", "xusb", "hidusb"], Key::hint_dpc_usb),
    (&["intelppm", "amdppm", "processr"], Key::hint_dpc_cpu),
    (&["bthport", "bthusb", "ibtusb"], Key::hint_dpc_bluetooth),
    (&["easyanticheat", "vgk", "bedaisy", "faceit"], Key::hint_dpc_anticheat),
    (&["ntoskrnl", "ntkrnlmp", "hal"], Key::hint_dpc_kernel),
];

pub fn hint(name: &str) -> Option<Key> {
    let n = name.to_lowercase();
    RULES.iter().find(|(keys, _)| keys.iter().any(|k| n.starts_with(k))).map(|(_, h)| *h)
}
