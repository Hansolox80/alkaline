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
    /// Loading screen, menu or a program that barely draws: nothing to conclude.
    Loading,
    /// The GPU load reading is missing; without it there is nothing to compare.
    Unknown,
}

impl Verdict {
    pub const ALL: [Self; 6] = [Self::Gpu, Self::Cpu, Self::Vram, Self::None, Self::Loading, Self::Unknown];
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
    /// RAM that the card is borrowing, in % of its own memory.
    pub borrowed: Option<f64>,
    pub ram: Option<f64>,
    pub fps: Option<f64>,
    /// Whether almost every frame of the last second took the same time.
    pub steady: Option<bool>,
}

/// With the GPU above this, it's the limit.
const GPU_FULL: f64 = 95.0;
/// Below this the card is waiting: there is no scene being drawn that something could limit.
const GPU_RESTING: f64 = 12.0;
/// The same when the whole processor is busy: that is unpacking data or preparing shaders.
const GPU_WAITING: f64 = 30.0;
/// With fewer frames than this, the game isn't being played.
const FPS_STOPPED: f64 = 10.0;
const VRAM_FULL: f64 = 96.0;
/// Every game borrows some RAM to send data to the card. More than this part of the video memory, it overflowed.
const OVERFLOW: f64 = 10.0;
const CORE_FULL: f64 = 92.0;
const THREAD_FULL: f64 = 88.0;
const CPU_FULL: f64 = 90.0;
pub const RAM_HIGH: f64 = 92.0;

pub fn judge(r: &Reading, hz: Option<u32>) -> Verdict {
    let over = |v: Option<f64>, limit: f64| v.is_some_and(|v| v >= limit);
    let Some(gpu) = r.gpu else { return Verdict::Unknown };
    let stopped = r.fps.is_some_and(|f| f < FPS_STOPPED) && gpu < GPU_FULL;
    if stopped || gpu < GPU_RESTING || gpu < GPU_WAITING && over(r.cpu, CPU_FULL) {
        return Verdict::Loading;
    }
    if over(r.vram, VRAM_FULL) && r.borrowed.is_none_or(|b| b >= OVERFLOW) {
        return Verdict::Vram;
    }
    if gpu >= GPU_FULL {
        return Verdict::Gpu;
    }
    // A limiter waits for the time of the next frame by spinning, and that fills a core without the CPU being short.
    if held(r, hz) {
        return Verdict::None;
    }
    // Another program can fill a core. That one only speaks for the game when its threads can't be read.
    let core = if r.thread.is_some() { over(r.thread, THREAD_FULL) } else { over(r.core, CORE_FULL) };
    if core || over(r.cpu, CPU_FULL) {
        return Verdict::Cpu;
    }
    Verdict::None
}

/// The frames come out at a fixed pace, which only a limiter or V-Sync does.
fn held(r: &Reading, hz: Option<u32>) -> bool {
    r.steady.unwrap_or(synced(r.fps, hz).is_some())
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
            None if r.steady == Some(true) => msg::verdict_held(),
            None if r.fps.is_some() => msg::verdict_capped(),
            None => msg::verdict_idle(),
        },
        Verdict::Loading => msg::verdict_loading(),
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
        Verdict::Loading | Verdict::Unknown => &[],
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
        let judge = |r: &Reading| judge(r, Some(144));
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

    /// Unpacking data and preparing shaders takes every core while the card waits. It isn't the CPU holding the game.
    #[test]
    fn a_loading_screen_is_not_a_limit() {
        let judge = |r: &Reading| judge(r, Some(144));
        assert_eq!(judge(&r(97.0, 100.0, 22.0, 60.0)), Verdict::Loading);
        assert_eq!(judge(&Reading { thread: Some(99.0), ..r(30.0, 99.0, 4.0, 60.0) }), Verdict::Loading);
        // Frames hardly come out, whatever the card is doing.
        let stuck = Reading { fps: Some(3.0), thread: Some(99.0), ..r(40.0, 99.0, 45.0, 60.0) };
        assert_eq!(judge(&stuck), Verdict::Loading);
        // A very heavy scene also has few frames, but the card is at work.
        assert_eq!(judge(&Reading { fps: Some(7.0), ..r(20.0, 40.0, 99.0, 60.0) }), Verdict::Gpu);
        // An old processor with every core taken, in a game that draws.
        assert_eq!(judge(&Reading { fps: Some(52.0), ..r(98.0, 100.0, 45.0, 60.0) }), Verdict::Cpu);
        assert!(tips(Verdict::Loading, true).is_empty());
    }

    /// Limiters wait for the time of the next frame by spinning, which fills a whole core.
    #[test]
    fn a_frame_limit_is_not_the_cpu_at_its_limit() {
        let spinning = |fps, steady| Reading { fps, steady, thread: Some(99.0), ..r(20.0, 99.0, 60.0, 50.0) };
        assert_eq!(judge(&spinning(Some(143.9), Some(true)), Some(144)), Verdict::None);
        assert_eq!(
            judge(&spinning(Some(90.0), Some(true)), Some(144)),
            Verdict::None,
            "a limit that isn't the monitor's"
        );
        assert_eq!(judge(&spinning(Some(90.0), Some(false)), Some(144)), Verdict::Cpu);
        // The FPS passes by the refresh rate, but each frame takes a different time.
        assert_eq!(judge(&spinning(Some(143.0), Some(false)), Some(144)), Verdict::Cpu);
        // Without the frames, only the threads tell.
        assert_eq!(judge(&spinning(None, None), Some(144)), Verdict::Cpu);
        // A steady pace with the card full is still the card.
        assert_eq!(
            judge(&Reading { steady: Some(true), fps: Some(60.0), ..r(20.0, 50.0, 99.0, 50.0) }, None),
            Verdict::Gpu
        );
        let text = explain(Verdict::None, &spinning(Some(90.0), Some(true)), Some(144));
        assert!(text.is(Key::verdict_held), "{text}");
    }

    /// Many games fill the memory with textures that they may need. It only hurts when it overflows into the RAM.
    #[test]
    fn a_full_video_memory_only_counts_when_it_overflows() {
        let full = |borrowed| Reading { borrowed, ..r(30.0, 60.0, 98.0, 99.0) };
        assert_eq!(judge(&full(Some(3.0)), None), Verdict::Gpu);
        assert_eq!(judge(&full(Some(25.0)), None), Verdict::Vram);
        assert_eq!(judge(&full(None), None), Verdict::Vram, "without that reading, the full memory is what there is");
    }

    /// Another program can take a core for itself. What counts is the busiest thread of the game.
    #[test]
    fn another_program_on_a_core_is_not_the_game() {
        let thread = |thread| Reading { thread, ..r(25.0, 100.0, 60.0, 50.0) };
        assert_eq!(judge(&thread(Some(40.0)), None), Verdict::None);
        assert_eq!(judge(&thread(None), None), Verdict::Cpu, "without the threads, the busiest core is what there is");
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
