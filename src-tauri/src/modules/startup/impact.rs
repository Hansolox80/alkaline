//! Impact of each program on the last startup, measured by Windows and stored in `StartupInfo`.

use crate::core::folders;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Impact {
    pub cpu_ms: f64,
    pub disk_bytes: f64,
    /// The same ranges as Task Manager: `low`, `medium` or `high`.
    pub level: &'static str,
}

/// The most recent measurement, by path in lower case. Empty without Admin.
pub fn read() -> HashMap<String, Impact> {
    latest().and_then(|p| std::fs::read(p).ok()).map(|b| parse(&decode(&b))).unwrap_or_default()
}

fn latest() -> Option<PathBuf> {
    let dir = folders::windows()?.join(r"System32\WDI\LogFiles\StartupInfo");
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")))
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
}

fn decode(b: &[u8]) -> String {
    match b {
        [0xff, 0xfe, rest @ ..] => String::from_utf16_lossy(
            &rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>(),
        ),
        _ => String::from_utf8_lossy(b).trim_start_matches('\u{feff}').to_string(),
    }
}

fn parse(xml: &str) -> HashMap<String, Impact> {
    // The declaration says UTF-16, but the text arrives already decoded.
    let body = xml.find("?>").map_or(xml, |i| &xml[i + 2..]);
    let Ok(doc) = roxmltree::Document::parse(body.trim_start()) else { return HashMap::new() };
    let mut out: HashMap<String, Impact> = HashMap::new();
    for p in doc.descendants().filter(|n| n.has_tag_name("Process")) {
        let Some(name) = p.attribute("Name") else { continue };
        let read = |tag: &str| {
            let n = p.children().find(|c| c.has_tag_name(tag))?;
            let v: f64 = n.text()?.trim().parse().ok()?;
            Some((v, n.attribute("Units").unwrap_or_default().to_lowercase()))
        };
        // Without both measurements, or in an unknown unit, there is nothing to state.
        let (Some((cpu, us)), Some((disk, bytes))) = (read("CpuUsage"), read("DiskUsage")) else { continue };
        if us != "us" || bytes != "bytes" {
            continue;
        }
        let i = out.entry(name.trim_matches('"').to_lowercase()).or_default();
        i.cpu_ms += cpu / 1000.0;
        i.disk_bytes += disk;
        i.level = level(i.cpu_ms, i.disk_bytes);
    }
    out
}

/// Ranges published by Microsoft: high above 1 s of CPU or 3 MB of disk; medium above 300 ms or 300 KB.
fn level(cpu_ms: f64, disk: f64) -> &'static str {
    const KB: f64 = 1024.0;
    if cpu_ms > 1000.0 || disk > 3.0 * KB * KB {
        "high"
    } else if cpu_ms >= 300.0 || disk >= 300.0 * KB {
        "medium"
    } else {
        "low"
    }
}

pub fn of(m: &HashMap<String, Impact>, path: &str) -> Option<Impact> {
    m.get(&path.to_lowercase()).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::shake;

    const MEASURED: &str = r#"<?xml version="1.0" encoding="UTF-16"?>
<StartupData>
  <Process Name="C:\Apps\Discord.exe" PID="10"><DiskUsage Units="bytes">1048576</DiskUsage><CpuUsage Units="us">200000</CpuUsage></Process>
  <Process Name="C:\Apps\Discord.exe" PID="11"><DiskUsage Units="bytes">0</DiskUsage><CpuUsage Units="us">900000</CpuUsage></Process>
  <Process Name="C:\Apps\light.exe" PID="12"><DiskUsage Units="bytes">1000</DiskUsage><CpuUsage Units="us">1000</CpuUsage></Process>
  <Process Name="C:\Apps\nodata.exe" PID="13"/>
</StartupData>"#;

    fn as_windows_writes(xml: &str) -> Vec<u8> {
        [0xff, 0xfe].into_iter().chain(xml.encode_utf16().flat_map(u16::to_le_bytes)).collect()
    }

    #[test]
    fn reads_the_measurement_from_windows() {
        let m = parse(&decode(&as_windows_writes(MEASURED)));
        let d = of(&m, r"c:\apps\DISCORD.exe").unwrap();
        assert_eq!((d.cpu_ms, d.level), (1100.0, "high"));
        assert_eq!(of(&m, r"C:\Apps\light.exe").unwrap().level, "low");
        assert!(of(&m, r"C:\Apps\nodata.exe").is_none());
        assert_eq!(level(10.0, 400.0 * 1024.0), "medium");
        assert!(parse("garbage").is_empty());
    }

    #[test]
    fn a_damaged_measurement_stops_nothing() {
        shake::bytes(&as_windows_writes(MEASURED), |b| drop(parse(&decode(b))));
        shake::text(MEASURED, |x| drop(parse(x)));
    }
}
