//! Physical drives with S.M.A.R.T. and volumes.

use crate::core::sys::storage::{self, PhysicalDisk, Smart, Volume};
use crate::core::value::SensorValue;
use crate::core::{Ctx, Res};
use crate::i18n::msg;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Serialize)]
pub struct DiskReport {
    pub disk: PhysicalDisk,
    pub smart: Smart,
}

#[derive(Clone, Debug, Serialize)]
pub struct Disks {
    pub disks: Vec<DiskReport>,
    pub volumes: Vec<Volume>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Args {
    /// Ignores the 20 s cache, and wakes up the drives that are asleep.
    force: bool,
}

/// S.M.A.R.T. changes slowly, hence the cache.
static CACHE: Mutex<Option<(Instant, Disks)>> = Mutex::new(None);
const TTL: Duration = Duration::from_secs(20);

pub fn list(ctx: &Arc<Ctx>, a: Args) -> Res<Disks> {
    let mut c = CACHE.lock();
    if let Some((t, d)) = c.as_ref() {
        if !a.force && t.elapsed() < TTL {
            return Ok(d.clone());
        }
    }
    let last = c.take().map(|(_, d)| d.disks).unwrap_or_default();
    let read = |d: &PhysicalDisk| storage::smart(d, ctx.elevated, &ctx.wmi);
    let disks = storage::physical_disks().into_iter().map(|disk| report(disk, &last, a.force, read)).collect();
    let d = Disks { disks, volumes: storage::volumes() };
    *c = Some((Instant::now(), d.clone()));
    Ok(d)
}

/// Windows stops a hard drive that nobody uses, and any question makes it spin again: its last reading is kept.
fn report(
    mut disk: PhysicalDisk,
    last: &[DiskReport],
    force: bool,
    read: impl Fn(&PhysicalDisk) -> Smart,
) -> DiskReport {
    if disk.asleep && !force {
        let same =
            |l: &&DiskReport| (l.disk.index, &l.disk.model, &l.disk.serial) == (disk.index, &disk.model, &disk.serial);
        let smart = last.iter().find(same).map(|l| l.smart.clone());
        let smart = smart.unwrap_or_else(|| Smart::blank(SensorValue::unavailable(msg::smart_asleep())));
        return DiskReport { disk, smart };
    }
    let smart = read(&disk);
    disk.asleep = false;
    DiskReport { disk, smart }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_sleeping_drive_is_left_alone() {
        let disk =
            |index, model: &str, asleep| PhysicalDisk { index, model: model.into(), asleep, ..Default::default() };
        let asked = Cell::new(0);
        let read = |_: &PhysicalDisk| {
            asked.set(asked.get() + 1);
            Smart { hours: SensorValue::of(asked.get() as f64), ..Smart::blank(SensorValue::Unsupported) }
        };
        let hours = |r: &DiskReport| r.smart.hours.get();
        let awake = report(disk(1, "WD Blue", false), &[], false, read);
        assert_eq!((hours(&awake), asked.get()), (Some(1.0), 1));

        // The last reading stays, and nothing is asked.
        let last = [awake];
        let same = report(disk(1, "WD Blue", true), &last, false, read);
        assert_eq!((hours(&same), same.disk.asleep, asked.get()), (Some(1.0), true, 1));
        // Another drive in its place has no reading yet.
        let other = report(disk(1, "Seagate", true), &last, false, read);
        assert_eq!((hours(&other), other.smart.status, asked.get()), (None, storage::Health::Unknown, 1));
        // Asking for a new reading wakes it up.
        let woken = report(disk(1, "WD Blue", true), &last, true, read);
        assert_eq!((hours(&woken), woken.disk.asleep, asked.get()), (Some(2.0), false, 2));
    }
}
