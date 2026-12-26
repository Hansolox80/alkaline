//! Windows restore points, created through the WMI class `SystemRestore` (Administrator).

use super::reg::{self, Hive, RegValue};
use super::rollback::Change;
use super::wmi::{Arg, RowExt, Wmi};
use super::{ApiError, Ctx, Res};
use crate::i18n::{msg, Key};
use serde::Serialize;
use std::time::Duration;

const NS: &str = r"ROOT\DEFAULT";
const CLASS: &str = "SystemRestore";
const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore";
/// By default, Windows silently ignores requests less than 24 h apart.
const FREQUENCY: &str = "SystemRestorePointCreationFrequency";

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Point {
    pub id: u64,
    pub name: String,
    pub ts: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Points {
    /// System Protection is on; `None` when Windows doesn't say.
    pub enabled: Option<bool>,
    /// From newest to oldest.
    pub points: Vec<Point>,
}

pub fn list(ctx: &Ctx) -> Res<Points> {
    ctx.require_admin(Key::restore_viewing)?;
    // A connection of its own: creating a point takes long and can't hold the other queries.
    let points = read(&Wmi::default())?;
    let enabled = match reg::read_u32(Hive::Hklm, KEY, "RPSessionInterval") {
        _ if !points.is_empty() => Some(true),
        Some(v) => Some(v != 0),
        None => None,
    };
    Ok(Points { enabled, points })
}

fn read(wmi: &Wmi) -> Res<Vec<Point>> {
    let mut v: Vec<Point> = wmi
        .query_t(NS, "SELECT SequenceNumber, Description, CreationTime FROM SystemRestore", Duration::from_secs(20))?
        .iter()
        .filter_map(|r| {
            Some(Point {
                id: r.int("SequenceNumber")?,
                name: r.text("Description").unwrap_or_default(),
                ts: r.text("CreationTime").and_then(|t| datetime(&t)),
            })
        })
        .collect();
    v.sort_by_key(|p| std::cmp::Reverse(p.id));
    Ok(v)
}

/// Creates a point and confirms that it exists. It may take a minute.
pub fn create(ctx: &Ctx, name: &str) -> Res<Point> {
    ctx.require_admin(Key::restore_creating)?;
    let wmi = Wmi::default();
    let last = read(&wmi)?.first().map_or(0, |p| p.id);
    let name = if name.trim().is_empty() { "alkaline" } else { name.trim() };
    let now = Change::registry(Hive::Hklm, KEY, FREQUENCY, Some(RegValue::Dword(0)))?;
    let code = ctx.rollback.temporarily("app", Key::restore_allow, now, || {
        #[cfg(test)]
        crate::core::pretend::stop("a restore point");
        let args = vec![
            ("Description", Arg::Str(name.chars().take(200).collect())),
            // MODIFY_SETTINGS and BEGIN_SYSTEM_CHANGE
            ("RestorePointType", Arg::U32(12)),
            ("EventType", Arg::U32(100)),
        ];
        wmi.exec_t(NS, CLASS, CLASS, "CreateRestorePoint", args, Duration::from_secs(180))
    })?;
    match code.int("ReturnValue") {
        Some(0) => {}
        // ERROR_SERVICE_DISABLED
        Some(1058) => return Err(off()),
        Some(c) => return Err(ApiError::new(msg::restore_failed(c))),
        None => return Err(ApiError::new(msg::restore_unconfirmed())),
    }
    read(&wmi)?.into_iter().find(|p| p.id > last).ok_or_else(off)
}

fn off() -> ApiError {
    ApiError::unsupported(msg::restore_off())
}

/// "20261223064513.123456-180" → ms since 1970. The offset comes in minutes.
fn datetime(s: &str) -> Option<u64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (n(0..4)?, n(4..6)?, n(6..8)?);
    let secs = n(8..10)? * 3600 + n(10..12)? * 60 + n(12..14)?;
    let offset = s.get(21..).and_then(|o| o.parse::<i64>().ok()).unwrap_or(0);
    // Days since 1970 in the Gregorian calendar, with the year starting in March.
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 1 - 719_468;
    u64::try_from((days * 86_400 + secs - offset * 60) * 1000).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::elevation;
    use crate::core::paths::{temp_dir, Paths};

    #[test]
    fn wmi_dates() {
        assert_eq!(datetime("19700101000000.000000-000"), Some(0));
        assert_eq!(datetime("20200101000000.000000-000"), Some(1_577_836_800_000));
        // 09:00 in São Paulo (−180 min) is 12:00 UTC.
        assert_eq!(datetime("20240229090000.000000-180"), Some(1_709_208_000_000));
        assert_eq!(datetime("junk"), None);
    }

    #[test]
    fn a_failure_leaves_no_change_in_windows() {
        // On a real Windows with Administrator, the request would work and create a point.
        if elevation::is_elevated() && read(&Wmi::default()).is_ok() {
            return;
        }
        let ctx = Ctx::new(Paths::at(temp_dir("restore")));
        let frequency = || reg::read_u32(Hive::Hklm, KEY, FREQUENCY);
        let before = frequency();
        assert!(create(&ctx, "test").is_err());
        assert_eq!(ctx.rollback.active_count(None), 0);
        assert_eq!(frequency(), before);
    }
}
