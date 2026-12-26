//! Official support pages. No address carries anything about the person: only the model of the part, and only when they
//! click.

use crate::i18n::{self, msg, Lang, Text};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Link {
    pub label: Text,
    pub url: String,
}

pub fn link(label: impl Into<Text>, url: impl Into<String>) -> Link {
    Link { label: label.into(), url: url.into() }
}

/// The page in the language of the interface.
pub fn local<T>(en: T, pt: T) -> T {
    match i18n::lang() {
        Lang::En => en,
        Lang::PtBr => pt,
    }
}

pub fn nvidia() -> &'static str {
    local("https://www.nvidia.com/en-us/drivers/", "https://www.nvidia.com/pt-br/drivers/")
}

/// Assistant that detects the parts and points to the driver.
pub fn intel() -> &'static str {
    local(
        "https://www.intel.com/content/www/us/en/support/detect.html",
        "https://www.intel.com.br/content/www/br/pt/support/detect.html",
    )
}

pub const AMD: &str = "https://www.amd.com/en/support/download/drivers.html";
/// Page of one of the Polaris cards. All of them, and the Vega ones, share a package that AMD updates less often.
pub const AMD_POLARIS_VEGA: &str = "https://www.amd.com/en/support/downloads/drivers.html/graphics/radeon-600-500-400/radeon-rx-500-series/radeon-rx-580.html";
pub const INTEL_CHIPSET: &str = "https://www.intel.com/content/www/us/en/download/19347/chipset-inf-utility.html";
pub const INTEL_WIFI: &str = "https://www.intel.com/content/www/us/en/download/19351/intel-wireless-wi-fi-drivers-for-windows-10-and-windows-11.html";
pub const INTEL_BLUETOOTH: &str = "https://www.intel.com/content/www/us/en/download/18649/intel-wireless-bluetooth-drivers-for-windows-10-and-windows-11.html";
pub const REALTEK_LAN: &str = "https://www.realtek.com/Download/List?cate_id=584";

/// Intel's graphics driver page for each generation, with the name it uses.
pub const INTEL_ARC: &str = "https://www.intel.com/content/www/us/en/download/785597/intel-arc-graphics-windows.html";
pub const INTEL_11_14: &str =
    "https://www.intel.com/content/www/us/en/download/864990/intel-11th-14th-gen-processor-graphics-windows.html";
pub const INTEL_7_10: &str =
    "https://www.intel.com/content/www/us/en/download/776137/intel-7th-10th-gen-processor-graphics-windows.html";
pub const INTEL_6: &str =
    "https://www.intel.com/content/www/us/en/download/762755/intel-6th-10th-gen-processor-graphics-windows.html";

/// `model` is the family 6 model of the CPU, used for integrated graphics.
pub fn intel_graphics(name: &str, model: u32) -> Option<&'static str> {
    if name.contains("Arc") {
        return Some(INTEL_ARC);
    }
    Some(match model {
        // Meteor, Arrow, Lunar and Panther Lake
        0xAA | 0xAC | 0xB5 | 0xBD | 0xC5 | 0xC6 | 0xCC => INTEL_ARC,
        // Tiger, Rocket, Alder and Raptor Lake, with the N variants
        0x8C | 0x8D | 0x97 | 0x9A | 0xA7 | 0xB7 | 0xBA | 0xBE | 0xBF => INTEL_11_14,
        // Kaby, Coffee, Comet, Ice, Gemini, Jasper and Elkhart Lake
        0x7A | 0x7D | 0x7E | 0x8E | 0x96 | 0x9C | 0x9E | 0xA5 | 0xA6 => INTEL_7_10,
        0x4E | 0x5E => INTEL_6,
        _ => return None,
    })
}

/// BIOS and drivers page of the maker of the PC or of the motherboard.
pub fn maker(maker: &str, model: Option<&str>) -> Option<Link> {
    let m = maker.to_lowercase();
    let is = |names: &[&str]| names.iter().any(|n| m.contains(n));
    let on = |name: &str, url: &str| Some(link(msg::link_support(name), url));
    if is(&["alienware", "dell"]) {
        let lang = local("en-us", "pt-br");
        // The address by model is only predictable in the Alienware line.
        return match model.filter(|m| m.starts_with("Alienware ")).map(slug) {
            Some(s) => {
                let kind = if s.contains("aurora") || s.contains("area-51-aat") { "desktop" } else { "laptop" };
                on("Dell", &format!("https://www.dell.com/support/product-details/{lang}/product/{s}-{kind}/drivers"))
            }
            None => on("Dell", &format!("https://www.dell.com/support/home/{lang}?app=drivers")),
        };
    }
    if is(&["asus"]) {
        let site = local("https://www.asus.com", "https://www.asus.com/br");
        return match model.map(asus_model) {
            Some(x) => on("ASUS", &format!("{site}/supportonly/{}/helpdesk_bios/", encode(&x.to_lowercase()))),
            None => on("ASUS", &format!("{site}/support/download-center/")),
        };
    }
    if is(&["micro-star", "msi"]) {
        return on("MSI", "https://www.msi.com/support/download");
    }
    if is(&["gigabyte", "aorus"]) {
        return on(
            "Gigabyte",
            local(
                "https://www.gigabyte.com/Support/Consumer/Download",
                "https://www.gigabyte.com/br/Support/Consumer/Download",
            ),
        );
    }
    if is(&["asrock"]) {
        return on("ASRock", "https://www.asrock.com/support/index.asp?cat=Drivers");
    }
    if is(&["hewlett", "hp"]) {
        return on("HP", local("https://support.hp.com/us-en/drivers", "https://support.hp.com/br-pt/drivers"));
    }
    if is(&["lenovo"]) {
        return on("Lenovo", local("https://pcsupport.lenovo.com/us/en/", "https://pcsupport.lenovo.com/br/pt/"));
    }
    if is(&["acer"]) {
        return on(
            "Acer",
            local(
                "https://www.acer.com/us-en/support/drivers-and-manuals",
                "https://www.acer.com/br-pt/support/drivers-and-manuals",
            ),
        );
    }
    if is(&["samsung"]) {
        return on(
            "Samsung",
            local(
                "https://www.samsung.com/ca/support/computing/samsung-laptop-update/",
                "https://www.samsung.com/br/support/computing/suporte-solucoes-para-notebooks",
            ),
        );
    }
    if is(&["vaio"]) {
        return on("VAIO", local("https://us.vaio.com/pages/software-drivers", "https://www.br.vaio.com/drivers"));
    }
    if is(&["positivo"]) {
        return on("Positivo", "https://www.meupositivo.com.br/para-voce/suporte-tecnico/drivers");
    }
    if is(&["avell"]) {
        return on("Avell", "https://avell.com.br/drivers");
    }
    None
}

/// "Alienware m15 R6" becomes "alienware-m15-r6".
fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// ASUS laptops come as "ROG Strix G513QM_G513QM": the website uses what comes after the underscore.
pub fn asus_model(product: &str) -> String {
    product.rsplit('_').next().unwrap_or(product).trim().to_string()
}

/// Microsoft's official search by hardware code.
pub fn catalog(hardware_id: &str) -> Link {
    link(msg::link_catalog(), format!("https://www.catalog.update.microsoft.com/Search.aspx?q={}", encode(hardware_id)))
}

/// Encodes a text for use in an address.
pub fn encode(s: &str) -> String {
    s.bytes().fold(String::new(), |mut o, b| {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            _ => o.push_str(&format!("%{b:02X}")),
        }
        o
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_of_the_maker() {
        let u = |m: &str, p: Option<&str>| maker(m, p).map(|l| l.url).unwrap_or_default();
        assert_eq!(
            u("Alienware", Some("Alienware m15 R6")),
            "https://www.dell.com/support/product-details/en-us/product/alienware-m15-r6-laptop/drivers"
        );
        assert!(u("Alienware", Some("Alienware Aurora R15")).contains("alienware-aurora-r15-desktop"));
        assert!(u("Dell Inc.", Some("XPS 13 9310")).ends_with("app=drivers"));
        assert!(u("ASUSTeK COMPUTER INC.", Some("TUF GAMING B550-PLUS")).contains("/tuf%20gaming%20b550-plus/"));
        assert!(u("ASUSTeK COMPUTER INC.", Some("ROG Strix G513QM_G513QM")).contains("/g513qm/"));
        assert!(u("Micro-Star International Co., Ltd.", None).contains("msi.com"));
        assert_eq!(maker("System manufacturer", None), None);
    }

    #[test]
    fn intel_graphics_driver() {
        assert_eq!(intel_graphics("Intel(R) UHD Graphics", 0x8D), Some(INTEL_11_14));
        assert_eq!(intel_graphics("Intel(R) Arc(TM) B580 Graphics", 0x9E), Some(INTEL_ARC));
        assert_eq!(intel_graphics("Intel(R) UHD Graphics 630", 0x9E), Some(INTEL_7_10));
        assert_eq!(intel_graphics("Intel(R) HD Graphics 4600", 0x3C), None);
    }

    #[test]
    fn hardware_code_in_the_address() {
        assert!(catalog(r"PCI\VEN_8086&DEV_A0F0").url.ends_with("q=PCI%5CVEN_8086%26DEV_A0F0"));
    }
}
