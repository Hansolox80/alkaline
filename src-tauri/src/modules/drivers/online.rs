//! Latest version, asked directly to the official pages. It only runs when the person asks; it sends just the model.

use super::links;
use crate::core::fmt::num;
use crate::core::http::fetch;
use crate::core::{ApiError, Res};
use crate::i18n::{msg, Text};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Latest {
    pub version: String,
    /// "2026-12-01".
    pub date: Option<String>,
    pub url: String,
    pub size: Option<Text>,
}

/// "1.04 GB", with the decimal separator of the language.
fn size_text(s: &str) -> Text {
    let parts = s.split_once(' ').and_then(|(n, unit)| Some((n.parse().ok()?, n.split_once('.'), unit)));
    parts.map_or_else(
        || Text::plain(s),
        |(v, dot, unit)| msg::value_unit(num(v, dot.map_or(0, |(_, frac)| frac.len() as u8)), unit),
    )
}

fn changed(site: &str) -> ApiError {
    ApiError::new(msg::drivers_changed(site))
}

/* ───────────── NVIDIA ───────────── */

pub fn nvidia(name: &str, notebook: bool, win11: bool) -> Res<Latest> {
    const LOOKUP: &str = "https://www.nvidia.com/Download/API/lookupValueSearch.aspx";
    let found = products(&fetch("GET", &format!("{LOOKUP}?TypeID=3"), "", &[])?, name);
    let (series, product) = match found[..] {
        [] => return Err(ApiError::new(msg::drivers_nvidia_unlisted())),
        [one] => one,
        // The same name exists in the desktop line and in the laptop line.
        [first, ..] => {
            let all = values(&fetch("GET", &format!("{LOOKUP}?TypeID=2"), "", &[])?);
            let fits = |id: u32| all.iter().any(|(_, n, v)| *v == id && n.contains("Notebook") == notebook);
            found.iter().copied().find(|(series, _)| fits(*series)).unwrap_or(first)
        }
    };
    let os = if win11 { 135 } else { 57 };
    let language = links::local(1033, 1046);
    let url = format!(
        "https://gfwsl.geforce.com/services_toolkit/services/com/nvidia/services/AjaxDriverService.php\
         ?func=DriverManualLookup&psfid={series}&pfid={product}&osID={os}&languageCode={language}&beta=0&isWHQL=1\
         &dltype=-1&dch=1&upCRD=0&sort1=0&numberOfResults=1"
    );
    nvidia_reply(&fetch("GET", &url, "", &[])?).ok_or_else(|| changed("NVIDIA"))
}

/// `(series, name, code)` of each item in NVIDIA's list.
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

/// Series and codes with the exact name of the card.
fn products(xml: &str, name: &str) -> Vec<(u32, u32)> {
    let plain = |s: &str| s.to_lowercase().replace("nvidia", "").split_whitespace().collect::<Vec<_>>().join(" ");
    let want = plain(name);
    values(xml).into_iter().filter(|(_, n, _)| plain(n) == want).filter_map(|(s, _, v)| Some((s?, v))).collect()
}

fn nvidia_reply(json: &str) -> Option<Latest> {
    let v: Value = serde_json::from_str(json).ok()?;
    let d = &v["IDS"][0]["downloadInfo"];
    let text = |k: &str| d[k].as_str().map(str::trim).filter(|s| !s.is_empty());
    let page = text("DetailsURL").filter(|u| u.starts_with("https://www.nvidia.com/"));
    Some(Latest {
        version: text("Version")?.into(),
        date: text("ReleaseDateTime").and_then(written_date),
        url: page.map_or_else(|| links::nvidia().into(), String::from),
        size: text("DownloadURLFileSize").map(size_text),
    })
}

/// "Tue Dec 01, 2026", or the month in Portuguese when the query asks for it.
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

/// The installer on the page is called "…adrenalin-edition-26.12.1-minimalsetup-261214_web.exe".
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

/// Cards that AMD stopped updating in 2022.
pub fn amd_retired(name: &str) -> bool {
    let n = name.to_uppercase();
    ["RADEON HD ", "(TM) HD ", " R5 ", " R7 ", " R9 ", " FURY"].iter().any(|k| format!("{n} ").contains(k))
}

/* ───────────── BIOS ───────────── */

/// Only ASUS publishes an open query. The other makers get the link to the official page.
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
        // `IsRelease` 0 = test version
        .find(|f| f["IsRelease"].as_str() != Some("0"))
        .ok_or_else(|| ApiError::new(msg::drivers_asus_unlisted()))?;
    let text = |k: &str| file[k].as_str().map(str::trim).filter(|s| !s.is_empty());
    Ok(Latest {
        version: text("Version").ok_or_else(|| changed("ASUS"))?.into(),
        date: text("ReleaseDate").map(|d| d.replace('/', "-")),
        url: links::maker("asus", Some(model)).map(|l| l.url).unwrap_or_default(),
        size: text("FileSize").map(size_text),
    })
}

/* ───────────── Comparison ───────────── */

pub fn parts(v: &str) -> Vec<u32> {
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

fn leading_version(s: &str) -> Option<String> {
    let end = s.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(s.len());
    let v = s[..end].trim_matches('.');
    (!v.is_empty()).then(|| v.to_string())
}

/// ASUS numbers them in sequence: "3645", or "G513QM.331" on laptops. `None` when they can't be compared.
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
    fn finds_the_card_in_the_nvidia_list() {
        assert_eq!(products(LIST, "NVIDIA GeForce RTX 3060 Laptop GPU"), [(123, 940)]);
        assert_eq!(products(LIST, "NVIDIA GeForce GTX 1060").len(), 2);
        assert!(products(LIST, "NVIDIA Unknown").is_empty() && products("not xml", "x").is_empty());
    }

    #[test]
    fn nvidia_answer() {
        let json = r#"{ "Success" : "1", "IDS" : [{ "downloadInfo": { "Success" : "1", "ID" : "289069",
            "Version": "621.47", "ReleaseDateTime": "2026 dezembro 1", "DownloadURLFileSize": "1.04 GB",
            "DetailsURL": "https://www.nvidia.com/pt-br/drivers/details/289069/" }}]}"#;
        let l = nvidia_reply(json).unwrap();
        assert_eq!(
            (l.version.as_str(), l.date.as_deref(), l.size.map(|s| s.to_string()).as_deref()),
            ("621.47", Some("2026-12-01"), Some("1.04 GB"))
        );
        assert!(l.url.ends_with("/289069/"));
        assert_eq!(nvidia_reply(r#"{"Success":"0"}"#), None);
        assert_eq!(written_date("Tue Dec 01, 2026").as_deref(), Some("2026-12-01"));
        assert_eq!(written_date("no date"), None);
    }

    #[test]
    fn amd_page_versions() {
        let html = r#"<a href="https://drivers.amd.com/drivers/installer/26.20/whql/amd-software-adrenalin-edition-26.12.1-minimalsetup-261214_web.exe">
            <a href="/x/amd-software-adrenalin-edition-26.9.2-win11.exe">"#;
        let l = amd_page(html).unwrap();
        assert_eq!((l.version.as_str(), l.date.as_deref()), ("26.12.1", Some("2026-12-14")));
        assert_eq!(amd_page("<html>"), None);
        assert!(amd_retired("AMD Radeon R9 380 Series") && amd_retired("AMD Radeon HD 7700 Series"));
        assert!(!amd_retired("AMD Radeon RX 580 Series") && !amd_retired("AMD Radeon(TM) Graphics"));
    }

    #[test]
    fn asus_bios() {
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
