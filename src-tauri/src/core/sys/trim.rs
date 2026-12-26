//! "Optimize Drives" of Windows: when it went over each volume for the last time, and TRIM on demand. TRIM tells the SSD
//! which blocks no longer hold anything, and never moves or defragments files.

use crate::core::error::{ApiError, Res};
#[cfg(test)]
use crate::core::pretend;
use crate::core::reg::{self, Hive, RegValue};
use crate::core::win::{from_wide, run_code, system_exe, wide};
use crate::i18n::{msg, Text};
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Storage::FileSystem::GetVolumeNameForVolumeMountPointW;
use windows::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};

/// Task that optimizes the drives by itself, usually once a week.
pub const SCHEDULE: &str = r"\Microsoft\Windows\Defrag\ScheduledDefrag";
const LONGEST: Duration = Duration::from_secs(30 * 60);

/// Windows tells the SSDs which blocks were freed. It comes on.
pub fn is_on() -> bool {
    let key = r"SYSTEM\CurrentControlSet\Control\FileSystem";
    reg::read_u32(Hive::Hklm, key, "DisableDeleteNotification").unwrap_or(0) == 0
}

/// When the volume was optimized for the last time, by Windows or by the person. `None`: never, or Windows doesn't say.
pub fn last_run(letter: &str) -> Option<u64> {
    let key = format!(r"SOFTWARE\Microsoft\Dfrg\Statistics\{}", volume(letter)?);
    match reg::read(Hive::Hklm, &key, "LastRunTime").ok()?? {
        RegValue::Binary(b) => time(&b),
        _ => None,
    }
}

/// `Volume{…}`, the name of a volume that doesn't change with the letter.
fn volume(letter: &str) -> Option<String> {
    #[cfg(test)]
    if let Some(v) = pretend::get(&format!("trim:volume:{letter}")) {
        return Some(v);
    }
    let (root, mut name) = (wide(&format!("{letter}\\")), [0u16; 64]);
    unsafe { GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut name).ok()? };
    let name = from_wide(&name);
    Some(format!("Volume{}", &name[name.find('{')?..=name.find('}')?]))
}

/// A SYSTEMTIME in the local time of this PC. All zeros is never.
fn time(b: &[u8]) -> Option<u64> {
    let w: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    let [year, month, week, day, hour, minute, second, ms] = w[..].try_into().ok()?;
    if year == 0 {
        return None;
    }
    let local = SYSTEMTIME {
        wYear: year,
        wMonth: month,
        wDayOfWeek: week,
        wDay: day,
        wHour: hour,
        wMinute: minute,
        wSecond: second,
        wMilliseconds: ms,
    };
    let (mut utc, mut file) = (SYSTEMTIME::default(), FILETIME::default());
    unsafe {
        TzSpecificLocalTimeToSystemTime(None, &local, &mut utc).ok()?;
        SystemTimeToFileTime(&utc, &mut file).ok()?;
    }
    let t = u64::from(file.dwHighDateTime) << 32 | u64::from(file.dwLowDateTime);
    // From 100 ns since 1601 to ms since 1970.
    (t / 10_000).checked_sub(11_644_473_600_000)
}

/// Sends TRIM to the free space of a volume, and waits for the end.
pub fn run(letter: &str) -> Res<()> {
    #[cfg(test)]
    if let Some(answer) = pretend::get::<(i32, String)>(&format!("trim:run:{letter}")) {
        return finish(answer.0, &answer.1);
    }
    #[cfg(test)]
    pretend::stop("TRIM");
    let (code, said) = run_code(&system_exe("defrag.exe"), &[letter, "/L"], LONGEST)?;
    finish(code, &said)
}

/// `defrag` explains a failure in its last line, in the language of Windows.
fn finish(code: i32, said: &str) -> Res<()> {
    if code == 0 {
        return Ok(());
    }
    // Some versions write in UTF-16 even to a file.
    let said = said.replace('\0', "");
    let why = said.lines().map(str::trim).rfind(|l| !l.is_empty()).map(Text::plain);
    Err(ApiError::new(why.unwrap_or_else(|| msg::trim_failed(code as i64))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_last_time_as_local_time() {
        assert_eq!(time(&[0; 16]), None, "never");
        assert_eq!(time(&[1; 7]), None, "something else is in there");
        let at = |hour: u16| {
            let w: [u16; 8] = [2026, 12, 6, 26, hour, 30, 0, 0];
            time(&w.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>()).unwrap()
        };
        assert_eq!(at(11) - at(10), 3_600_000);
        // Whatever the time zone of this PC, it's within a day of the same hour in UTC (2026-12-26 10:30).
        assert!(at(10).abs_diff(1_798_281_000_000) <= 14 * 3_600_000, "{}", at(10));
    }

    #[test]
    fn a_failure_has_the_reason_that_windows_gave() {
        assert!(finish(0, "").is_ok());
        let e = finish(1, "Microsoft Drive Optimizer\r\n\r\nThe volume can't be optimized. (0x8900002A)\r\n\r\n");
        assert_eq!(e.unwrap_err().message, "The volume can't be optimized. (0x8900002A)");
        assert_eq!(finish(1, "N\0o\0 \0T\0R\0I\0M\0\r\0\n\0").unwrap_err().message, "No TRIM");
        assert!(finish(5, "").unwrap_err().message.to_string().contains('5'));
    }

    #[test]
    fn finds_the_record_of_a_volume() {
        pretend::put("trim:volume:T:", &"Volume{0000}");
        let key = r"SOFTWARE\Microsoft\Dfrg\Statistics\Volume{0000}";
        assert_eq!(last_run("T:"), None);
        let w: [u16; 8] = [2026, 12, 6, 26, 10, 30, 0, 0];
        let v = RegValue::Binary(w.iter().flat_map(|n| n.to_le_bytes()).collect());
        reg::write(Hive::Hklm, key, "LastRunTime", &v).unwrap();
        assert!(last_run("T:").is_some());
        pretend::forget("trim:volume:T:");
    }
}
