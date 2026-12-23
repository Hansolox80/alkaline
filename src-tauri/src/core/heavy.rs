//! Só um teste pesado por vez: dois ao mesmo tempo estragariam o resultado um do outro.

use super::win::Handle;
use super::{ApiError, Res};
use parking_lot::Mutex;
use windows::core::PWSTR;
use windows::Win32::System::Power::{
    PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired, PowerRequestSystemRequired, PowerSetRequest,
};
use windows::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION;
use windows::Win32::System::Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0};

static BUSY: Mutex<Option<&'static str>> = Mutex::new(None);

/// Vaga única de teste. Enquanto existir, o PC não suspende nem apaga a tela.
pub struct Heavy {
    request: Option<Handle>,
}

impl Heavy {
    pub fn begin(name: &'static str) -> Res<Self> {
        let mut b = BUSY.lock();
        if let Some(other) = *b {
            return Err(ApiError::new(format!("Encerre antes o teste em andamento: {other}.")));
        }
        *b = Some(name);
        Ok(Self { request: keep_awake() })
    }

    pub fn current() -> Option<&'static str> {
        *BUSY.lock()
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
    let mut why = super::win::wide("alkaline: teste em andamento");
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

/// Os testes automáticos que usam a vaga rodam em fila.
#[cfg(test)]
pub static TEST: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn um_teste_por_vez() {
        let _g = TEST.lock();
        let a = Heavy::begin("teste A").unwrap();
        assert!(Heavy::begin("teste B").err().unwrap().message.contains("teste A"));
        drop(a);
        assert_eq!(Heavy::current(), None);
        drop(Heavy::begin("teste B").unwrap());
    }
}
