//! Resolution of the Windows timer: how often the PC wakes up to see whether something is due.

use serde::Serialize;
use windows::Wdk::System::SystemInformation::NtQueryTimerResolution;

/// In milliseconds. A smaller interval is a finer timer, and uses more power.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Timer {
    pub now: f64,
    /// What Windows uses when nobody asks for anything better.
    pub coarsest: f64,
    pub finest: f64,
    /// Some program is holding a finer timer.
    pub held: bool,
}

pub fn read() -> Option<Timer> {
    let (mut coarsest, mut finest, mut now) = (0, 0, 0);
    unsafe { NtQueryTimerResolution(&mut coarsest, &mut finest, &mut now) }.ok().ok()?;
    of(now, coarsest, finest)
}

/// Windows counts in units of 100 ns.
fn of(now: u32, coarsest: u32, finest: u32) -> Option<Timer> {
    let ms = |v: u32| f64::from(v) / 10_000.0;
    // The hardware rounds a little: 15.6245 instead of 15.625.
    let held = u64::from(now) * 100 < u64::from(coarsest) * 98;
    (now > 0).then(|| Timer { now: ms(now), coarsest: ms(coarsest), finest: ms(finest), held })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_when_a_program_is_holding_the_timer() {
        let free = of(156_245, 156_250, 5_000).unwrap();
        assert!(!free.held && free.coarsest == 15.625 && free.finest == 0.5);
        assert!(of(10_000, 156_250, 5_000).unwrap().held);
        assert_eq!(of(0, 0, 0), None);
    }

    #[test]
    fn reads_the_timer_of_this_windows() {
        let t = read().unwrap();
        assert!(t.now > 0.0 && t.finest <= t.coarsest, "{t:?}");
    }
}
