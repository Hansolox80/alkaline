//! Images and audio on this PC: how much memory each format needs, what the resolution, a ControlNet and the LoRAs add, and
//! about how long it takes. The sizes are the ones of the real files. The memory of the drawing follows the formula of
//! ComfyUI, and the times are estimates scaled by the strength of the card, so the interface always says "about".

use super::hardware::{self, Gpu, Hardware};
use crate::core::llm::{Fit, GB};
use crate::core::providers::gpu::Vendor;
use crate::core::{Ctx, Res};
use crate::modules::estimate;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// What ComfyUI leaves free on the card in Windows.
const RESERVE: f64 = 0.9 * GB;
/// Part of the model that has to be on the card even when the rest stays in RAM.
const LEAST: f64 = 0.5 * GB;
/// Typical size of a LoRA. It's mixed into the weights, except with the GGUF formats: this is the worst case.
const LORA: f64 = 0.3 * GB;
/// A step with a ControlNet calculates part of the model twice.
const CONTROL_TIME: f64 = 1.4;
/// Seconds of a step of FLUX.1 dev with 1 megapixel on an RTX 3060, adjusted to published measurements (see the tests).
const STEP: f64 = 2.66;
/// The range around an estimate of time.
const RANGE: (f64, f64) = (0.7, 1.4);

struct Painter {
    id: &'static str,
    name: &'static str,
    maker: &'static str,
    /// On Hugging Face.
    page: &'static str,
    license: &'static str,
    /// The license allows selling what is made with it without asking for another one.
    commercial: bool,
    steps: u32,
    /// Format and size of the part that draws, from the largest to the smallest.
    files: &'static [(&'static str, u64)],
    /// The part that reads the text, in the usual 8-bit file. It leaves the card before the drawing starts.
    encoder: u64,
    vae: u64,
    /// The usual ControlNet. `None` = there isn't one, or the model follows a reference image by itself.
    control: Option<u64>,
    /// Memory of the calculation with 1 megapixel, in GB.
    work: f64,
    /// Time of a step, compared with FLUX.1 dev.
    cost: f64,
}

const PAINTERS: [Painter; 7] = [
    Painter {
        id: "flux-3-klein",
        name: "FLUX.3 Image Klein",
        maker: "Black Forest Labs",
        page: "black-forest-labs/flux-3-image-klein",
        license: "FLUX Kommunity",
        commercial: false,
        steps: 16,
        files: &[
            ("FP16", 11_097_412_512),
            ("Q8_0", 6_092_755_872),
            ("FP8", 5_828_000_000),
            ("NF4", 5_278_000_000),
            ("Q6_K", 4_799_886_240),
            ("Q5_K_M", 4_216_230_816),
            ("Q4_K_M", 3_666_908_064),
        ],
        encoder: 4_859_000_000,
        vae: 336_000_000,
        control: None,
        work: 1.26,
        cost: 0.46,
    },
    Painter {
        id: "z-image-turbo",
        name: "Z-Image Turbo",
        maker: "Alibaba Tongyi",
        page: "Tongyi-MAI/Z-Image-Turbo",
        license: "Apache 2.0",
        commercial: true,
        steps: 8,
        files: &[
            ("FP16", 12_311_939_136),
            ("Q8_0", 7_224_707_136),
            ("FP8", 6_155_000_000),
            ("Q6_K", 5_387_973_696),
            ("Q5_K_M", 4_619_474_496),
            ("NF4", 4_510_000_000),
            ("Q4_K_M", 3_850_130_496),
        ],
        encoder: 5_632_000_000,
        vae: 335_000_000,
        control: Some(2_017_000_000),
        work: 0.96,
        cost: 0.51,
    },
    Painter {
        id: "qwen-image-2.1-turbo",
        name: "Qwen-Image 2.1 Turbo",
        maker: "Qwen",
        page: "Qwen/Qwen-Image-2.1-Turbo",
        license: "Qwen Research",
        commercial: false,
        steps: 8,
        files: &[
            ("FP16", 14_230_275_904),
            ("Q8_0", 7_640_860_480),
            ("FP8", 7_123_000_000),
            ("Q6_K", 6_271_551_296),
            ("Q5_K_M", 5_390_223_168),
            ("Q4_K_M", 4_199_565_120),
        ],
        encoder: 9_350_798_360,
        vae: 676_000_000,
        control: Some(3_779_000_000),
        work: 2.0,
        cost: 0.59,
    },
    Painter {
        id: "flux-2-klein-4b",
        name: "FLUX.2 Klein 4B",
        maker: "Black Forest Labs",
        page: "black-forest-labs/FLUX.2-klein-4B",
        license: "Apache 2.0",
        commercial: true,
        steps: 4,
        files: &[
            ("FP16", 7_751_115_328),
            ("Q8_0", 4_300_644_928),
            ("FP8", 4_071_000_000),
            ("Q6_K", 3_409_125_952),
            ("Q5_K_M", 3_073_368_640),
            ("Q4_K_M", 2_604_311_104),
        ],
        encoder: 3_848_213_998,
        vae: 336_000_000,
        control: None,
        work: 1.26,
        cost: 0.33,
    },
    Painter {
        id: "sdxl",
        name: "SDXL 1.0",
        maker: "Stability AI",
        page: "stabilityai/stable-diffusion-xl-base-1.0",
        license: "OpenRAIL++",
        commercial: true,
        steps: 25,
        // ComfyUI converts the file to 8 bits when it opens it.
        files: &[("FP16", 5_135_000_000), ("FP8", 2_567_000_000)],
        encoder: 1_635_000_000,
        vae: 167_000_000,
        control: Some(2_512_000_000),
        work: 0.55,
        cost: 0.245,
    },
    Painter {
        id: "sd-3.5-medium",
        name: "Stable Diffusion 3.5 Medium",
        maker: "Stability AI",
        page: "stabilityai/stable-diffusion-3.5-medium",
        license: "Stability AI Community",
        commercial: true,
        steps: 28,
        files: &[
            ("FP16", 4_939_379_136),
            ("Q8_0", 2_855_825_856),
            ("Q6_K", 2_317_574_592),
            ("Q5_K_M", 2_067_526_080),
            ("Q4_K_M", 1_787_064_768),
        ],
        encoder: 6_792_000_000,
        vae: 168_000_000,
        control: None,
        work: 1.1,
        cost: 0.41,
    },
    Painter {
        id: "flux-1-dev",
        name: "FLUX.1 dev",
        maker: "Black Forest Labs",
        page: "black-forest-labs/FLUX.1-dev",
        license: "FLUX.1 dev Non-Commercial",
        commercial: false,
        steps: 20,
        files: &[
            ("FP16", 23_802_870_944),
            ("Q8_0", 12_708_281_504),
            ("FP8", 11_902_000_000),
            ("Q6_K", 9_857_000_736),
            ("Q5_K_S", 8_285_267_232),
            ("Q4_K_S", 6_805_988_640),
            ("NF4", 6_699_000_000),
        ],
        encoder: 5_140_000_000,
        vae: 168_000_000,
        control: Some(4_282_000_000),
        work: 1.07,
        cost: 1.0,
    },
];

struct Listener {
    id: &'static str,
    name: &'static str,
    /// On Hugging Face.
    page: &'static str,
    files: &'static [(&'static str, u64)],
    /// Memory of the calculation, in GB: what whisper.cpp uses beyond the file.
    work: f64,
    /// Speed on a card, compared with large-v3 (table of OpenAI).
    gpu: f64,
    /// Work on the CPU, compared with small.
    cpu: f64,
}

/// The files of `ggerganov/whisper.cpp`.
const LISTENERS: [Listener; 6] = [
    Listener {
        id: "tiny",
        name: "Whisper tiny",
        page: "openai/whisper-tiny",
        files: &[("FP16", 78_000_000), ("Q8_0", 44_000_000), ("Q5_1", 32_000_000)],
        work: 0.19,
        gpu: 10.0,
        cpu: 0.2,
    },
    Listener {
        id: "base",
        name: "Whisper base",
        page: "openai/whisper-base",
        files: &[("FP16", 148_000_000), ("Q8_0", 82_000_000), ("Q5_1", 60_000_000)],
        work: 0.24,
        gpu: 7.0,
        cpu: 0.33,
    },
    Listener {
        id: "small",
        name: "Whisper small",
        page: "openai/whisper-small",
        files: &[("FP16", 488_000_000), ("Q8_0", 264_000_000), ("Q5_1", 190_000_000)],
        work: 0.36,
        gpu: 4.0,
        cpu: 1.0,
    },
    Listener {
        id: "medium",
        name: "Whisper medium",
        page: "openai/whisper-medium",
        files: &[("FP16", 1_534_000_000), ("Q8_0", 823_000_000), ("Q5_0", 539_000_000)],
        work: 0.6,
        gpu: 2.0,
        cpu: 3.2,
    },
    Listener {
        id: "large-v3-turbo",
        name: "Whisper large-v3 turbo",
        page: "openai/whisper-large-v3-turbo",
        files: &[("FP16", 1_625_000_000), ("Q8_0", 874_000_000), ("Q5_0", 574_000_000)],
        work: 0.75,
        gpu: 8.0,
        cpu: 3.5,
    },
    Listener {
        id: "large-v3",
        name: "Whisper large-v3",
        page: "openai/whisper-large-v3",
        files: &[("FP16", 3_095_000_000), ("Q5_0", 1_081_000_000)],
        work: 0.8,
        gpu: 1.0,
        cpu: 6.4,
    },
];

/// Hours of audio that large-v3 writes in one hour on an RTX 3060: 13 minutes in 65 seconds on an RTX 3070 Ti, measured by
/// the authors of faster-whisper with whisper.cpp.
const LARGE_ON_3060: f64 = 7.7;
/// The same for small on a CPU with 8 fast cores: 13 minutes in 125 seconds on a Core i7-12700K, same source.
const SMALL_ON_8_CORES: f64 = 6.2;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default)]
pub struct Args {
    pub width: u32,
    pub height: u32,
    pub control: bool,
    pub loras: u32,
}

impl Default for Args {
    fn default() -> Self {
        Self { width: 1024, height: 1024, control: false, loras: 0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Format {
    pub id: &'static str,
    pub bytes: u64,
    /// The file, the calculation, the extras and what stays free for Windows.
    pub total: u64,
    pub fit: Fit,
    /// What comes from the RAM again at every step, because it doesn't fit on the card.
    pub outside: u64,
    /// Estimated range for one image, in seconds. Only when everything fits on the card.
    pub seconds: Option<(f64, f64)>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Painting {
    pub id: &'static str,
    pub name: &'static str,
    pub maker: &'static str,
    pub page: &'static str,
    pub license: &'static str,
    pub commercial: bool,
    pub steps: u32,
    /// The three moments of an image: reading the text, drawing (in `formats`) and turning the result into pixels.
    pub encoder: u64,
    pub work: u64,
    pub decode: u64,
    /// The last moment doesn't fit at once: the program does it in pieces, with a little more time.
    pub tiled: bool,
    pub control: Option<u64>,
    pub formats: Vec<Format>,
    /// The most faithful format that fits on the card.
    pub best: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recording {
    pub id: &'static str,
    pub name: &'static str,
    pub page: &'static str,
    pub formats: Vec<Format>,
    pub best: Option<&'static str>,
    /// Minutes to write down one hour of audio, on the card and on the CPU.
    pub gpu: Option<(f64, f64)>,
    pub cpu: (f64, f64),
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    /// The card that does the work. `null` = there's no dedicated card.
    pub gpu: Option<String>,
    /// Memory of that card, without what Windows keeps.
    pub vram: f64,
    pub images: Vec<Painting>,
    pub audio: Vec<Recording>,
}

/// The card that draws: these programs use one at a time.
fn card(h: &Hardware) -> Option<&Gpu> {
    h.gpus.iter().filter(|g| !g.integrated && g.holds_models()).max_by(|a, b| a.total.total_cmp(&b.total))
}

/// Seconds of one image, when everything is on the card. `index` = strength of the card, with the RTX 3060 at 100.
fn seconds(cost: f64, steps: u32, index: f64, vendor: Vendor, megapixels: f64, control: bool) -> f64 {
    // The Radeon cards take almost twice as long as their strength in games suggests.
    let vendor = if vendor == Vendor::Amd { 1.8 } else { 1.0 };
    let control = if control { CONTROL_TIME } else { 1.0 };
    STEP * cost * steps as f64 * (index / 100.0).powf(-1.3) * megapixels.powf(1.1) * vendor * control
}

fn range(v: f64) -> (f64, f64) {
    (v * RANGE.0, v * RANGE.1)
}

/// Memory to turn the drawing into pixels, by the formula of ComfyUI.
fn decode(pixels: f64) -> f64 {
    2178.0 * pixels * 2.0
}

fn painting(p: &Painter, a: &Args, room: f64, ram: f64, strength: Option<(f64, Vendor)>) -> Painting {
    let pixels = a.width as f64 * a.height as f64;
    let megapixels = pixels / (1024.0 * 1024.0);
    let work = p.work * GB * megapixels;
    let control = a.control && p.control.is_some();
    let extras = if control { p.control.unwrap_or(0) as f64 } else { 0.0 } + a.loras as f64 * LORA;
    let around = work + extras + RESERVE;
    let formats: Vec<Format> = p
        .files
        .iter()
        .map(|(id, bytes)| {
            let total = *bytes as f64 + around;
            let outside = (total - room).max(0.0);
            // The programs keep the text part and the drawing part in RAM, one at a time on the card.
            let in_ram = f64::max(*bytes as f64, p.encoder as f64) + extras;
            let fit = match () {
                _ if room <= 0.0 => Fit::No,
                _ if outside == 0.0 => Fit::Gpu,
                _ if around + LEAST <= room && in_ram <= ram => Fit::Split,
                _ => Fit::No,
            };
            let time =
                strength.filter(|_| fit == Fit::Gpu).map(|(i, v)| seconds(p.cost, p.steps, i, v, megapixels, control));
            Format {
                id,
                bytes: *bytes,
                total: total as u64,
                fit,
                outside: if fit == Fit::Split { outside as u64 } else { 0 },
                seconds: time.map(range),
            }
        })
        .collect();
    let decode = decode(pixels) + p.vae as f64;
    Painting {
        id: p.id,
        name: p.name,
        maker: p.maker,
        page: p.page,
        license: p.license,
        commercial: p.commercial,
        steps: p.steps,
        encoder: p.encoder,
        work: work as u64,
        decode: decode as u64,
        tiled: decode + RESERVE > room,
        control: p.control,
        best: best(&formats),
        formats,
    }
}

/// The first one that fits: the files go from the most faithful to the smallest.
fn best(formats: &[Format]) -> Option<&'static str> {
    formats.iter().find(|f| f.fit == Fit::Gpu).map(|f| f.id)
}

fn recording(l: &Listener, room: f64, ram: f64, strength: Option<(f64, Vendor)>, cores: f64) -> Recording {
    let formats: Vec<Format> = l
        .files
        .iter()
        .map(|(id, bytes)| {
            let total = *bytes as f64 + l.work * GB;
            let fit = match () {
                _ if total + RESERVE <= room => Fit::Gpu,
                _ if total <= ram => Fit::Ram,
                _ => Fit::No,
            };
            Format { id, bytes: *bytes, total: total as u64, fit, outside: 0, seconds: None }
        })
        .collect();
    // Minutes for 60 minutes of audio. A longer list of cores helps less and less.
    let gpu = strength.filter(|_| best(&formats).is_some()).map(|(index, vendor)| {
        let vendor = if vendor == Vendor::Nvidia { 1.0 } else { 1.4 };
        range(60.0 / (LARGE_ON_3060 * l.gpu * index / 100.0) * vendor)
    });
    let cpu = range(60.0 / SMALL_ON_8_CORES * l.cpu / (cores / 8.0).clamp(0.2, 2.0));
    Recording { id: l.id, name: l.name, page: l.page, best: best(&formats), formats, gpu, cpu }
}

pub fn of(h: &Hardware, a: &Args) -> Media {
    let a = Args {
        width: a.width.clamp(256, 4096),
        height: a.height.clamp(256, 4096),
        loras: a.loras.min(8),
        control: a.control,
    };
    let gpu = card(h);
    let room = gpu.map_or(0.0, Gpu::usable);
    let strength = gpu.and_then(|g| Some((estimate::card_index(&g.name, h.portable)?, g.vendor)));
    let ram = h.ram_room().bytes;
    Media {
        gpu: gpu.map(|g| g.name.clone()),
        vram: room,
        images: PAINTERS.iter().map(|p| painting(p, &a, room, ram, strength)).collect(),
        audio: LISTENERS.iter().map(|l| recording(l, room, ram, strength, h.cpu.best as f64)).collect(),
    }
}

pub fn status(ctx: &Arc<Ctx>, a: Args) -> Res<Media> {
    Ok(of(&hardware::read(ctx), &a))
}

#[cfg(test)]
mod tests {
    use super::super::hardware::sample;
    use super::*;

    fn pc(name: &str, vendor: Vendor, gb: f64) -> Hardware {
        let mut h = sample::laptop();
        h.gpus = vec![sample::gpu(name, vendor, gb, 400.0)];
        h.ram.total = 68.0 * GB;
        h.portable = false;
        h
    }

    fn painting<'a>(m: &'a Media, id: &str) -> &'a Painting {
        m.images.iter().find(|p| p.id == id).unwrap()
    }

    fn fit(m: &Media, id: &str, format: &str) -> Fit {
        painting(m, id).formats.iter().find(|f| f.id == format).unwrap().fit
    }

    #[test]
    fn the_times_are_close_to_published_measurements() {
        // Steps per second of SDXL in ComfyUI (its discussion 2970), and of the Radeon cards in Procyon (ComputerBase).
        // Seconds for 20 steps of FLUX.1 dev in FP8 (discussion 9002). All with 1 megapixel.
        let sdxl = [
            ("GeForce RTX 4090", 7.61),
            ("GeForce RTX 4070", 3.21),
            ("GeForce RTX 3090", 3.61),
            ("GeForce RTX 5060 Ti", 3.71),
            ("GeForce RTX 3070 Laptop", 1.73),
            ("Arc B580", 2.54),
            ("Arc A770", 1.52),
            ("Radeon RX 7900 XTX", 3.97),
            ("Radeon RX 7800 XT", 2.37),
        ];
        let flux = [("GeForce RTX 5090", 8.78), ("GeForce RTX 4090", 11.28), ("GeForce RTX 5060 Ti", 25.71)];
        let check = |name: &str, real: f64, cost: f64, steps: u32| {
            let vendor = match () {
                _ if name.contains("Radeon") => Vendor::Amd,
                _ if name.contains("Arc") => Vendor::Intel,
                _ => Vendor::Nvidia,
            };
            let index = estimate::card_index(name, false).unwrap();
            let (low, high) = range(seconds(cost, steps, index, vendor, 1.0, false));
            assert!(low <= real && real <= high, "{name}: {low:.2} to {high:.2} instead of {real:.2}");
        };
        sdxl.iter().for_each(|(n, rate)| check(n, 1.0 / rate, 0.245, 1));
        flux.iter().for_each(|(n, real)| check(n, *real, 1.0, 20));
    }

    #[test]
    fn says_what_fits_on_each_card() {
        let m = of(&pc("NVIDIA GeForce RTX 4090", Vendor::Nvidia, 25.7), &Args::default());
        // The original file of FLUX.1 dev doesn't fit even on 24 GB, and the 8-bit one does.
        assert_eq!((fit(&m, "flux-1-dev", "FP16"), fit(&m, "flux-1-dev", "Q8_0")), (Fit::Split, Fit::Gpu));
        assert_eq!(painting(&m, "sdxl").best, Some("FP16"));
        let m = of(&sample::laptop(), &Args::default());
        assert_eq!((fit(&m, "sdxl", "FP16"), fit(&m, "sdxl", "FP8")), (Fit::Split, Fit::Gpu));
        assert_eq!(fit(&m, "flux-2-klein-4b", "Q4_K_M"), Fit::Gpu);
        // 24 GB of model don't fit in 16 GB of RAM either.
        assert_eq!(fit(&m, "flux-1-dev", "FP16"), Fit::No);
        let f = &painting(&m, "sdxl").formats[0];
        assert!(f.outside > 0 && f.seconds.is_none());
        assert!(m.audio.iter().all(|a| a.best.is_some() && a.gpu.is_some()));
    }

    #[test]
    fn a_larger_image_a_controlnet_and_loras_cost_memory_and_time() {
        let h = pc("NVIDIA GeForce RTX 4090", Vendor::Nvidia, 25.7);
        let first = |a: Args| of(&h, &a).images.iter().find(|p| p.id == "sdxl").unwrap().formats[0].clone();
        let plain = first(Args::default());
        let large = first(Args { width: 1536, height: 1536, ..Default::default() });
        let control = first(Args { control: true, ..Default::default() });
        let loras = first(Args { loras: 2, ..Default::default() });
        assert!(large.total > plain.total && large.seconds.unwrap().0 > plain.seconds.unwrap().0 * 2.0);
        assert!(control.total - plain.total == 2_512_000_000 && control.seconds.unwrap().0 > plain.seconds.unwrap().0);
        assert_eq!((loras.total - plain.total, loras.seconds), (600_000_000, plain.seconds));
        // A size out of the limits doesn't break the math.
        assert!(first(Args { width: 0, height: u32::MAX, control: true, loras: 99 }).total > 0);
    }

    #[test]
    fn without_a_card_there_is_audio_but_no_drawing() {
        let mut h = sample::laptop();
        h.gpus.clear();
        let m = of(&h, &Args::default());
        assert!(
            m.gpu.is_none() && m.images.iter().all(|p| p.best.is_none() && p.formats.iter().all(|f| f.fit == Fit::No))
        );
        let small = m.audio.iter().find(|a| a.id == "small").unwrap();
        assert!(small.gpu.is_none() && small.formats.iter().all(|f| f.fit == Fit::Ram));
        // One hour of audio with small takes about 10 minutes on 8 fast cores.
        assert!((5.0..16.0).contains(&small.cpu.0), "{:?}", small.cpu);
    }

    #[test]
    fn the_tables_are_in_order() {
        for p in &PAINTERS {
            assert!(p.files.windows(2).all(|w| w[0].1 > w[1].1), "{}", p.id);
            assert!(p.page.contains('/') && p.steps > 0);
        }
        for l in &LISTENERS {
            assert!(l.files.windows(2).all(|w| w[0].1 > w[1].1), "{}", l.id);
        }
    }
}
