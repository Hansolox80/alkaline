//! The Windows of the tests: what a change writes stays in the memory of this process and is read back from there.
//!
//! Only in test builds. The functions of `core` that write to Windows hand the value over here, and the ones that read look
//! here first. A test can prepare any state of Windows and see a change applied, compared and undone, without touching the
//! PC that runs it.

use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

static STATE: Mutex<BTreeMap<String, Value>> = Mutex::new(BTreeMap::new());

pub fn get<T: DeserializeOwned>(what: &str) -> Option<T> {
    serde_json::from_value(STATE.lock().get(&what.to_lowercase())?.clone()).ok()
}

/// Always `true`: whoever writes ends there.
pub fn put<T: Serialize>(what: &str, value: &T) -> bool {
    STATE.lock().insert(what.to_lowercase(), serde_json::to_value(value).unwrap());
    true
}

/// What was written under `what`, without that part of the name.
pub fn under(what: &str) -> Vec<String> {
    let what = what.to_lowercase();
    STATE.lock().keys().filter_map(|k| k.strip_prefix(&what).map(String::from)).collect()
}

/// Forgets what starts with `what`: reading goes back to the real Windows.
pub fn forget(what: &str) {
    let what = what.to_lowercase();
    STATE.lock().retain(|k, _| !k.starts_with(&what));
}
