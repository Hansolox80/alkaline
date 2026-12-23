//! Outros programas que controlam as mesmas luzes. Dois no mesmo componente fazem a cor piscar.

use super::Source;
use crate::core::win::{process_path, ProcEntry};
use serde::Serialize;

/// Nome na tela, o que controla e os processos que indicam o programa aberto.
const KNOWN: [(&str, &str, &[&str]); 18] = [
    ("SignalRGB", "vários componentes", &["SignalRgb.exe"]),
    ("Alienware Command Center", "luzes da Alienware e da Dell", &["AWCC.exe", "AWCC.Service.exe"]),
    ("Armoury Crate", "componentes ASUS Aura", &["ArmouryCrate.exe", "LightingService.exe"]),
    ("MSI Center", "componentes MSI Mystic Light", &["MSI Center.exe", "LEDKeeper2.exe", "MysticLight.exe"]),
    ("Gigabyte Control Center", "componentes RGB Fusion", &["GCC.exe", "RGBFusion.exe"]),
    ("ASRock Polychrome", "componentes ASRock", &["AsrPolychromeRGB.exe", "AsrRGBLED.exe"]),
    ("NZXT CAM", "componentes NZXT", &["NZXT CAM.exe"]),
    ("Logitech G HUB", "periféricos Logitech", &["lghub.exe", "lghub_agent.exe"]),
    ("SteelSeries GG", "periféricos SteelSeries", &["SteelSeriesGG.exe", "SteelSeriesEngine.exe"]),
    ("HyperX NGENUITY", "periféricos HyperX", &["NGENUITY.exe", "HyperXNGenuity.exe"]),
    ("Cooler Master MasterPlus", "componentes Cooler Master", &["MasterPlus.exe", "MasterPlusApp.exe"]),
    ("L-Connect 3", "ventoinhas Lian Li", &["L-Connect 3.exe", "L-Connect-Service.exe"]),
    ("TT RGB Plus", "componentes Thermaltake", &["TT RGB Plus.exe", "TTRGBPlus.exe"]),
    ("Predator Sense", "luzes de notebooks Acer", &["PredatorSense.exe", "NitroSense.exe"]),
    ("OMEN Gaming Hub", "luzes de notebooks HP", &["OmenCommandCenterBackground.exe", "OMENCommandCenter.exe"]),
    ("Lenovo Vantage", "luzes de notebooks Lenovo", &["LenovoVantage.exe", "LenovoLegionToolkit.exe"]),
    ("Corsair iCUE", "componentes Corsair", &["iCUE.exe"]),
    ("Razer Synapse", "aparelhos Razer", &["RazerAppEngine.exe", "Razer Synapse 3.exe", "RazerCentral.exe"]),
];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Rival {
    name: &'static str,
    controls: &'static str,
    /// Executável em uso, para abrir o programa outra vez.
    exe: Option<String>,
}

impl Rival {
    /// Os que também são ponte para o alkaline deixam de ser concorrentes quando conectados.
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
        // O primeiro nome da lista é a janela do programa; os outros são serviços sem tela.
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
    fn reconhece_pelo_processo() {
        let p = |name: &str| ProcEntry { pid: 0, name: name.into(), ..Default::default() };
        let r = open_now(&[p("signalrgb.exe"), p("explorer.exe"), p("AWCC.Service.exe")]);
        assert_eq!(r.iter().map(|r| r.name).collect::<Vec<_>>(), ["SignalRGB", "Alienware Command Center"]);
        assert!(open_now(&[p("notepad.exe")]).is_empty());
    }
}
