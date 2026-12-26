//! Numbers for the texts written by the backend. They are formatted only when shown, in the current language and unit.

use crate::i18n::{lang, temp_unit, Lang, TempUnit};
use serde::{Deserialize, Serialize};
use std::fmt;

/// A number and how many decimal places it shows.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Num(pub f64, pub u8);

/// A size in base 1024, as File Explorer shows it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Size(pub u64);

/// A temperature in °C, shown in the unit that the person chose.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Temp {
    At(f64),
    /// How far apart two temperatures are: 10 °C more is 18 °F more, without the offset.
    Apart(f64),
}

/// A date without the time, in the calendar and in the order of the language. Drivers and BIOSes don't have a time zone.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Day {
    pub year: i64,
    pub month: i64,
    pub day: i64,
}

impl Day {
    /// Midnight in UTC: in the Americas, the local time zone would give the previous day.
    pub fn of_utc(ms: u64) -> Self {
        let (year, month, day) = civil((ms / 86_400_000) as i64);
        Self { year, month, day }
    }

    /// "2023-04-27"
    pub fn parse(iso: &str) -> Option<Self> {
        let mut p = iso.split('-').map(|x| x.parse().ok());
        let (year, month, day) = (p.next()??, p.next()??, p.next()??);
        (1..=12).contains(&month).then_some(Self { year, month, day })
    }
}

/// Days since 1970 → year, month and day (Gregorian calendar).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1)
}

/// The numbers of a version, without the zeros in the end: "1.1" and "1.1.0" are the same one.
pub fn version(v: &str) -> Vec<u32> {
    let mut all: Vec<u32> = v.split('.').map(|p| p.trim().parse().unwrap_or(0)).collect();
    while all.last() == Some(&0) {
        all.pop();
    }
    all
}

/// Is version `a` newer than `b`?
pub fn newer(a: &str, b: &str) -> bool {
    version(a) > version(b)
}

/// What stays in the same line as the number before it. The interface has the same list, in `i18n/fill.ts`, and the pages
/// opened on the phone receive this one.
#[rustfmt::skip]
pub const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB", "GiB", "KB/s", "MB/s", "GB/s", "Kb/s", "Mb/s", "Gb/s", "GT/s", "MT/s", "Hz", "kHz", "MHz", "GHz", "mW", "W", "Wh", "mWh", "kWh", "mV", "V", "A", "°C", "°F", "µs", "ms", "ns", "s", "min", "h", "d", "RPM", "FPS", "tok/s", "tok/W", "TBW", "bits", "pts"];

/// A number and its unit stay in the same line of the screen: "2.30 GHz" never ends one with "2.30".
pub fn together(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut rest = text;
    while let Some(at) = rest.find(' ') {
        let (before, after) = (&rest[..at], &rest[at + 1..]);
        let unit = after.split(|c: char| !(c.is_alphabetic() || c == '°' || c == '/')).next().unwrap_or_default();
        let digit = |c: char| c.is_ascii_digit();
        let near = before.ends_with(digit) && UNITS.contains(&unit)
            || before.ends_with(['≈', '~']) && after.starts_with(digit);
        out.push_str(before);
        out.push(if near { '\u{a0}' } else { ' ' });
        rest = after;
    }
    out.push_str(rest);
    out
}

pub fn num(v: f64, digits: u8) -> Num {
    Num(v, digits)
}

pub fn size(bytes: u64) -> Size {
    Size(bytes)
}

pub fn temp(c: f64) -> Temp {
    Temp::At(c)
}

pub fn apart(c: f64) -> Temp {
    Temp::Apart(c)
}

/// "°C" or "°F"
pub fn degree() -> &'static str {
    match temp_unit() {
        TempUnit::C => "°C",
        TempUnit::F => "°F",
    }
}

/// A temperature in the unit that the person chose.
pub fn degrees(c: f64) -> f64 {
    match temp_unit() {
        TempUnit::C => c,
        TempUnit::F => c * 1.8 + 32.0,
    }
}

impl fmt::Display for Num {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (group, point) = match lang() {
            Lang::En => (',', '.'),
            Lang::PtBr => ('.', ','),
        };
        let s = format!("{:.*}", self.1 as usize, self.0.abs());
        let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
        let mut out = String::with_capacity(s.len() + 4);
        // Avoids "-0".
        if self.0 < 0.0 && s.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
            out.push('-');
        }
        for (i, c) in int.chars().enumerate() {
            if i > 0 && (int.len() - i).is_multiple_of(3) {
                out.push(group);
            }
            out.push(c);
        }
        if !frac.is_empty() {
            out.push(point);
            out.push_str(frac);
        }
        f.write_str(&out)
    }
}

impl fmt::Display for Day {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        match lang() {
            Lang::En => write!(f, "{} {}, {}", MONTHS[(self.month - 1).clamp(0, 11) as usize], self.day, self.year),
            Lang::PtBr => write!(f, "{:02}/{:02}/{}", self.day, self.month, self.year),
        }
    }
}

impl fmt::Display for Size {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
        let (mut v, mut i) = (self.0 as f64, 0);
        while v >= 1024.0 && i < U.len() - 1 {
            v /= 1024.0;
            i += 1;
        }
        write!(f, "{} {}", num(v, if i == 0 || v >= 100.0 { 0 } else { 1 }), U[i])
    }
}

impl fmt::Display for Temp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let v = match (*self, temp_unit()) {
            (Self::At(c), _) => degrees(c),
            (Self::Apart(c), TempUnit::F) => c * 1.8,
            (Self::Apart(c), TempUnit::C) => c,
        };
        write!(f, "{} {}", num(v, 0), degree())
    }
}

/// Memory in use as a number and its unit, for the places with a column of its own.
pub fn memory(bytes: f64) -> (Num, &'static str) {
    const MB: f64 = 1_048_576.0;
    if bytes < 1024.0 * MB {
        return (num(bytes / MB, 0), "MB");
    }
    let v = bytes / MB / 1024.0;
    (num(v, if v >= 100.0 { 0 } else { 1 }), "GB")
}

/// A rate in base 1000, like `rate` in the interface: (1.2, "MB/s").
pub fn rate(bytes_per_s: f64) -> (Num, &'static str) {
    if bytes_per_s >= 1e9 {
        (num(bytes_per_s / 1e9, 2), "GB/s")
    } else if bytes_per_s >= 1e6 {
        (num(bytes_per_s / 1e6, 1), "MB/s")
    } else {
        (num(bytes_per_s / 1e3, 0), "KB/s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::with;

    #[test]
    fn compares_versions() {
        assert!(newer("2.2.0", "2.1.9") && newer("14.40", "14.38.33135.00") && newer("1.10", "1.9"));
        assert!(!newer("1.1.0", "1.1") && !newer("1.1", "1.1.0") && !newer("14.40", "14.40.33810.00"));
        assert_eq!(version("581.42"), [581, 42]);
    }

    #[test]
    fn a_number_and_its_unit_stay_in_the_same_line() {
        assert_eq!(together("2.30 GHz of 4.60 GHz, at 72 °C"), "2.30\u{a0}GHz of 4.60\u{a0}GHz, at 72\u{a0}°C");
        assert_eq!(together("≈ 25 tok/s, 8 tokens in 3 minutes"), "≈\u{a0}25\u{a0}tok/s, 8 tokens in 3 minutes");
        assert_eq!(together("Uses 5 A.  1,234 files; 16 GBs "), "Uses 5\u{a0}A.  1,234 files; 16 GBs ");
        assert_eq!(together(""), "");
    }

    #[test]
    fn calendar_days() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(19_782), (2024, 2, 29));
        assert_eq!(civil(20_810), (2026, 12, 23));
        assert_eq!(civil(-1), (1969, 12, 31));
    }

    #[test]
    fn numbers_in_each_language() {
        let show = |v: f64, d| [Lang::En, Lang::PtBr].map(|l| with(l, TempUnit::C, || num(v, d).to_string()));
        assert_eq!(show(1234.56, 1), ["1,234.6", "1.234,6"]);
        assert_eq!(show(1234567.0, 0), ["1,234,567", "1.234.567"]);
        assert_eq!(show(-0.04, 1), ["0.0", "0,0"]);
        assert_eq!(show(-3.24, 1), ["-3.2", "-3,2"]);
        assert_eq!(show(999.0, 0), ["999", "999"]);
    }

    #[test]
    fn rates_and_sizes() {
        let rate = |v| (rate(v).0.to_string(), rate(v).1);
        assert_eq!(rate(1_260_000.0), ("1.3".into(), "MB/s"));
        assert_eq!(rate(900.0), ("1".into(), "KB/s"));
        assert_eq!(size(512).to_string(), "512 B");
        assert_eq!(size(1536).to_string(), "1.5 KB");
        assert_eq!(size(250 * 1024 * 1024).to_string(), "250 MB");
    }

    #[test]
    fn memory_is_always_in_mb_or_gb() {
        const GB: f64 = 1024.0 * 1024.0 * 1024.0;
        let show = |b: f64| (memory(b).0.to_string(), memory(b).1);
        assert_eq!(show(0.0), ("0".into(), "MB"));
        assert_eq!(show(700.0 * 1024.0), ("1".into(), "MB"));
        assert_eq!(show(52.4 * 1024.0 * 1024.0), ("52".into(), "MB"));
        assert_eq!(show(5.12 * GB), ("5.1".into(), "GB"));
        assert_eq!(show(1536.0 * GB), ("1,536".into(), "GB"));
    }

    #[test]
    fn temperatures_in_each_unit() {
        let show = |t: Temp| [TempUnit::C, TempUnit::F].map(|u| with(Lang::En, u, || t.to_string()));
        assert_eq!(show(temp(90.0)), ["90 °C", "194 °F"]);
        assert_eq!(show(apart(10.0)), ["10 °C", "18 °F"]);
    }
}
