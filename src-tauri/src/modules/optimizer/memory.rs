//! Standby memory: how much there is, and emptying it on demand.

use crate::core::sys::standby::{self, Lists};
use crate::core::win::memory;
use crate::core::{Ctx, Res};
use crate::i18n::msg;
use serde::Serialize;
use std::sync::Arc;

#[derive(Debug, Serialize)]
pub struct Status {
    /// `None` when Windows doesn't say.
    now: Option<Lists>,
    /// What Windows can use, in bytes.
    total: u64,
}

pub fn status(_: &Arc<Ctx>, _: ()) -> Res<Status> {
    Ok(Status { now: standby::now(), total: memory().0 })
}

#[derive(Debug, Serialize)]
pub struct Emptied {
    before: Option<Lists>,
    after: Option<Lists>,
}

/// Nothing to undo: Windows fills it again by itself as programs open files.
pub fn empty(ctx: &Arc<Ctx>, _: ()) -> Res<Emptied> {
    ctx.require_admin(msg::standby_title())?;
    let before = standby::now();
    standby::empty()?;
    Ok(Emptied { before, after: standby::now() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::pretend;
    use crate::core::sys::tweaks::TEST;

    #[test]
    fn says_how_much_there_was_before_and_after() {
        let _one = TEST.lock();
        let lists = Lists { standby: 3 << 30, free: 1 << 30 };
        pretend::put("standby:now", &lists);
        let user = Ctx::with_rights(Paths::at(temp_dir("standby")), false);
        assert_eq!(status(&user, ()).unwrap().now, Some(lists));
        assert_eq!(empty(&user, ()).unwrap_err().code, "requires_admin");
        assert_eq!(standby::now(), Some(lists), "nothing changed");
        let admin = Ctx::with_rights(Paths::at(temp_dir("standby")), true);
        let r = empty(&admin, ()).unwrap();
        assert_eq!((r.before, r.after), (Some(lists), Some(Lists { standby: 0, free: 4 << 30 })));
        pretend::forget("standby:");
    }
}
