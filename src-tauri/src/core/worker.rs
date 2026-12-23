//! Trabalho em segundo plano com progresso consultável e cancelamento cooperativo.

use super::error::{ApiError, Res};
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
    /// Uma falha interna interrompeu o último trabalho. Os detalhes vão para `erros.log`.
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
    /// Inicia com um estado novo. Falha se já houver um trabalho em andamento.
    pub fn start(&'static self, name: &str, initial: S, f: impl FnOnce(&'static Self) + Send + 'static) -> Res<()> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Err(ApiError::new("Já existe um teste em andamento."));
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
                // Libera o estado mesmo se `f` entrar em pânico.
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

    /// Cancela e espera terminar.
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

    /// Dorme em fatias curtas; devolve `false` se foi cancelado.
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
    use std::sync::LazyLock;
    use std::time::Duration;

    #[test]
    fn um_por_vez_e_cancelavel() {
        static W: LazyLock<Worker<u32>> = LazyLock::new(Default::default);
        W.start("t", 0, |w| {
            while w.sleep(Duration::from_millis(5)) {
                w.update(|n| *n += 1);
            }
        })
        .unwrap();
        assert!(W.start("t", 0, |_| {}).is_err());
        std::thread::sleep(Duration::from_millis(60));
        assert!(W.stop_and_wait(Duration::from_secs(2)));
        assert!(W.get() > 0);
    }

    #[test]
    fn panico_libera_o_trabalho() {
        static W: LazyLock<Worker<u32>> = LazyLock::new(Default::default);
        W.start("t", 0, |_| panic!("teste")).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert!(!W.is_running());
    }

    #[test]
    fn falha_interna_aparece_no_estado() {
        #[derive(Clone, Default, Serialize)]
        struct S {
            step: u32,
        }
        static W: LazyLock<Worker<S>> = LazyLock::new(Default::default);
        W.start("t", S { step: 7 }, |_| panic!("de propósito")).unwrap();
        assert!(W.stop_and_wait(Duration::from_secs(2)));
        assert_eq!(serde_json::to_string(&W.status()).unwrap(), r#"{"running":false,"crashed":true,"step":7}"#);
        W.start("t", S::default(), |_| {}).unwrap();
        assert!(W.stop_and_wait(Duration::from_secs(2)));
        assert_eq!(serde_json::to_string(&W.status()).unwrap(), r#"{"running":false,"step":0}"#);
    }
}
