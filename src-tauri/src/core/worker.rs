//! Background work with progress that can be read and cooperative cancellation.

use super::error::{ApiError, Res};
use crate::i18n::msg;
use parking_lot::Mutex;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct Worker<S> {
    state: Mutex<S>,
    running: AtomicBool,
    cancel: AtomicBool,
    crashed: AtomicBool,
}

#[derive(Serialize)]
pub struct Status<S> {
    pub running: bool,
    /// An internal failure interrupted the last job. The details go to `errors.log`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub crashed: bool,
    #[serde(flatten)]
    pub data: S,
}

impl<S: Default> Default for Worker<S> {
    fn default() -> Self {
        Self {
            state: Mutex::default(),
            running: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            crashed: AtomicBool::new(false),
        }
    }
}

impl<S: Clone + Send + 'static> Worker<S> {
    /// Starts with a fresh state. Fails if a job is already running.
    pub fn start(&'static self, name: &str, initial: S, f: impl FnOnce(&'static Self) + Send + 'static) -> Res<()> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Err(ApiError::new(msg::worker_busy()));
        }
        self.cancel.store(false, Ordering::SeqCst);
        self.crashed.store(false, Ordering::SeqCst);
        *self.state.lock() = initial;
        struct Done<S: 'static>(&'static Worker<S>);
        impl<S> Drop for Done<S> {
            fn drop(&mut self) {
                self.0.crashed.store(std::thread::panicking(), Ordering::SeqCst);
                self.0.running.store(false, Ordering::SeqCst);
            }
        }
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                // Frees the state even if `f` panics.
                let _done = Done(self);
                f(self);
            })
            .map_err(|e| {
                self.running.store(false, Ordering::SeqCst);
                ApiError::from(e)
            })?;
        Ok(())
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// Cancels and waits for the end.
    pub fn stop_and_wait(&self, timeout: std::time::Duration) -> bool {
        self.stop();
        let t = std::time::Instant::now();
        while self.is_running() {
            if t.elapsed() > timeout {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        true
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    pub fn cancel_flag(&self) -> &AtomicBool {
        &self.cancel
    }
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn update<R>(&self, f: impl FnOnce(&mut S) -> R) -> R {
        f(&mut self.state.lock())
    }

    pub fn get(&self) -> S {
        self.state.lock().clone()
    }

    pub fn status(&self) -> Status<S> {
        Status { running: self.is_running(), crashed: self.crashed.load(Ordering::SeqCst), data: self.get() }
    }

    /// Sleeps in short slices; returns `false` if it was canceled.
    pub fn sleep(&self, d: std::time::Duration) -> bool {
        let end = std::time::Instant::now() + d;
        loop {
            if self.cancelled() {
                return false;
            }
            let left = end.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return true;
            }
            std::thread::sleep(left.min(std::time::Duration::from_millis(50)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::until;
    use std::sync::LazyLock;
    use std::time::Duration;

    #[test]
    fn one_at_a_time_and_cancelable() {
        static W: LazyLock<Worker<u32>> = LazyLock::new(Default::default);
        W.start("t", 0, |w| {
            while w.sleep(Duration::from_millis(5)) {
                w.update(|n| *n += 1);
            }
        })
        .unwrap();
        assert!(W.start("t", 0, |_| {}).is_err());
        assert!(until(20, || W.get() > 0));
        assert!(W.stop_and_wait(Duration::from_secs(20)));
    }

    #[test]
    fn a_panic_frees_the_worker() {
        static W: LazyLock<Worker<u32>> = LazyLock::new(Default::default);
        W.start("t", 0, |_| panic!("on purpose")).unwrap();
        assert!(until(20, || !W.is_running()));
    }

    #[test]
    fn an_internal_failure_shows_in_the_state() {
        #[derive(Clone, Default, Serialize)]
        struct S {
            step: u32,
        }
        static W: LazyLock<Worker<S>> = LazyLock::new(Default::default);
        W.start("t", S { step: 7 }, |_| panic!("on purpose")).unwrap();
        assert!(W.stop_and_wait(Duration::from_secs(20)));
        assert_eq!(serde_json::to_string(&W.status()).unwrap(), r#"{"running":false,"crashed":true,"step":7}"#);
        W.start("t", S::default(), |_| {}).unwrap();
        assert!(W.stop_and_wait(Duration::from_secs(20)));
        assert_eq!(serde_json::to_string(&W.status()).unwrap(), r#"{"running":false,"step":0}"#);
    }
}
