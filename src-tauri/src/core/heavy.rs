//! Only one heavy test at a time: two together would spoil each other's results.

use super::win::Handle;
use super::{ApiError, Res};
use crate::i18n::{msg, Text};
use parking_lot::Mutex;
use windows::core::PWSTR;
use windows::Win32::System::Power::{
    PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired, PowerRequestSystemRequired, PowerSetRequest,
};
use windows::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION;
use windows::Win32::System::Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0};

static BUSY: Mutex<Option<Text>> = Mutex::new(None);

/// The single test slot. While it exists, the PC doesn't sleep or turn off the display.
pub struct Heavy {
    request: Option<Handle>,
}

impl Heavy {
    pub fn begin(name: impl Into<Text>) -> Res<Self> {
        let mut b = BUSY.lock();
        if let Some(other) = &*b {
            return Err(ApiError::new(msg::heavy_busy(other)));
        }
        *b = Some(name.into());
        Ok(Self { request: keep_awake() })
    }

    pub fn current() -> Option<Text> {
        BUSY.lock().clone()
    }
}

impl Drop for Heavy {
    fn drop(&mut self) {
        if let Some(h) = &self.request {
            unsafe {
                let _ = PowerClearRequest(h.0, PowerRequestSystemRequired);
                let _ = PowerClearRequest(h.0, PowerRequestDisplayRequired);
            }
        }
        *BUSY.lock() = None;
    }
}

fn keep_awake() -> Option<Handle> {
    let mut why = super::win::wide("alkaline: test in progress");
    let ctx = REASON_CONTEXT {
        Version: POWER_REQUEST_CONTEXT_VERSION,
        Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
        Reason: REASON_CONTEXT_0 { SimpleReasonString: PWSTR(why.as_mut_ptr()) },
    };
    unsafe {
        let h = Handle(PowerCreateRequest(&ctx).ok()?);
        let _ = PowerSetRequest(h.0, PowerRequestSystemRequired);
        let _ = PowerSetRequest(h.0, PowerRequestDisplayRequired);
        Some(h)
    }
}

/// The automated tests that use the slot run in a queue.
#[cfg(test)]
pub static TEST: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_test_at_a_time() {
        let _g = TEST.lock();
        let a = Heavy::begin(Text::plain("test A")).unwrap();
        assert!(Heavy::begin(Text::plain("test B")).err().unwrap().to_string().contains("test A"));
        drop(a);
        assert_eq!(Heavy::current(), None);
        drop(Heavy::begin(Text::plain("test B")).unwrap());
    }
}
