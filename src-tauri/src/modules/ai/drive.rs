//! How fast a drive reads a real model: it's what decides how long the first load takes.

use super::hardware::{self, Drive};
use super::{models, settings};
use crate::core::direct::{open_raw, read_at, Buf, PAGE};
use crate::core::heavy::Heavy;
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::msg;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const BLOCK: usize = 8 << 20;
/// Long enough for the drive to reach its speed, and short enough to wait for.
const TIME: Duration = Duration::from_millis(2000);

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Args {
    /// `null` = the model of the server or, without one, the largest that was found.
    pub path: Option<PathBuf>,
}

/// Reads for two seconds and keeps the result for the drive.
pub fn measure(ctx: &Arc<Ctx>, a: Args) -> Res<Drive> {
    let path = a
        .path
        .or(settings::read(ctx).server.model)
        .filter(|p| p.is_file())
        .or_else(models::largest)
        .ok_or_else(|| ApiError::invalid(msg::ai_drive_no_file()))?;
    let mut drive = hardware::drive_of(ctx, &path).ok_or_else(|| ApiError::new(msg::ai_drive_unknown()))?;
    let _heavy = Heavy::begin(msg::ai_drive_test())?;
    let value = speed(&path, TIME)?;
    settings::update(ctx, |s| s.drives.insert(drive.model.clone(), value))?;
    hardware::forget();
    drive.speed = Some(hardware::Speed { value, source: hardware::Source::Measured });
    Ok(drive)
}

/// MB/s reading a file straight from the drive, in order. A small file is read again from the start.
fn speed(path: &Path, time: Duration) -> Res<f64> {
    let size = std::fs::metadata(path)?.len();
    let whole = size / PAGE as u64 * PAGE as u64;
    if whole == 0 {
        return Err(ApiError::invalid(msg::ai_drive_no_file()));
    }
    let file = open_raw(path, false, false)?;
    let mut buf = Buf::new(BLOCK);
    let (mut at, mut read) = (0, 0u64);
    let began = Instant::now();
    while began.elapsed() < time {
        let want = (whole - at).min(BLOCK as u64) as usize;
        let n = read_at(&file, at, &mut buf.bytes_mut()[..want])? as u64;
        if n == 0 {
            return Err(ApiError::new(msg::disk_not_read()));
        }
        read += n;
        at = (at + n) % whole;
    }
    Ok(read as f64 / 1e6 / began.elapsed().as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};

    #[test]
    fn reads_the_real_file_and_remembers_the_drive() {
        let dir = temp_dir("ai-drive");
        let ctx = Ctx::new(Paths::at(dir.clone()));
        let file = dir.join("model.gguf");
        // A little more than one block, and not a whole number of pages.
        std::fs::write(&file, vec![7u8; BLOCK + PAGE * 3 + 10]).unwrap();
        assert!(speed(&file, Duration::from_millis(60)).unwrap() > 1.0);
        std::fs::write(&file, b"small").unwrap();
        assert!(speed(&file, Duration::from_millis(60)).is_err());
        settings::update(&ctx, |s| s.drives.insert("SSD X".into(), 3210.0)).unwrap();
        assert_eq!(settings::read(&ctx).drives["SSD X"], 3210.0);
        assert!(measure(&ctx, Args { path: Some(dir.join("nothing.gguf")) }).is_err());
    }
}
