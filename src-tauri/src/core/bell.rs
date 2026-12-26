//! A wait that someone else can end. The thread sleeps once, instead of waking up ten times a second to look around.

use parking_lot::{Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Bell {
    state: Mutex<State>,
    heard: Condvar,
}

#[derive(Default)]
struct State {
    rung: bool,
    closed: bool,
}

impl Bell {
    pub const fn new() -> Self {
        Self { state: Mutex::new(State { rung: false, closed: false }), heard: Condvar::new() }
    }

    /// Wakes up who is waiting, or whoever comes to wait next.
    pub fn ring(&self) {
        self.state.lock().rung = true;
        self.heard.notify_all();
    }

    /// It's time to end: from now on nobody waits.
    pub fn close(&self) {
        self.state.lock().closed = true;
        self.heard.notify_all();
    }

    pub fn closed(&self) -> bool {
        self.state.lock().closed
    }

    /// Sleeps until it rings, at most this long (`None` = as long as it takes). `false` = it's time to end.
    pub fn wait(&self, most: Option<Duration>) -> bool {
        self.sleep(most, |s| std::mem::take(&mut s.rung))
    }

    /// Sleeps this long, even if it rings. `false` = it's time to end.
    pub fn rest(&self, this: Duration) -> bool {
        self.sleep(Some(this), |_| false)
    }

    fn sleep(&self, most: Option<Duration>, awake: impl Fn(&mut State) -> bool) -> bool {
        let end = most.map(|m| Instant::now() + m);
        let mut s = self.state.lock();
        while !s.closed && !awake(&mut s) {
            match end {
                None => self.heard.wait(&mut s),
                Some(end) if self.heard.wait_until(&mut s, end).timed_out() => break,
                Some(_) => {}
            }
        }
        !s.closed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const LONG: Duration = Duration::from_secs(60);

    #[test]
    fn a_wait_ends_when_it_rings_or_on_its_own() {
        let bell = Arc::new(Bell::new());
        assert!(bell.wait(Some(Duration::from_millis(20))));
        // It rang before anyone waited: the next one doesn't wait, and only that one.
        bell.ring();
        bell.ring();
        assert!(bell.wait(None));
        let t = Instant::now();
        assert!(bell.wait(Some(Duration::from_millis(50))));
        assert!(t.elapsed() >= Duration::from_millis(50));
        // A rest isn't cut short, and who comes next still hears that it rang.
        bell.ring();
        assert!(bell.rest(Duration::from_millis(50)));
        assert!(t.elapsed() >= Duration::from_millis(100));
        assert!(bell.wait(None));
        assert!(t.elapsed() < LONG / 2);
    }

    #[test]
    fn closing_ends_every_wait() {
        let bell = Arc::new(Bell::new());
        let t = Instant::now();
        let waits: Vec<_> = [|b: &Bell| b.wait(None), |b: &Bell| b.wait(Some(LONG)), |b: &Bell| b.rest(LONG)]
            .into_iter()
            .map(|w| {
                let b = bell.clone();
                std::thread::spawn(move || w(&b))
            })
            .collect();
        std::thread::sleep(Duration::from_millis(50));
        bell.close();
        assert!(waits.into_iter().all(|w| !w.join().unwrap()));
        assert!(!bell.wait(None) && !bell.rest(LONG) && bell.closed());
        assert!(t.elapsed() < LONG / 2);
    }
}
