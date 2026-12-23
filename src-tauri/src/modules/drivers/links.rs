//! Páginas oficiais de suporte. Nenhum endereço leva dados da pessoa: só o modelo da peça, e só quando ela clica.

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Link {
    pub label: String,
    pub url: String,
}

pub fn link(label: impl Into<String>, url: impl Into<String>) -> Link {
    Link { label: label.into(), url: url.into() }
}

pub const NVIDIA: &str = "https://www.nvidia.com/pt-br/drivers/";
pub const AMD: &str = "https://www.amd.com/en/support/download/drivers.html";
/// Assistente que detecta as peças e indica o driver.
pub const INTEL: &str = "https://www.intel.com.br/content/www/br/pt/support/detect.html";
pub const INTEL_CHIPSET: &str = "https://www.intel.com/content/www/us/en/download/19347/chipset-inf-utility.html";
pub const INTEL_WIFI: &str = "https://www.intel.com/content/www/us/en/download/19351/intel-wireless-wi-fi-drivers-for-windows-10-and-windows-11.html";
pub const INTEL_BLUETOOTH: &str = "https://www.intel.com/content/www/us/en/download/18649/intel-wireless-bluetooth-drivers-for-windows-10-and-windows-11.html";
pub const REALTEK_LAN: &str = "https://www.realtek.com/Download/List?cate_id=584";

/// Página do driver de vídeo da Intel para cada geração, com o nome que ela usa.
pub const INTEL_ARC: &str = "https://www.intel.com/content/www/us/en/download/785597/intel-arc-graphics-windows.html";
pub const INTEL_11_14: &str =
    "https://www.intel.com/content/www/us/en/download/864990/intel-11th-14th-gen-processor-graphics-windows.html";
pub const INTEL_7_10: &str =
    "https://www.intel.com/content/www/us/en/download/776137/intel-7th-10th-gen-processor-graphics-windows.html";
pub const INTEL_6: &str =
    "https://www.intel.com/content/www/us/en/download/762755/intel-6th-10th-gen-processor-graphics-windows.html";

/// `model` é o modelo da família 6 da CPU, usado para vídeo integrado.
pub fn intel_graphics(name: &str, model: u32) -> Option<&'static str> {
    if name.contains("Arc") {
        return Some(INTEL_ARC);
    }
    Some(match model {
        // Meteor, Arrow, Lunar e Panther Lake
        0xAA | 0xAC | 0xB5 | 0xBD | 0xC5 | 0xC6 | 0xCC => INTEL_ARC,
        // Tiger, Rocket, Alder e Raptor Lake, com as variantes N
        0x8C | 0x8D | 0x97 | 0x9A | 0xA7 | 0xB7 | 0xBA | 0xBE | 0xBF => INTEL_11_14,
        // Kaby, Coffee, Comet, Ice, Gemini, Jasper e Elkhart Lake
        0x7A | 0x7D | 0x7E | 0x8E | 0x96 | 0x9C | 0x9E | 0xA5 | 0xA6 => INTEL_7_10,
        0x4E | 0x5E => INTEL_6,
        _ => return None,
    })
}

/// Página de BIOS e drivers do fabricante do PC ou da placa-mãe.
pub fn maker(maker: &str, model: Option<&str>) -> Option<Link> {
    let m = maker.to_lowercase();
    let is = |names: &[&str]| names.iter().any(|n| m.contains(n));
    let on = |name: &str, url: &str| Some(link(format!("Suporte da {name}"), url));
    if is(&["alienware", "dell"]) {
        // O endereço por modelo só é previsível na linha Alienware.
        return match model.filter(|m| m.starts_with("Alienware ")).map(slug) {
            Some(s) => {
                let kind = if s.contains("aurora") || s.contains("area-51-aat") { "desktop" } else { "laptop" };
                on("Dell", &format!("https://www.dell.com/support/product-details/pt-br/product/{s}-{kind}/drivers"))
            }
            None => on("Dell", "https://www.dell.com/support/home/pt-br?app=drivers"),
        };
    }
    if is(&["asus"]) {
        return match model.map(asus_model) {
            Some(x) => {
                on("ASUS", &format!("https://www.asus.com/br/supportonly/{}/helpdesk_bios/", encode(&x.to_lowercase())))
            }
            None => on("ASUS", "https://www.asus.com/br/support/download-center/"),
        };
    }
    if is(&["micro-star", "msi"]) {
        return on("MSI", "https://www.msi.com/support/download");
    }
    if is(&["gigabyte", "aorus"]) {
        return on("Gigabyte", "https://www.gigabyte.com/br/Support/Consumer/Download");
    }
    if is(&["asrock"]) {
        return on("ASRock", "https://www.asrock.com/support/index.asp?cat=Drivers");
    }
    if is(&["hewlett", "hp"]) {
        return on("HP", "https://support.hp.com/br-pt/drivers");
    }
    if is(&["lenovo"]) {
        return on("Lenovo", "https://pcsupport.lenovo.com/br/pt/");
    }
    if is(&["acer"]) {
        return on("Acer", "https://www.acer.com/br-pt/support/drivers-and-manuals");
    }
    if is(&["samsung"]) {
        return on("Samsung", "https://www.samsung.com/br/support/computing/suporte-solucoes-para-notebooks");
    }
    if is(&["vaio"]) {
        return on("VAIO", "https://www.br.vaio.com/drivers");
    }
    if is(&["positivo"]) {
        return on("Positivo", "https://www.meupositivo.com.br/para-voce/suporte-tecnico/drivers");
    }
    if is(&["avell"]) {
        return on("Avell", "https://avell.com.br/drivers");
    }
    None
}

/// "Alienware m15 R6" vira "alienware-m15-r6".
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

/// Notebooks da ASUS vêm como "ROG Strix G513QM_G513QM": o site usa o que está depois do sublinhado.
pub fn asus_model(product: &str) -> String {
    product.rsplit('_').next().unwrap_or(product).trim().to_string()
}

/// Busca oficial da Microsoft pelo código do hardware.
pub fn catalog(hardware_id: &str) -> Link {
    link(
        "Procurar no catálogo da Microsoft",
        format!("https://www.catalog.update.microsoft.com/Search.aspx?q={}", encode(hardware_id)),
    )
}

/// Codifica um texto para uso em endereço.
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
    fn pagina_do_fabricante() {
        let u = |m: &str, p: Option<&str>| maker(m, p).map(|l| l.url).unwrap_or_default();
        assert_eq!(
            u("Alienware", Some("Alienware m15 R6")),
            "https://www.dell.com/support/product-details/pt-br/product/alienware-m15-r6-laptop/drivers"
        );
        assert!(u("Alienware", Some("Alienware Aurora R15")).contains("alienware-aurora-r15-desktop"));
        assert!(u("Dell Inc.", Some("XPS 13 9310")).ends_with("app=drivers"));
        assert!(u("ASUSTeK COMPUTER INC.", Some("TUF GAMING B550-PLUS")).contains("/tuf%20gaming%20b550-plus/"));
        assert!(u("ASUSTeK COMPUTER INC.", Some("ROG Strix G513QM_G513QM")).contains("/g513qm/"));
        assert!(u("Micro-Star International Co., Ltd.", None).contains("msi.com"));
        assert_eq!(maker("System manufacturer", None), None);
    }

    #[test]
    fn driver_de_video_da_intel() {
        assert_eq!(intel_graphics("Intel(R) UHD Graphics", 0x8D), Some(INTEL_11_14));
        assert_eq!(intel_graphics("Intel(R) Arc(TM) B580 Graphics", 0x9E), Some(INTEL_ARC));
        assert_eq!(intel_graphics("Intel(R) UHD Graphics 630", 0x9E), Some(INTEL_7_10));
        assert_eq!(intel_graphics("Intel(R) HD Graphics 4600", 0x3C), None);
    }

    #[test]
    fn codigo_do_hardware_no_endereco() {
        assert!(catalog(r"PCI\VEN_8086&DEV_A0F0").url.ends_with("q=PCI%5CVEN_8086%26DEV_A0F0"));
    }
}
