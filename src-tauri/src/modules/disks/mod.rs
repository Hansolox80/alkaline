//! Physical drives with S.M.A.R.T. and volumes.

use crate::core::sys::storage::{self, PhysicalDisk, Smart, Volume};
use crate::core::{Ctx, Res};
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
    /// Ignores the 20 s cache.
    force: bool,
}

/// S.M.A.R.T. changes slowly and querying an idle disk wakes it up, hence the cache.
static CACHE: Mutex<Option<(Instant, Disks)>> = Mutex::new(None);
const TTL: Duration = Duration::from_secs(20);

pub fn list(ctx: &Arc<Ctx>, a: Args) -> Res<Disks> {
    let mut c = CACHE.lock();
    if let Some((t, d)) = c.as_ref() {
        if !a.force && t.elapsed() < TTL {
            return Ok(d.clone());
        }
    }
    let disks = storage::physical_disks()
        .into_iter()
        .map(|disk| DiskReport { smart: storage::smart(&disk, ctx.elevated, &ctx.wmi), disk })
        .collect();
    let d = Disks { disks, volumes: storage::volumes() };
    *c = Some((Instant::now(), d.clone()));
    Ok(d)
}
