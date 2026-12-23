//! Volume que está saindo na caixa ou no fone padrão. Lê só o medidor do Windows, sem gravar som.

use super::error::Res;
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};

/// De quanto em quanto tempo confere se a saída padrão mudou (fone conectado, por exemplo).
const RECHECK: Duration = Duration::from_secs(3);

/// Usa COM na thread em que foi criado; não pode ser movido para outra.
pub struct Meter {
    meter: Option<IAudioMeterInformation>,
    checked: Instant,
    com: bool,
}

impl Meter {
    pub fn open() -> Self {
        let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        Self { meter: endpoint().ok(), checked: Instant::now(), com }
    }

    /// Pico do momento, de 0 a 1. Ausente = nenhuma saída de som.
    pub fn peak(&mut self) -> Option<f32> {
        if self.checked.elapsed() > RECHECK {
            self.checked = Instant::now();
            self.meter = endpoint().ok();
        }
        let v = unsafe { self.meter.as_ref()?.GetPeakValue() };
        if v.is_err() {
            self.meter = None;
        }
        v.ok().map(|v| v.clamp(0.0, 1.0))
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        self.meter = None;
        if self.com {
            unsafe { CoUninitialize() };
        }
    }
}

fn endpoint() -> Res<IAudioMeterInformation> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)?;
        Ok(all.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?)
    }
}

/// O ouvido percebe volume em escala logarítmica: de -45 dB (silêncio) a 0 dB (máximo).
pub fn loudness(peak: f32) -> f32 {
    if peak <= 0.0 {
        return 0.0;
    }
    ((20.0 * peak.log10() + 45.0) / 45.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escala_de_volume() {
        assert_eq!(loudness(0.0), 0.0);
        assert_eq!(loudness(1.0), 1.0);
        assert!(loudness(0.1) > 0.5 && loudness(0.1) < 0.6);
        assert_eq!(loudness(0.001), 0.0);
    }

    #[test]
    fn medidor_abre_e_fecha_sem_saida_de_som() {
        let mut m = Meter::open();
        if let Some(v) = m.peak() {
            assert!((0.0..=1.0).contains(&v));
        }
    }
}
