//! Other programs that control the same lights. Two on the same component make the color flicker.

use super::Source;
use crate::core::win::{process_path, ProcEntry};
use crate::i18n::Key;
use serde::Serialize;

/// Name on screen, what it controls and the processes that show the program is open.
const KNOWN: [(&str, Key, &[&str]); 18] = [
    ("SignalRGB", Key::rival_several, &["SignalRgb.exe"]),
    ("Alienware Command Center", Key::rival_alienware, &["AWCC.exe", "AWCC.Service.exe"]),
    ("Armoury Crate", Key::rival_asus, &["ArmouryCrate.exe", "LightingService.exe"]),
    ("MSI Center", Key::rival_msi, &["MSI Center.exe", "LEDKeeper2.exe", "MysticLight.exe"]),
    ("Gigabyte Control Center", Key::rival_gigabyte, &["GCC.exe", "RGBFusion.exe"]),
    ("ASRock Polychrome", Key::rival_asrock, &["AsrPolychromeRGB.exe", "AsrRGBLED.exe"]),
    ("NZXT CAM", Key::rival_nzxt, &["NZXT CAM.exe"]),
    ("Logitech G HUB", Key::rival_logitech, &["lghub.exe", "lghub_agent.exe"]),
    ("SteelSeries GG", Key::rival_steelseries, &["SteelSeriesGG.exe", "SteelSeriesEngine.exe"]),
    ("HyperX NGENUITY", Key::rival_hyperx, &["NGENUITY.exe", "HyperXNGenuity.exe"]),
    ("Cooler Master MasterPlus", Key::rival_coolermaster, &["MasterPlus.exe", "MasterPlusApp.exe"]),
    ("L-Connect 3", Key::rival_lianli, &["L-Connect 3.exe", "L-Connect-Service.exe"]),
    ("TT RGB Plus", Key::rival_thermaltake, &["TT RGB Plus.exe", "TTRGBPlus.exe"]),
    ("Predator Sense", Key::rival_acer, &["PredatorSense.exe", "NitroSense.exe"]),
    ("OMEN Gaming Hub", Key::rival_hp, &["OmenCommandCenterBackground.exe", "OMENCommandCenter.exe"]),
    ("Lenovo Vantage", Key::rival_lenovo, &["LenovoVantage.exe", "LenovoLegionToolkit.exe"]),
    ("Corsair iCUE", Key::rival_corsair, &["iCUE.exe"]),
    ("Razer Synapse", Key::rival_razer, &["RazerAppEngine.exe", "Razer Synapse 3.exe", "RazerCentral.exe"]),
];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Rival {
    name: &'static str,
    controls: Key,
    /// Executable in use, to open the program again.
    exe: Option<String>,
}

impl Rival {
    /// The ones that are also a bridge for alkaline are no longer competitors once connected.
    pub fn source(&self) -> Option<Source> {
        match self.name {
            "Corsair iCUE" => Some(Source::Icue),
            "Razer Synapse" => Some(Source::Chroma),
            _ => None,
        }
    }
}

pub fn open_now(procs: &[ProcEntry]) -> Vec<Rival> {
    let mut out = vec![];
    for (name, controls, exes) in KNOWN {
        // The first name of the list is the window of the program; the others are services without a screen.
        let Some((i, p)) = exes
            .iter()
            .enumerate()
            .find_map(|(i, e)| procs.iter().find(|p| p.name.eq_ignore_ascii_case(e)).map(|p| (i, p)))
        else {
            continue;
        };
        out.push(Rival { name, controls, exe: (i == 0).then(|| process_path(p.pid)).flatten() });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_by_the_process() {
        let p = |name: &str| ProcEntry { pid: 0, name: name.into(), ..Default::default() };
        let r = open_now(&[p("signalrgb.exe"), p("explorer.exe"), p("AWCC.Service.exe")]);
        assert_eq!(r.iter().map(|r| r.name).collect::<Vec<_>>(), ["SignalRGB", "Alienware Command Center"]);
        assert!(open_now(&[p("notepad.exe")]).is_empty());
    }
}
