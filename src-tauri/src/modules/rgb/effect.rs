//! Effects calculated by alkaline: they take the readings of the moment and return the color of each LED.

use super::color::{heat, Rgb};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    #[default]
    Fixed,
    Breathing,
    Rainbow,
    CpuTemp,
    GpuTemp,
    CpuLoad,
    Audio,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Look {
    pub effect: Effect,
    pub color: Rgb,
    /// 0 to 100.
    pub brightness: u8,
    /// 1 to 100.
    pub speed: u8,
}

impl Default for Look {
    fn default() -> Self {
        Self { effect: Effect::Fixed, color: Rgb::new(255, 255, 255), brightness: 80, speed: 40 }
    }
}

/// Readings of the moment. Missing = the PC doesn't report it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Inputs {
    /// Seconds since the start; keeps every component in step.
    pub time: f64,
    pub cpu_temp: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub cpu_load: Option<f32>,
    /// Volume playing right now, from 0 to 1.
    pub audio: Option<f32>,
}

impl Look {
    pub fn sane(mut self) -> Self {
        self.brightness = self.brightness.min(100);
        self.speed = self.speed.clamp(1, 100);
        self
    }

    /// Interval between frames. Without an interval, the color is sent once.
    pub fn period(&self) -> Option<Duration> {
        match self.effect {
            Effect::Fixed | Effect::Off => None,
            Effect::Breathing | Effect::Rainbow | Effect::Audio => Some(Duration::from_millis(40)),
            Effect::CpuTemp | Effect::GpuTemp | Effect::CpuLoad => Some(Duration::from_millis(250)),
        }
    }

    pub fn animated(&self) -> bool {
        self.period().is_some()
    }

    /// Length of one cycle, in seconds: from 10 (slow) to 1 (fast).
    fn cycle(&self) -> f64 {
        10.0 * 0.1f64.powf((self.speed.clamp(1, 100) - 1) as f64 / 99.0)
    }

    /// Calculates the color of each LED. `pos` brings the position of each one, from 0 (left) to 1 (right).
    pub fn frame(&self, now: &Inputs, pos: &[f32], out: &mut Vec<Rgb>) {
        let light = self.brightness.min(100) as f32 / 100.0;
        let phase = (now.time / self.cycle()).fract() as f32;
        // Without a reading, the component keeps the chosen color instead of pretending to know a temperature.
        let scale = |v: Option<f32>, lo: f32, hi: f32| v.map_or(self.color, |v| heat((v - lo) / (hi - lo)));
        let one = match self.effect {
            Effect::Off => Rgb::BLACK,
            Effect::Fixed => self.color.scaled(light),
            Effect::Breathing => {
                // The eye perceives brightness on a non-linear scale; the square smooths the rise.
                let k = 0.5 - 0.5 * (phase * TAU).cos();
                self.color.scaled(light * k * k)
            }
            Effect::CpuTemp => scale(now.cpu_temp, 40.0, 90.0).scaled(light),
            Effect::GpuTemp => scale(now.gpu_temp, 40.0, 85.0).scaled(light),
            Effect::CpuLoad => scale(now.cpu_load, 0.0, 100.0).scaled(light),
            Effect::Audio => self.color.scaled(light * now.audio.map_or(1.0, |a| 0.06 + 0.94 * a)),
            Effect::Rainbow => {
                // Parts with few LEDs change together; strips and keyboards show the wave.
                let span = (pos.len() as f32 / 12.0).min(1.0);
                out.extend(pos.iter().map(|p| Rgb::hsv(phase + p * span, 1.0, light)));
                return;
            }
        };
        out.extend(std::iter::repeat_n(one, pos.len()));
    }
}

/// Moves a value towards the target without jumps: the color slides when the temperature changes.
pub fn ease(from: Option<f32>, to: Option<f32>, k: f32) -> Option<f32> {
    match (from, to) {
        (Some(a), Some(b)) if (b - a).abs() > 0.05 => Some(a + (b - a) * k.clamp(0.0, 1.0)),
        _ => to,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(effect: Effect) -> Look {
        Look { effect, color: Rgb::new(200, 100, 50), brightness: 100, speed: 50 }
    }
    fn frame(l: Look, i: &Inputs, n: usize) -> Vec<Rgb> {
        let pos: Vec<f32> = (0..n).map(|x| x as f32 / n.max(2).saturating_sub(1) as f32).collect();
        let mut v = vec![];
        l.frame(i, &pos, &mut v);
        v
    }

    #[test]
    fn a_fixed_color_respects_brightness_and_does_not_animate() {
        let l = Look { brightness: 50, ..look(Effect::Fixed) };
        assert_eq!(frame(l, &Inputs::default(), 3), vec![Rgb::new(100, 50, 25); 3]);
        assert!(!l.animated());
        assert_eq!(frame(look(Effect::Off), &Inputs::default(), 2), vec![Rgb::BLACK; 2]);
    }

    #[test]
    fn breathing_goes_from_dark_to_full() {
        let l = look(Effect::Breathing);
        let at = |k: f64| frame(l, &Inputs { time: l.cycle() * k, ..Default::default() }, 1)[0];
        assert_eq!(at(0.0), Rgb::BLACK);
        assert_eq!(at(0.5), l.color);
        assert!(at(0.25).r < 100);
    }

    #[test]
    fn speed_shortens_the_cycle() {
        let c = |speed| Look { speed, ..look(Effect::Rainbow) }.cycle();
        assert!((c(1) - 10.0).abs() < 1e-9 && (c(100) - 1.0).abs() < 1e-9);
        assert!(c(50) < c(20));
    }

    #[test]
    fn rainbow_only_spreads_on_long_parts() {
        let strip = frame(look(Effect::Rainbow), &Inputs::default(), 24);
        assert_eq!(strip[0], Rgb::new(255, 0, 0));
        assert!(strip[12].g > 0 || strip[12].b > 0);
        let single = frame(look(Effect::Rainbow), &Inputs::default(), 1);
        assert_eq!(single, vec![Rgb::new(255, 0, 0)]);
    }

    #[test]
    fn temperature_without_a_reading_uses_the_chosen_color() {
        let l = look(Effect::CpuTemp);
        assert_eq!(frame(l, &Inputs::default(), 1)[0], l.color);
        let hot = frame(l, &Inputs { cpu_temp: Some(95.0), ..Default::default() }, 1)[0];
        let cold = frame(l, &Inputs { cpu_temp: Some(30.0), ..Default::default() }, 1)[0];
        assert!(hot.r > hot.b && cold.b > cold.r);
    }

    #[test]
    fn audio_follows_the_volume() {
        let at = |a| frame(look(Effect::Audio), &Inputs { audio: Some(a), ..Default::default() }, 1)[0];
        assert_eq!(at(1.0), Rgb::new(200, 100, 50));
        assert!(at(0.0).r < 20 && at(0.5).r > at(0.2).r);
    }

    #[test]
    fn smooth_transition() {
        assert_eq!(ease(None, Some(50.0), 0.3), Some(50.0));
        assert_eq!(ease(Some(50.0), None, 0.3), None);
        assert_eq!(ease(Some(50.0), Some(60.0), 0.5), Some(55.0));
        assert_eq!(ease(Some(50.0), Some(50.01), 0.5), Some(50.01));
    }

    #[test]
    fn values_out_of_range_are_corrected() {
        let l = Look { brightness: 250, speed: 0, ..look(Effect::Fixed) }.sane();
        assert_eq!((l.brightness, l.speed), (100, 1));
    }
}
