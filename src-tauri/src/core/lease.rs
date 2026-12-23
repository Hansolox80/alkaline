//! Recurso caro que só existe enquanto alguém o consulta.
//!
//! Sessões ETW, coletores PDH e afins são criados na primeira consulta e liberados sozinhos quando a
//! tela para de perguntar, seja por troca de aba, janela minimizada ou queda da interface.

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

    /// Renova o prazo e devolve o recurso, criando-o se necessário.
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

    /// Consulta sem renovar.
    pub fn peek(&self) -> Option<Arc<T>> {
        self.slot.lock().as_ref().map(|(v, _)| v.clone())
    }

    pub fn release(&self) {
        // Solta fora do bloqueio: encerrar uma sessão pode demorar.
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
                // Liberado antes ou substituído por outro, que tem a própria vigilância.
                _ => return,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expira_sem_consulta_e_renova_com_consulta() {
        static L: Leased<u32> = Leased::new(Duration::from_millis(150));
        let a = L.get(|| Ok(1)).unwrap();
        for _ in 0..4 {
            std::thread::sleep(Duration::from_millis(60));
            assert!(Arc::ptr_eq(&a, &L.get(|| Ok(2)).unwrap()));
        }
        std::thread::sleep(Duration::from_millis(500));
        assert!(L.peek().is_none());
        assert_eq!(*L.get(|| Ok(3)).unwrap(), 3);
        L.release();
        assert!(L.peek().is_none());
    }
}
