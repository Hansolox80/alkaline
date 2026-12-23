//! An expensive resource that only exists while someone asks for it.
//!
//! ETW sessions, PDH collectors and the like are created on the first request and released by themselves when the
//! screen stops asking, whether because of a tab change, a minimized window or a crash of the interface.

use super::error::Res;
use parking_lot::Mutex;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

pub struct Leased<T: Send + Sync + 'static> {
    slot: Mutex<Option<(Arc<T>, Instant)>>,
    ttl: Duration,
}

impl<T: Send + Sync + 'static> Leased<T> {
    pub const fn new(ttl: Duration) -> Self {
        Self { slot: Mutex::new(None), ttl }
    }

    /// Renews the deadline and returns the resource, creating it if needed.
    pub fn get(&'static self, make: impl FnOnce() -> Res<T>) -> Res<Arc<T>> {
        let mut g = self.slot.lock();
        if let Some((v, t)) = g.as_mut() {
            *t = Instant::now();
            return Ok(v.clone());
        }
        let v = Arc::new(make()?);
        *g = Some((v.clone(), Instant::now()));
        drop(g);
        let watched = Arc::downgrade(&v);
        std::thread::Builder::new().name("lease".into()).spawn(move || self.expire(watched))?;
        Ok(v)
    }

    /// Looks without renewing.
    pub fn peek(&self) -> Option<Arc<T>> {
        self.slot.lock().as_ref().map(|(v, _)| v.clone())
    }

    pub fn release(&self) {
        // Released outside the lock: ending a session may take a while.
        let old = self.slot.lock().take();
        drop(old);
    }

    fn expire(&'static self, mine: Weak<T>) {
        loop {
            std::thread::sleep(self.ttl.min(Duration::from_millis(500)));
            let mut g = self.slot.lock();
            match g.as_ref() {
                Some((v, t)) if std::ptr::eq(Arc::as_ptr(v), mine.as_ptr()) => {
                    if t.elapsed() >= self.ttl {
                        let old = g.take();
                        drop(g);
                        drop(old);
                        return;
                    }
                }
                // Released earlier, or replaced by another one that has its own watch.
                _ => return,
            }
        }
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
}
