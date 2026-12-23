//! Volume going out through the default speaker or headphones. It only reads the Windows meter and never records sound.

use super::error::Res;
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};

/// How often it checks whether the default output changed (headphones plugged in, for example).
const RECHECK: Duration = Duration::from_secs(3);

/// Uses COM on the thread where it was created; it can't be moved to another.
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

    /// Peak right now, from 0 to 1. Missing = no sound output.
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

/// The ear perceives volume on a logarithmic scale: from -45 dB (silence) to 0 dB (maximum).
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
    fn volume_scale() {
        assert_eq!(loudness(0.0), 0.0);
        assert_eq!(loudness(1.0), 1.0);
        assert!(loudness(0.1) > 0.5 && loudness(0.1) < 0.6);
        assert_eq!(loudness(0.001), 0.0);
    }

    #[test]
    fn meter_opens_and_closes_without_a_sound_output() {
        let mut m = Meter::open();
        if let Some(v) = m.peak() {
            assert!((0.0..=1.0).contains(&v));
        }
    }
}
