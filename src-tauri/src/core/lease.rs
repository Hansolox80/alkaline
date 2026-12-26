//! An expensive resource that only exists while someone asks for it.
//!
//! ETW sessions, PDH collectors and the like are created on the first request and released by themselves when the
//! screen stops asking, whether because of a tab change, a minimized window or a crash of the interface.

use super::error::Res;
use parking_lot::{Condvar, Mutex, MutexGuard};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Leased<T: Send + Sync + 'static> {
    slot: Mutex<Slot<T>>,
    /// The resource left before its deadline.
    gone: Condvar,
    ttl: Duration,
}

struct Slot<T> {
    /// With the moment of the last request.
    held: Option<(Arc<T>, Instant)>,
    /// A thread waits for the deadline.
    watched: bool,
}

impl<T: Send + Sync + 'static> Leased<T> {
    pub const fn new(ttl: Duration) -> Self {
        Self { slot: Mutex::new(Slot { held: None, watched: false }), gone: Condvar::new(), ttl }
    }

    /// Renews the deadline and returns the resource, creating it if needed.
    pub fn get(&'static self, make: impl FnOnce() -> Res<T>) -> Res<Arc<T>> {
        let mut s = self.slot.lock();
        if let Some((v, t)) = s.held.as_mut() {
            *t = Instant::now();
            return Ok(v.clone());
        }
        let v = Arc::new(make()?);
        self.hold(&mut s, v.clone())?;
        Ok(v)
    }

    /// Keeps a result that is ready, in the place of the one before.
    pub fn set(&'static self, v: T) {
        let mut s = self.slot.lock();
        let old = s.held.take();
        // Without the thread that would let go of it, it isn't kept.
        let _ = self.hold(&mut s, Arc::new(v));
        drop(s);
        drop(old);
    }

    /// Renews the deadline of what is there, without creating anything.
    pub fn look(&self) -> Option<Arc<T>> {
        let mut s = self.slot.lock();
        let (v, t) = s.held.as_mut().filter(|(_, t)| t.elapsed() < self.ttl)?;
        *t = Instant::now();
        Some(v.clone())
    }

    /// Looks without renewing.
    pub fn peek(&self) -> Option<Arc<T>> {
        self.slot.lock().held.as_ref().map(|(v, _)| v.clone())
    }

    pub fn release(&self) {
        // Released outside the lock: ending a session may take a while.
        let old = self.slot.lock().held.take();
        self.gone.notify_one();
        drop(old);
    }

    fn hold(&'static self, s: &mut Slot<T>, v: Arc<T>) -> Res<()> {
        if !s.watched {
            std::thread::Builder::new().name("lease".into()).spawn(|| self.watch())?;
            s.watched = true;
        }
        s.held = Some((v, Instant::now()));
        Ok(())
    }

    /// Sleeps until the deadline, and lets go of what nobody asked for again.
    fn watch(&self) {
        let mut s = self.slot.lock();
        while let Some(end) = s.held.as_ref().map(|(_, t)| *t + self.ttl) {
            if Instant::now() < end {
                self.gone.wait_until(&mut s, end);
                continue;
            }
            let old = s.held.take();
            MutexGuard::unlocked(&mut s, || drop(old));
        }
        s.watched = false;
    }

    #[cfg(test)]
    fn watched(&self) -> bool {
        self.slot.lock().watched
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expires_without_requests_and_renews_with_them() {
        static L: Leased<u32> = Leased::new(Duration::from_millis(1000));
        let a = L.get(|| Ok(1)).unwrap();
        for _ in 0..4 {
            std::thread::sleep(Duration::from_millis(300));
            assert!(Arc::ptr_eq(&a, &L.get(|| Ok(2)).unwrap()));
        }
        assert!(crate::core::until(20, || L.peek().is_none()));
        assert_eq!(*L.get(|| Ok(3)).unwrap(), 3);
        L.release();
        assert!(L.peek().is_none());
    }

    #[test]
    fn a_result_stays_while_somebody_looks_at_it() {
        static L: Leased<u32> = Leased::new(Duration::from_millis(1000));
        assert!(L.look().is_none());
        L.set(1);
        L.set(2);
        for _ in 0..4 {
            std::thread::sleep(Duration::from_millis(300));
            assert_eq!(L.look().as_deref(), Some(&2));
        }
        // Past the deadline it isn't there anymore, even if the thread that lets go of it is late.
        std::thread::sleep(Duration::from_millis(1100));
        assert!(L.look().is_none());
        assert!(crate::core::until(20, || L.peek().is_none()));
    }

    #[test]
    fn nobody_waits_for_a_deadline_that_no_longer_exists() {
        static L: Leased<u32> = Leased::new(Duration::from_secs(600));
        L.get(|| Ok(1)).unwrap();
        assert!(L.watched());
        L.release();
        assert!(crate::core::until(20, || !L.watched()));
        // And the next one is watched again.
        L.set(2);
        assert!(L.watched());
        L.release();
    }
}
