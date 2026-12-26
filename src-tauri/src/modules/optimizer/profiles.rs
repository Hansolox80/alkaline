//! Quick profiles: sets of choices for one way of using the PC.

use super::Item;
use crate::core::sys::tweaks::{Choice, Tweak};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Profile {
    pub id: &'static str,
    pub items: Vec<Item>,
    /// How many still aren't like this, among the ones that this PC has.
    pub left: usize,
}

fn choices(id: &str) -> &'static [(Tweak, Choice)] {
    use Choice::*;
    use Tweak::*;
    match id {
        // Frame time, input and network, with the CPU always ready.
        "competitive" => &[
            (PowerPlan, High),
            (GameMode, On),
            (DisableGameDvr, On),
            (Hags, On),
            (WindowedOptimizations, On),
            (GamesPriority, On),
            (UsbSuspend, On),
            (Nagle, On),
            (NetworkThrottling, On),
            (DeliveryOptimization, On),
            (DisableMouseAccel, On),
            (AccessibilityShortcuts, On),
            (AudioDucking, On),
        ],
        // Only what nobody misses, without spending more power.
        "daily" => &[
            (GameMode, On),
            (DisableGameDvr, On),
            (WindowedOptimizations, On),
            (DeliveryOptimization, On),
            (AccessibilityShortcuts, On),
            (Suggestions, On),
        ],
        "cool" => &[
            (PowerPlan, Balanced),
            (Turbo, Efficient),
            (DisableGameDvr, On),
            (DeliveryOptimization, On),
            (BackgroundApps, On),
            (Suggestions, On),
        ],
        _ => &[(DeliveryOptimization, On), (BackgroundApps, On), (Suggestions, On), (Telemetry, On), (WebSearch, On)],
    }
}

/// `now` answers what each optimization has: (value, there is nothing to choose).
pub fn all(now: impl Fn(Tweak) -> Option<(Option<Choice>, bool)>) -> Vec<Profile> {
    ["competitive", "daily", "cool", "private"]
        .map(|id| {
            let items: Vec<Item> = choices(id).iter().map(|(id, value)| Item { id: *id, value: *value }).collect();
            let missing = |i: &&Item| now(i.id).is_some_and(|(value, fixed)| !fixed && value != Some(i.value));
            Profile { id, left: items.iter().filter(missing).count(), items }
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::sys::tweaks::Level;

    #[test]
    fn everyday_only_has_what_nobody_misses() {
        assert!(choices("daily").iter().all(|(t, _)| t.level() == Level::Safe));
        let spends = [Tweak::PowerPlan, Tweak::CoreParking, Tweak::UsbSuspend, Tweak::PcieSavings];
        assert!(choices("daily").iter().all(|(t, _)| !spends.contains(t)), "and it doesn't use more power");
    }

    #[test]
    fn what_this_pc_does_not_have_is_not_missing() {
        let left = |now: Option<(Option<Choice>, bool)>| all(|_| now)[1].left;
        assert_eq!(left(Some((Some(Choice::Off), false))), 6);
        assert_eq!(left(Some((Some(Choice::On), false))), 0);
        assert_eq!(left(Some((None, true))), 0);
        assert_eq!(left(None), 0);
    }
}
