//! Memory of graphics cards, from the official specifications. It feeds the upgrade simulator and stands in for the cards
//! whose bandwidth can't be measured or calculated, such as one that is asleep.

use crate::modules::estimate;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Card {
    pub name: &'static str,
    /// GB.
    pub vram: f64,
    /// GB/s.
    pub gbps: f64,
}

const fn c(name: &'static str, vram: f64, gbps: f64) -> Card {
    Card { name, vram, gbps }
}

/// Cards sold in more than one size appear once for each.
pub static CARDS: [Card; 110] = [
    c("GeForce RTX 5090", 32.0, 1792.0),
    c("GeForce RTX 5080", 16.0, 960.0),
    c("GeForce RTX 5070 Ti", 16.0, 896.0),
    c("GeForce RTX 5070", 12.0, 672.0),
    c("GeForce RTX 5060 Ti", 16.0, 448.0),
    c("GeForce RTX 5060 Ti", 8.0, 448.0),
    c("GeForce RTX 5060", 8.0, 448.0),
    c("GeForce RTX 5050", 8.0, 320.0),
    c("GeForce RTX 4090", 24.0, 1008.0),
    c("GeForce RTX 4080 SUPER", 16.0, 736.0),
    c("GeForce RTX 4080", 16.0, 717.0),
    c("GeForce RTX 4070 Ti SUPER", 16.0, 672.0),
    c("GeForce RTX 4070 Ti", 12.0, 504.0),
    c("GeForce RTX 4070 SUPER", 12.0, 504.0),
    c("GeForce RTX 4070", 12.0, 504.0),
    c("GeForce RTX 4060 Ti", 16.0, 288.0),
    c("GeForce RTX 4060 Ti", 8.0, 288.0),
    c("GeForce RTX 4060", 8.0, 272.0),
    c("GeForce RTX 3090 Ti", 24.0, 1008.0),
    c("GeForce RTX 3090", 24.0, 936.0),
    c("GeForce RTX 3080 Ti", 12.0, 912.0),
    c("GeForce RTX 3080", 10.0, 760.0),
    c("GeForce RTX 3070 Ti", 8.0, 608.0),
    c("GeForce RTX 3070", 8.0, 448.0),
    c("GeForce RTX 3060 Ti", 8.0, 448.0),
    c("GeForce RTX 3060", 12.0, 360.0),
    c("GeForce RTX 3050", 8.0, 224.0),
    c("GeForce RTX 2080 Ti", 11.0, 616.0),
    c("GeForce RTX 2080 SUPER", 8.0, 496.0),
    c("GeForce RTX 2080", 8.0, 448.0),
    c("GeForce RTX 2070 SUPER", 8.0, 448.0),
    c("GeForce RTX 2070", 8.0, 448.0),
    c("GeForce RTX 2060 SUPER", 8.0, 448.0),
    c("GeForce RTX 2060", 6.0, 336.0),
    c("GeForce GTX 1660 Ti", 6.0, 288.0),
    c("GeForce GTX 1660 SUPER", 6.0, 336.0),
    c("GeForce GTX 1660", 6.0, 192.0),
    c("GeForce GTX 1650 SUPER", 4.0, 192.0),
    c("GeForce GTX 1650", 4.0, 128.0),
    c("GeForce GTX 1080 Ti", 11.0, 484.0),
    c("GeForce GTX 1080", 8.0, 320.0),
    c("GeForce GTX 1070 Ti", 8.0, 256.0),
    c("GeForce GTX 1070", 8.0, 256.0),
    c("GeForce GTX 1060 6GB", 6.0, 192.0),
    c("GeForce GTX 1060", 6.0, 192.0),
    c("GeForce RTX 5090 Laptop", 24.0, 896.0),
    c("GeForce RTX 5080 Laptop", 16.0, 896.0),
    c("GeForce RTX 5070 Ti Laptop", 12.0, 672.0),
    c("GeForce RTX 4090 Laptop", 16.0, 576.0),
    c("GeForce RTX 4080 Laptop", 12.0, 432.0),
    c("GeForce RTX 4070 Laptop", 8.0, 256.0),
    c("GeForce RTX 4060 Laptop", 8.0, 256.0),
    c("GeForce RTX 4050 Laptop", 6.0, 192.0),
    c("GeForce RTX 3080 Ti Laptop", 16.0, 512.0),
    c("GeForce RTX 3080 Laptop", 8.0, 448.0),
    c("GeForce RTX 3070 Ti Laptop", 8.0, 448.0),
    c("GeForce RTX 3070 Laptop", 8.0, 448.0),
    c("GeForce RTX 3060 Laptop", 6.0, 336.0),
    c("GeForce RTX 3050 Ti Laptop", 4.0, 192.0),
    c("GeForce RTX 3050 Laptop", 4.0, 192.0),
    c("GeForce RTX 2080 Laptop", 8.0, 448.0),
    c("GeForce RTX 2070 Laptop", 8.0, 448.0),
    c("GeForce RTX 2060 Laptop", 6.0, 336.0),
    c("Radeon RX 9070 XT", 16.0, 640.0),
    c("Radeon RX 9070", 16.0, 640.0),
    c("Radeon RX 9070 GRE", 12.0, 432.0),
    c("Radeon RX 9060 XT", 16.0, 320.0),
    c("Radeon RX 9060 XT", 8.0, 320.0),
    c("Radeon RX 9060", 8.0, 288.0),
    c("Radeon RX 9050", 8.0, 288.0),
    c("Radeon RX 7900 XTX", 24.0, 960.0),
    c("Radeon RX 7900 XT", 20.0, 800.0),
    c("Radeon RX 7900 GRE", 16.0, 576.0),
    c("Radeon RX 7800 XT", 16.0, 624.0),
    c("Radeon RX 7700 XT", 12.0, 432.0),
    c("Radeon RX 7600 XT", 16.0, 288.0),
    c("Radeon RX 7600", 8.0, 288.0),
    c("Radeon RX 6950 XT", 16.0, 576.0),
    c("Radeon RX 6900 XT", 16.0, 512.0),
    c("Radeon RX 6800 XT", 16.0, 512.0),
    c("Radeon RX 6800", 16.0, 512.0),
    c("Radeon RX 6750 XT", 12.0, 432.0),
    c("Radeon RX 6700 XT", 12.0, 384.0),
    c("Radeon RX 6700", 10.0, 320.0),
    c("Radeon RX 6650 XT", 8.0, 280.0),
    c("Radeon RX 6600 XT", 8.0, 256.0),
    c("Radeon RX 6600", 8.0, 224.0),
    c("Radeon RX 6500 XT", 4.0, 144.0),
    c("Radeon RX 5700 XT", 8.0, 448.0),
    c("Radeon RX 5700", 8.0, 448.0),
    c("Radeon RX 5600 XT", 6.0, 288.0),
    c("Radeon RX 5500 XT", 8.0, 224.0),
    c("Radeon VII", 16.0, 1024.0),
    c("Radeon RX Vega 64", 8.0, 484.0),
    c("Radeon RX Vega 56", 8.0, 410.0),
    c("Radeon RX 590", 8.0, 256.0),
    c("Radeon RX 580", 8.0, 256.0),
    c("Radeon RX 480", 8.0, 256.0),
    c("Radeon RX 570", 4.0, 224.0),
    c("Arc B580", 12.0, 456.0),
    c("Arc B570", 10.0, 380.0),
    c("Arc A770", 16.0, 560.0),
    c("Arc A750", 8.0, 512.0),
    c("Arc A580", 8.0, 512.0),
    c("Arc A380", 6.0, 186.0),
    c("Arc Pro B70", 32.0, 608.0),
    c("Arc Pro B65", 32.0, 608.0),
    c("Arc Pro B60", 24.0, 456.0),
    c("Arc Pro B50", 16.0, 224.0),
    c("RTX PRO 6000 Blackwell", 96.0, 1792.0),
];

/// Cards worth comparing in the simulator: sold for desktops, with at least 8 GB, from the last generations.
pub fn upgrades() -> impl Iterator<Item = &'static Card> {
    const LINES: [&str; 8] = [
        "GeForce RTX 50",
        "GeForce RTX 40",
        "GeForce RTX 3090",
        "Radeon RX 90",
        "Radeon RX 7",
        "Arc B",
        "Arc Pro",
        "RTX PRO",
    ];
    let also = |c: &Card| c.name == "GeForce RTX 3060";
    CARDS.iter().filter(move |c| {
        c.vram >= 8.0 && !c.name.contains("Laptop") && (LINES.iter().any(|l| c.name.starts_with(l)) || also(c))
    })
}

fn plain(name: &str) -> String {
    let n = name.to_lowercase().replace("(tm)", "").replace("(r)", "").replace("nvidia", "").replace("amd", "");
    n.replace("intel", "").replace("graphics", "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The card with the name that Windows shows. With more than one size, the closest one.
pub fn find(name: &str, vram_gb: f64, portable: bool) -> Option<Card> {
    let known = estimate::card_name(name, portable);
    let same = |c: &&Card| known.map_or_else(|| plain(c.name) == plain(name), |k| k == c.name);
    CARDS
        .iter()
        .filter(same)
        .min_by(|a, b| (a.vram - vram_gb).abs().total_cmp(&(b.vram - vram_gb).abs()))
        // A size this list doesn't know has another bandwidth.
        .filter(|c| (c.vram - vram_gb).abs() <= c.vram * 0.1)
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_by_the_name_that_windows_shows() {
        let of = |n: &str, v: f64, p: bool| find(n, v, p).map(|c| (c.name, c.gbps));
        assert_eq!(of("NVIDIA GeForce RTX 3060 Laptop GPU", 6.0, true), Some(("GeForce RTX 3060 Laptop", 336.0)));
        assert_eq!(of("NVIDIA GeForce RTX 3060", 11.9, false), Some(("GeForce RTX 3060", 360.0)));
        // The 8 GB version of the RTX 3060 has a narrower bus.
        assert_eq!(of("NVIDIA GeForce RTX 3060", 8.0, false), None);
        assert_eq!(of("NVIDIA GeForce RTX 5060 Ti", 7.9, false), Some(("GeForce RTX 5060 Ti", 448.0)));
        assert_eq!(of("AMD Radeon RX 7900 XTX", 24.0, false), Some(("Radeon RX 7900 XTX", 960.0)));
        assert_eq!(of("Intel(R) Arc(TM) B580 Graphics", 11.9, false), Some(("Arc B580", 456.0)));
        assert_eq!(of("Intel(R) Arc(TM) Pro B60 Graphics", 24.0, false), Some(("Arc Pro B60", 456.0)));
        assert_eq!(of("NVIDIA RTX PRO 6000 Blackwell", 95.6, false), Some(("RTX PRO 6000 Blackwell", 1792.0)));
        assert_eq!(of("Microsoft Basic Render Driver", 0.0, false), None);
    }

    #[test]
    fn the_table_has_no_repetition_or_absurd_value() {
        for (i, a) in CARDS.iter().enumerate() {
            assert!(CARDS[..i].iter().all(|b| b.name != a.name || b.vram != a.vram), "{}", a.name);
            assert!((4.0..=96.0).contains(&a.vram) && (100.0..=1800.0).contains(&a.gbps), "{}", a.name);
        }
        let list: Vec<_> = upgrades().map(|c| c.name).collect();
        assert!(list.len() > 30 && list.contains(&"GeForce RTX 5090") && list.contains(&"GeForce RTX 3060"));
        assert!(!list.iter().any(|n| n.contains("Laptop")));
    }
}
