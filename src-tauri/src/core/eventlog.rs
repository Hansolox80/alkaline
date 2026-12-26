//! Reads Event Viewer. The "System" and "Application" logs don't need Administrator.

use super::error::Res;
use super::win::wide;
use serde::Serialize;
use std::collections::BTreeMap;
use windows::core::PCWSTR;
use windows::Win32::System::EventLog::*;

#[derive(Clone, Debug, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub record: u64,
    pub ts: u64,
    pub provider: String,
    pub id: u32,
    pub level: u8,
    /// Named fields; the unnamed ones go in as "0", "1"...
    pub data: BTreeMap<String, String>,
}

struct Evt(EVT_HANDLE);
impl Drop for Evt {
    fn drop(&mut self) {
        unsafe {
            let _ = EvtClose(self.0);
        }
    }
}

/// Most recent events first. `xpath` follows the syntax of Event Viewer.
pub fn query(channel: &str, xpath: &str, max: usize) -> Res<Vec<Event>> {
    let (c, x) = (wide(channel), wide(xpath));
    let mut out = vec![];
    unsafe {
        let h = Evt(EvtQuery(
            None,
            PCWSTR(c.as_ptr()),
            PCWSTR(x.as_ptr()),
            EvtQueryChannelPath.0 | EvtQueryReverseDirection.0,
        )?);
        let mut batch = [0isize; 32];
        while out.len() < max {
            let mut n = 0;
            if EvtNext(h.0, &mut batch, 1000, 0, &mut n).is_err() || n == 0 {
                break;
            }
            for e in &batch[..n as usize] {
                let e = Evt(EVT_HANDLE(*e));
                if out.len() < max {
                    if let Some(ev) = render(&e).as_deref().and_then(parse) {
                        out.push(ev);
                    }
                }
            }
        }
    }
    Ok(out)
}

unsafe fn render(e: &Evt) -> Option<String> {
    let (mut used, mut props) = (0u32, 0u32);
    let _ = EvtRender(None, e.0, EvtRenderEventXml.0, 0, None, &mut used, &mut props);
    if used == 0 {
        return None;
    }
    let mut buf = vec![0u16; (used as usize).div_ceil(2)];
    EvtRender(None, e.0, EvtRenderEventXml.0, used, Some(buf.as_mut_ptr() as *mut _), &mut used, &mut props).ok()?;
    Some(super::win::from_wide(&buf))
}

pub fn parse(xml: &str) -> Option<Event> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let find = |n: &str| doc.descendants().find(|x| x.tag_name().name() == n);
    let mut data = BTreeMap::new();
    let mut anon = 0;
    if let Some(d) = find("EventData").or_else(|| find("UserData")) {
        for n in d.descendants().filter(|n| n.is_element() && n.first_element_child().is_none()) {
            let v = n.text().unwrap_or("").trim().to_string();
            let k = match (n.tag_name().name(), n.attribute("Name")) {
                (_, Some(a)) => a.to_string(),
                ("Data", None) => {
                    anon += 1;
                    (anon - 1).to_string()
                }
                (t, None) => t.to_string(),
            };
            data.insert(k, v);
        }
    }
    Some(Event {
        record: find("EventRecordID")?.text()?.parse().ok()?,
        ts: iso_to_ms(find("TimeCreated")?.attribute("SystemTime")?)?,
        provider: find("Provider")?.attribute("Name")?.to_string(),
        id: find("EventID")?.text()?.trim().parse().ok()?,
        level: find("Level").and_then(|l| l.text()).and_then(|t| t.parse().ok()).unwrap_or(0),
        data,
    })
}

/// "2024-05-01T12:34:56.1234567Z" → ms since 1970 (UTC)
pub fn iso_to_ms(s: &str) -> Option<u64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (h, mi, se) = (n(11..13)?, n(14..16)?, n(17..19)?);
    let ms: i64 = s
        .get(20..)
        .map(|f| f.chars().take_while(char::is_ascii_digit).take(3).collect::<String>())
        .filter(|f| !f.is_empty())
        .map(|f| format!("{f:0<3}").parse().unwrap_or(0))
        .unwrap_or(0);
    // Civil days algorithm (Howard Hinnant).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(((days * 24 + h) * 60 + mi) * 60_000 + se * 1000 + ms).ok()
}

/// XPath filter for providers in the last `days` days.
pub fn xpath(providers: &[(&str, &[u32])], days: u32) -> String {
    xpath_ms(providers, days as u64 * 86_400_000)
}

/// XPath filter for providers and a time window in ms.
pub fn xpath_ms(providers: &[(&str, &[u32])], ms: u64) -> String {
    let p: Vec<String> = providers
        .iter()
        .map(|(name, ids)| {
            let ids: Vec<String> = ids.iter().map(|i| format!("EventID={i}")).collect();
            if ids.is_empty() {
                format!("Provider[@Name='{name}']")
            } else {
                format!("(Provider[@Name='{name}'] and ({}))", ids.join(" or "))
            }
        })
        .collect();
    format!("*[System[({}) and TimeCreated[timediff(@SystemTime) <= {ms}]]]", p.join(" or "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::shake;

    const EVENT: &str = r#"<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='Microsoft-Windows-Kernel-Power' Guid='{x}'/><EventID>41</EventID><Level>1</Level><TimeCreated SystemTime='2024-05-01T12:34:56.1234567Z'/><EventRecordID>99</EventRecordID></System><EventData><Data Name='BugcheckCode'>159</Data><Data>loose</Data></EventData></Event>"#;

    #[test]
    fn iso_dates() {
        assert_eq!(iso_to_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(iso_to_ms("2020-02-29T12:00:00.5000000Z"), Some(1_582_977_600_500));
        assert_eq!(iso_to_ms("junk"), None);
    }

    #[test]
    fn reads_an_event() {
        let e = parse(EVENT).unwrap();
        assert_eq!((e.id, e.level, e.record), (41, 1, 99));
        assert_eq!(e.data["BugcheckCode"], "159");
        assert_eq!(e.data["0"], "loose");
        assert_eq!(e.ts % 1000, 123);
    }

    #[test]
    fn builds_the_xpath() {
        let x = xpath(&[("A", &[1, 2]), ("B", &[])], 1);
        assert_eq!(
            x,
            "*[System[((Provider[@Name='A'] and (EventID=1 or EventID=2)) or Provider[@Name='B']) and TimeCreated[timediff(@SystemTime) <= 86400000]]]"
        );
    }

    #[test]
    fn a_damaged_event_stops_nothing() {
        shake::text(EVENT, |x| drop(parse(x)));
        shake::text("2020-02-29T12:00:00.5000000Z", |s| assert!(iso_to_ms(s).is_none_or(|ms| ms < 1 << 48)));
    }
}
