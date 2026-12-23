//! What limits the FPS: rules and texts, kept apart from the collection so that they can be tested.

use crate::i18n::{msg, Key, Text};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Cpu,
    Gpu,
    Vram,
    None,
    /// The GPU load reading is missing; without it there is nothing to compare.
    Unknown,
}

/// One reading. Percentages from 0 to 100; missing = no sensor.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reading {
    pub cpu: Option<f64>,
    pub core: Option<f64>,
    /// Busiest thread of the game, in % of one core.
    pub thread: Option<f64>,
    pub gpu: Option<f64>,
    pub vram: Option<f64>,
    pub ram: Option<f64>,
    pub fps: Option<f64>,
}

/// With the GPU above this, it's the limit.
const GPU_FULL: f64 = 95.0;
const VRAM_FULL: f64 = 96.0;
const CORE_FULL: f64 = 92.0;
const THREAD_FULL: f64 = 88.0;
const CPU_FULL: f64 = 90.0;
pub const RAM_HIGH: f64 = 92.0;

pub fn judge(r: &Reading) -> Verdict {
    let over = |v: Option<f64>, limit: f64| v.is_some_and(|v| v >= limit);
    if over(r.vram, VRAM_FULL) {
        return Verdict::Vram;
    }
    if over(r.gpu, GPU_FULL) {
        return Verdict::Gpu;
    }
    if r.gpu.is_none() {
        return Verdict::Unknown;
    }
    if over(r.thread, THREAD_FULL) || over(r.core, CORE_FULL) || over(r.cpu, CPU_FULL) {
        return Verdict::Cpu;
    }
    Verdict::None
}

/// The FPS follows the refresh rate of the monitor (V-Sync) or half of it.
pub fn synced(fps: Option<f64>, hz: Option<u32>) -> Option<u32> {
    let (f, hz) = (fps?, hz.filter(|h| *h >= 30)?);
    [hz, hz / 2].into_iter().find(|h| *h >= 24 && (f - *h as f64).abs() <= (*h as f64 * 0.03).max(1.0))
}

/// Short explanation of the moment.
pub fn explain(v: Verdict, r: &Reading, hz: Option<u32>) -> Text {
    match v {
        Verdict::Gpu => msg::verdict_gpu(),
        Verdict::Cpu if r.thread.is_some_and(|t| t >= THREAD_FULL) => msg::verdict_thread(),
        Verdict::Cpu => msg::verdict_cpu(),
        Verdict::Vram => msg::verdict_vram(),
        Verdict::None => match synced(r.fps, hz) {
            Some(h) => msg::verdict_synced(h),
            None if r.fps.is_some() => msg::verdict_capped(),
            None => msg::verdict_idle(),
        },
        Verdict::Unknown => msg::verdict_unknown(),
    }
}

/// What to do, from the most effective to the least. With headroom and no measured FPS, there is nothing to advise.
pub fn tips(v: Verdict, fps: bool) -> &'static [Key] {
    match v {
        Verdict::None if !fps => &[],
        Verdict::Gpu => &[Key::tip_upscaling, Key::tip_effects, Key::tip_resolution],
        Verdict::Cpu => &[Key::tip_view_distance, Key::tip_close_programs, Key::tip_xmp, Key::tip_raise_quality],
        Verdict::Vram => &[Key::tip_textures, Key::tip_frame_generation, Key::tip_close_gpu_programs],
        Verdict::None => &[Key::tip_uncap, Key::tip_keep_cap],
        Verdict::Unknown => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(cpu: f64, core: f64, gpu: f64, vram: f64) -> Reading {
        Reading { cpu: Some(cpu), core: Some(core), gpu: Some(gpu), vram: Some(vram), ..Default::default() }
    }

    #[test]
    fn points_out_what_limits() {
        assert_eq!(judge(&r(45.0, 70.0, 98.0, 60.0)), Verdict::Gpu);
        assert_eq!(judge(&r(30.0, 99.0, 60.0, 60.0)), Verdict::Cpu);
        // A full thread gives the CPU away even without any core at its limit.
        assert_eq!(judge(&Reading { thread: Some(95.0), ..r(20.0, 65.0, 60.0, 40.0) }), Verdict::Cpu);
        assert_eq!(judge(&r(30.0, 60.0, 97.0, 99.0)), Verdict::Vram);
        assert_eq!(judge(&r(30.0, 60.0, 50.0, 50.0)), Verdict::None);
        // Both at the limit: the GPU is already delivering all it can.
        assert_eq!(judge(&r(95.0, 99.0, 99.0, 50.0)), Verdict::Gpu);
        assert_eq!(judge(&Reading { gpu: None, ..r(95.0, 99.0, 0.0, 50.0) }), Verdict::Unknown);
    }

    #[test]
    fn without_a_game_there_is_no_advice() {
        assert!(tips(Verdict::None, false).is_empty());
        assert!(!tips(Verdict::None, true).is_empty());
        assert!(!tips(Verdict::Gpu, false).is_empty());
    }

    #[test]
    fn recognizes_v_sync() {
        assert_eq!(synced(Some(164.2), Some(165)), Some(165));
        assert_eq!(synced(Some(72.0), Some(144)), Some(72));
        assert_eq!(synced(Some(110.0), Some(144)), None);
        assert_eq!(synced(None, Some(144)), None);
        let text = explain(Verdict::None, &Reading { fps: Some(60.0), ..Default::default() }, Some(60));
        assert!(text.is(Key::verdict_synced) && text.to_string().contains("60 Hz"));
    }
}
