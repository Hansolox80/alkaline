//! LED colors.

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const BLACK: Self = Self::new(0, 0, 0);

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// "#RRGGBB", with or without the "#".
    pub fn parse(s: &str) -> Option<Self> {
        let h = s.trim().trim_start_matches('#');
        if h.len() != 6 || !h.is_ascii() {
            return None;
        }
        let v = u32::from_str_radix(h, 16).ok()?;
        Some(Self::new((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }

    /// Hue in full turns, saturation and brightness from 0 to 1.
    pub fn hsv(h: f32, s: f32, v: f32) -> Self {
        let h = h.rem_euclid(1.0) * 6.0;
        let part = |n: f32| {
            let k = (n + h).rem_euclid(6.0);
            let c = v - v * s * k.min(4.0 - k).clamp(0.0, 1.0);
            (c * 255.0).round() as u8
        };
        Self::new(part(5.0), part(3.0), part(1.0))
    }

    pub fn scaled(self, k: f32) -> Self {
        let f = |c: u8| (c as f32 * k.clamp(0.0, 1.0)).round() as u8;
        Self::new(f(self.r), f(self.g), f(self.b))
    }

    pub fn mix(self, to: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Self::new(f(self.r, to.r), f(self.g, to.g), f(self.b, to.b))
    }

    /// Format used by OpenRGB and Chroma: red in the lowest byte.
    pub fn bgr(self) -> u32 {
        self.r as u32 | (self.g as u32) << 8 | (self.b as u32) << 16
    }

    pub fn from_bgr(v: u32) -> Self {
        Self::new(v as u8, (v >> 8) as u8, (v >> 16) as u8)
    }

    /// Average of the colors, used for the sample in the interface.
    pub fn average(all: &[Self]) -> Option<Self> {
        let n = all.len() as u32;
        if n == 0 {
            return None;
        }
        let f = |get: fn(&Self) -> u8| (all.iter().map(|c| get(c) as u32).sum::<u32>() / n) as u8;
        Some(Self::new(f(|c| c.r), f(|c| c.g), f(|c| c.b)))
    }
}

/// From cold to hot: blue, green, amber and red.
pub fn heat(t: f32) -> Rgb {
    const STOPS: [(f32, Rgb); 4] = [
        (0.0, Rgb::new(0x1E, 0x6B, 0xFF)),
        (0.4, Rgb::new(0x12, 0xC8, 0x5A)),
        (0.7, Rgb::new(0xFF, 0xA0, 0x10)),
        (1.0, Rgb::new(0xFF, 0x18, 0x10)),
    ];
    let t = t.clamp(0.0, 1.0);
    let i = STOPS.iter().rposition(|s| s.0 <= t).unwrap_or(0).min(STOPS.len() - 2);
    let (a, b) = (STOPS[i], STOPS[i + 1]);
    a.1.mix(b.1, (t - a.0) / (b.0 - a.0))
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b))
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Self::parse(&s).ok_or_else(|| de::Error::custom("invalid color, use #RRGGBB"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_colors() {
        assert_eq!(Rgb::parse("#FF8000"), Some(Rgb::new(255, 128, 0)));
        assert_eq!(Rgb::parse(" ff8000 "), Some(Rgb::new(255, 128, 0)));
        assert_eq!(Rgb::parse("#FFF"), None);
        assert_eq!(Rgb::parse("€€abc"), None);
        assert_eq!(serde_json::to_string(&Rgb::new(1, 171, 255)).unwrap(), "\"#01ABFF\"");
        assert!(serde_json::from_str::<Rgb>("\"azul\"").is_err());
        assert_eq!(Rgb::new(1, 2, 3).bgr(), 0x03_02_01);
        assert_eq!(Rgb::from_bgr(0x03_02_01), Rgb::new(1, 2, 3));
    }

    #[test]
    fn hue_goes_full_circle() {
        assert_eq!(Rgb::hsv(0.0, 1.0, 1.0), Rgb::new(255, 0, 0));
        assert_eq!(Rgb::hsv(1.0 / 3.0, 1.0, 1.0), Rgb::new(0, 255, 0));
        assert_eq!(Rgb::hsv(2.0 / 3.0, 1.0, 1.0), Rgb::new(0, 0, 255));
        assert_eq!(Rgb::hsv(1.0, 1.0, 1.0), Rgb::hsv(0.0, 1.0, 1.0));
        assert_eq!(Rgb::hsv(0.3, 0.0, 1.0), Rgb::new(255, 255, 255));
        assert_eq!(Rgb::hsv(0.7, 1.0, 0.0), Rgb::BLACK);
    }

    #[test]
    fn heat_scale() {
        let cold = heat(0.0);
        let hot = heat(1.0);
        assert!(cold.b > cold.r && hot.r > hot.b);
        assert_eq!(heat(-3.0), cold);
        assert_eq!(heat(7.0), hot);
        assert!(heat(0.4).g > 180);
    }

    #[test]
    fn average_and_brightness() {
        assert_eq!(Rgb::average(&[Rgb::new(0, 0, 0), Rgb::new(200, 100, 50)]), Some(Rgb::new(100, 50, 25)));
        assert_eq!(Rgb::average(&[]), None);
        assert_eq!(Rgb::new(200, 100, 50).scaled(0.5), Rgb::new(100, 50, 25));
    }
}
