//! Versão mais recente, perguntada direto às páginas oficiais. Só roda quando a pessoa pede; envia apenas o modelo.

use super::links;
use crate::core::http::fetch;
use crate::core::{ApiError, Res};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Latest {
    pub version: String,
    /// "2026-12-01".
    pub date: Option<String>,
    pub url: String,
    pub size: Option<String>,
}

fn changed(site: &str) -> ApiError {
    ApiError::new(format!("O site da {site} respondeu em um formato diferente do esperado. Use a página oficial."))
}

/* ───────────── NVIDIA ───────────── */

pub fn nvidia(name: &str, notebook: bool, win11: bool) -> Res<Latest> {
    const LOOKUP: &str = "https://www.nvidia.com/Download/API/lookupValueSearch.aspx";
    let found = products(&fetch("GET", &format!("{LOOKUP}?TypeID=3"), "", &[])?, name);
    let (series, product) = match found[..] {
        [] => return Err(ApiError::new("A NVIDIA não lista esta placa na busca de drivers. Use a página oficial.")),
        [one] => one,
        // O mesmo nome existe na linha de desktop e na de notebook.
        [first, ..] => {
            let all = values(&fetch("GET", &format!("{LOOKUP}?TypeID=2"), "", &[])?);
            let fits = |id: u32| all.iter().any(|(_, n, v)| *v == id && n.contains("Notebook") == notebook);
            found.iter().copied().find(|(series, _)| fits(*series)).unwrap_or(first)
        }
    };
    let os = if win11 { 135 } else { 57 };
    let url = format!(
        "https://gfwsl.geforce.com/services_toolkit/services/com/nvidia/services/AjaxDriverService.php\
         ?func=DriverManualLookup&psfid={series}&pfid={product}&osID={os}&languageCode=1046&beta=0&isWHQL=1\
         &dltype=-1&dch=1&upCRD=0&sort1=0&numberOfResults=1"
    );
    nvidia_reply(&fetch("GET", &url, "", &[])?).ok_or_else(|| changed("NVIDIA"))
}

/// `(série, nome, código)` de cada item da lista da NVIDIA.
fn values(xml: &str) -> Vec<(Option<u32>, String, u32)> {
    let Ok(doc) = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')) else { return vec![] };
    let list = doc.descendants().filter(|n| n.has_tag_name("LookupValue"));
    list.filter_map(|n| {
        let text = |tag| n.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).map(str::trim);
        let parent = n.attribute("ParentID").and_then(|p| p.parse().ok());
        Some((parent, text("Name")?.to_string(), text("Value")?.parse().ok()?))
    })
    .collect()
}

/// Séries e códigos com o nome exato da placa.
fn products(xml: &str, name: &str) -> Vec<(u32, u32)> {
    let plain = |s: &str| s.to_lowercase().replace("nvidia", "").split_whitespace().collect::<Vec<_>>().join(" ");
    let want = plain(name);
    values(xml).into_iter().filter(|(_, n, _)| plain(n) == want).filter_map(|(s, _, v)| Some((s?, v))).collect()
}

fn nvidia_reply(json: &str) -> Option<Latest> {
    let v: Value = serde_json::from_str(json).ok()?;
    let d = &v["IDS"][0]["downloadInfo"];
    let text = |k: &str| d[k].as_str().map(str::trim).filter(|s| !s.is_empty());
    Some(Latest {
        version: text("Version")?.into(),
        date: text("ReleaseDateTime").and_then(written_date),
        url: text("DetailsURL").filter(|u| u.starts_with("https://www.nvidia.com/")).unwrap_or(links::NVIDIA).into(),
        size: text("DownloadURLFileSize").map(|s| s.replace('.', ",")),
    })
}

/// "Tue Dec 01, 2026" ou "2026 dezembro 1".
fn written_date(s: &str) -> Option<String> {
    const PT: [&str; 12] = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
    const EN: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let s = s.to_lowercase();
    let words: Vec<&str> = s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let month = words.iter().find_map(|w| (0..12).find(|&i| w.starts_with(PT[i]) || w.starts_with(EN[i])))? + 1;
    let numbers: Vec<u32> = words.iter().filter_map(|w| w.parse().ok()).collect();
    let year = numbers.iter().find(|n| (2000..2100).contains(*n))?;
    let day = numbers.iter().find(|n| (1..=31).contains(*n))?;
    Some(format!("{year}-{month:02}-{day:02}"))
}

/* ───────────── AMD ───────────── */

pub fn amd() -> Res<Latest> {
    amd_page(&fetch("GET", links::AMD, "", &[])?).ok_or_else(|| changed("AMD"))
}

/// O instalador da página se chama "…adrenalin-edition-26.12.1-minimalsetup-261214_web.exe".
fn amd_page(html: &str) -> Option<Latest> {
    let found = html.split("adrenalin-edition-").skip(1).filter_map(|rest| {
        let version = leading_version(rest).filter(|v| v.split('.').count() == 3)?;
        let stamp = rest.split_once("setup-").and_then(|(_, r)| r.get(..6));
        let date = stamp.filter(|s| s.bytes().all(|b| b.is_ascii_digit()));
        Some((version, date.map(|d| format!("20{}-{}-{}", &d[..2], &d[2..4], &d[4..]))))
    });
    let (version, date) = found.max_by_key(|(v, _)| parts(v))?;
    Some(Latest { version, date, url: links::AMD.into(), size: None })
}

/// Placas que a AMD deixou de atualizar em 2022.
pub fn amd_retired(name: &str) -> bool {
    let n = name.to_uppercase();
    ["RADEON HD ", "(TM) HD ", " R5 ", " R7 ", " R9 ", " FURY"].iter().any(|k| format!("{n} ").contains(k))
}

/* ───────────── BIOS ───────────── */

/// Só a ASUS publica uma consulta aberta. Os outros fabricantes ficam com o link da página oficial.
pub fn asus(model: &str) -> Res<Latest> {
    let name = links::encode(model);
    let url = format!("https://www.asus.com/support/api/product.asmx/GetPDBIOS?website=global&model={name}");
    asus_reply(&fetch("GET", &url, "", &[])?, model)
}

fn asus_reply(json: &str, model: &str) -> Res<Latest> {
    let v: Value = serde_json::from_str(json).map_err(|_| changed("ASUS"))?;
    let groups = v["Result"]["Obj"].as_array().cloned().unwrap_or_default();
    let file = groups
        .iter()
        .filter(|g| g["Name"].as_str().is_some_and(|n| n.contains("BIOS")))
        .flat_map(|g| g["Files"].as_array().cloned().unwrap_or_default())
        // `IsRelease` 0 = versão de teste
        .find(|f| f["IsRelease"].as_str() != Some("0"))
        .ok_or_else(|| ApiError::new("A ASUS não encontrou este modelo na busca. Use a página oficial."))?;
    let text = |k: &str| file[k].as_str().map(str::trim).filter(|s| !s.is_empty());
    Ok(Latest {
        version: text("Version").ok_or_else(|| changed("ASUS"))?.into(),
        date: text("ReleaseDate").map(|d| d.replace('/', "-")),
        url: links::maker("asus", Some(model)).map(|l| l.url).unwrap_or_default(),
        size: text("FileSize").map(|s| s.replace('.', ",")),
    })
}

/* ───────────── Comparação ───────────── */

pub fn parts(v: &str) -> Vec<u32> {
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

fn leading_version(s: &str) -> Option<String> {
    let end = s.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(s.len());
    let v = s[..end].trim_matches('.');
    (!v.is_empty()).then(|| v.to_string())
}

/// A ASUS numera em sequência: "3645", ou "G513QM.331" em notebooks. `None` quando não dá para comparar.
pub fn bios_newer(latest: &Latest, version: &str) -> Option<bool> {
    let number = |v: &str| v.rsplit('.').next().and_then(|n| n.trim().parse::<u32>().ok());
    Some(number(&latest.version)? > number(version)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"<?xml version="1.0"?><LookupValueSearch><LookupValues>
        <LookupValue ParentID="120"><Name>GeForce RTX 3060</Name><Value>942</Value></LookupValue>
        <LookupValue ParentID="123"><Name>GeForce RTX 3060 Laptop GPU</Name><Value>940</Value></LookupValue>
        <LookupValue ParentID="101"><Name>GeForce GTX 1060</Name><Value>817</Value></LookupValue>
        <LookupValue ParentID="102"><Name>GeForce GTX 1060</Name><Value>821</Value></LookupValue>
        </LookupValues></LookupValueSearch>"#;

    #[test]
    fn acha_a_placa_na_lista_da_nvidia() {
        assert_eq!(products(LIST, "NVIDIA GeForce RTX 3060 Laptop GPU"), [(123, 940)]);
        assert_eq!(products(LIST, "NVIDIA GeForce GTX 1060").len(), 2);
        assert!(products(LIST, "NVIDIA Desconhecida").is_empty() && products("não é xml", "x").is_empty());
    }

    #[test]
    fn resposta_da_nvidia() {
        let json = r#"{ "Success" : "1", "IDS" : [{ "downloadInfo": { "Success" : "1", "ID" : "289069",
            "Version": "621.47", "ReleaseDateTime": "2026 dezembro 1", "DownloadURLFileSize": "1.04 GB",
            "DetailsURL": "https://www.nvidia.com/pt-br/drivers/details/289069/" }}]}"#;
        let l = nvidia_reply(json).unwrap();
        assert_eq!(
            (l.version.as_str(), l.date.as_deref(), l.size.as_deref()),
            ("621.47", Some("2026-12-01"), Some("1,04 GB"))
        );
        assert!(l.url.ends_with("/289069/"));
        assert_eq!(nvidia_reply(r#"{"Success":"0"}"#), None);
        assert_eq!(written_date("Tue Dec 01, 2026").as_deref(), Some("2026-12-01"));
        assert_eq!(written_date("sem data"), None);
    }

    #[test]
    fn pagina_da_amd() {
        let html = r#"<a href="https://drivers.amd.com/drivers/installer/26.20/whql/amd-software-adrenalin-edition-26.12.1-minimalsetup-261214_web.exe">
            <a href="/x/amd-software-adrenalin-edition-26.9.2-win11.exe">"#;
        let l = amd_page(html).unwrap();
        assert_eq!((l.version.as_str(), l.date.as_deref()), ("26.12.1", Some("2026-12-14")));
        assert_eq!(amd_page("<html>"), None);
        assert!(amd_retired("AMD Radeon R9 380 Series") && amd_retired("AMD Radeon HD 7700 Series"));
        assert!(!amd_retired("AMD Radeon RX 580 Series") && !amd_retired("AMD Radeon(TM) Graphics"));
    }

    #[test]
    fn bios_da_asus() {
        let a = r#"{"Result":{"Count":2,"Obj":[{"Name":"BIOS","Files":[
            {"Version":"3700","IsRelease":"0","ReleaseDate":"2026/12/01"},
            {"Version":"3645","IsRelease":"1","ReleaseDate":"2026/09/14","FileSize":"16.28 MB"}]}]},"Status":"SUCCESS"}"#;
        let l = asus_reply(a, "TUF GAMING B550-PLUS").unwrap();
        assert_eq!((l.version.as_str(), l.date.as_deref()), ("3645", Some("2026-09-14")));
        assert_eq!(bios_newer(&l, "3405"), Some(true));
        assert_eq!(bios_newer(&l, "3645"), Some(false));
        assert_eq!(bios_newer(&Latest { version: "331".into(), ..l }, "G513QM.330"), Some(true));
        assert!(asus_reply(r#"{"Result":null,"Status":"FAIL"}"#, "x").is_err());
    }
}
