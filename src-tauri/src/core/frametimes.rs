//! Smoothness statistics from the duration of each frame.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Smoothness {
    pub avg: f64,
    /// Average FPS of the slowest 1% of frames.
    pub low1: f64,
    /// Average FPS of the slowest 0.1% of frames.
    pub low01: f64,
}

/// `None` with fewer than 10 frames: there is nothing to conclude.
pub fn smoothness(ms: &[f32]) -> Option<Smoothness> {
    let mut v: Vec<f64> = ms.iter().map(|m| *m as f64).filter(|m| *m > 0.0).collect();
    if v.len() < 10 {
        return None;
    }
    v.sort_by(|a, b| b.total_cmp(a));
    let fps = |part: &[f64]| 1000.0 * part.len() as f64 / part.iter().sum::<f64>();
    let worst = |per: usize| fps(&v[..v.len().div_ceil(per)]);
    Some(Smoothness { avg: fps(&v), low1: worst(100), low01: worst(1000) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stutters_show_up_in_the_1_percent() {
        assert_eq!(smoothness(&[16.0; 9]), None);
        let s = smoothness(&[10.0; 1000]).unwrap();
        assert!((s.avg - 100.0).abs() < 1e-9 && (s.low1 - 100.0).abs() < 1e-9);
        let mut v = [10.0f32; 1000];
        (v[3], v[500]) = (50.0, 100.0);
        let s = smoothness(&v).unwrap();
        assert!((s.avg - 1000.0 * 1000.0 / 10130.0).abs() < 1e-6);
        assert!((s.low1 - 1000.0 * 10.0 / 230.0).abs() < 1e-6);
        assert!((s.low01 - 10.0).abs() < 1e-9);
    }
}
