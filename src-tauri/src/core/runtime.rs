//! The llama.cpp programs that run AI models on this PC. alkaline downloads the official builds (`modules::components`)
//! and the Local AI pillar uses them. Each build lives in its own folder, with a note of what it is.

use super::paths::{read_json, write_json, Paths};
use super::providers::gpu::Vendor;
use super::providers::nvml::public_version;
use super::sys::devices;
use super::{win, Res};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use windows::core::GUID;

const DISPLAY: GUID = GUID::from_u128(0x4d36e968_e325_11ce_bfc1_08002be10318);
const NOTE: &str = "alkaline.json";
pub const SERVER: &str = "llama-server.exe";

/// What does the math. Every official build also brings the CPU code for all processors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    /// GeForce RTX, GTX 16 and newer, with driver 580 or newer.
    Cuda13,
    /// Older NVIDIA cards, from the GTX 900 on.
    Cuda12,
    Vulkan,
    Cpu,
}

impl Backend {
    pub const ALL: [Self; 4] = [Self::Cuda13, Self::Cuda12, Self::Vulkan, Self::Cpu];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cuda13 => "CUDA 13",
            Self::Cuda12 => "CUDA 12",
            Self::Vulkan => "Vulkan",
            Self::Cpu => "CPU",
        }
    }

    pub fn is_cuda(self) -> bool {
        matches!(self, Self::Cuda13 | Self::Cuda12)
    }
}

/// One build of llama.cpp in this PC.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Build {
    /// Number of the official build, such as "b13368".
    pub tag: String,
    pub backend: Backend,
    /// Size on the drive.
    pub bytes: u64,
    #[serde(skip)]
    pub dir: PathBuf,
}

impl Build {
    pub fn number(&self) -> u32 {
        number(&self.tag).unwrap_or(0)
    }

    pub fn exe(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
}

/// "b13368" → 13368
pub fn number(tag: &str) -> Option<u32> {
    tag.strip_prefix('b')?.parse().ok()
}

/// Everything that alkaline downloads and can download again: `%LOCALAPPDATA%\alkaline\runtime\`.
pub fn folder(paths: &Paths) -> PathBuf {
    paths.local.join("runtime")
}

pub fn llama_folder(paths: &Paths) -> PathBuf {
    folder(paths).join("llama")
}

pub fn builds(paths: &Paths) -> Vec<Build> {
    builds_in(&llama_folder(paths))
}

/// The builds ready to use, the newest first. A folder without the note is an extraction that didn't finish.
pub fn builds_in(folder: &Path) -> Vec<Build> {
    let Ok(dir) = std::fs::read_dir(folder) else { return vec![] };
    let mut all: Vec<Build> = dir
        .filter_map(|e| {
            let dir = e.ok()?.path();
            let build: Build = read_json(&dir.join(NOTE))?;
            dir.join(SERVER).is_file().then_some(Build { dir, ..build })
        })
        .collect();
    all.sort_by_key(|b| (std::cmp::Reverse(b.number()), b.backend as u8));
    all
}

/// Is one of its programs open?
pub fn in_use(build: &Build) -> bool {
    let ours = |p: &win::ProcEntry| {
        p.name.to_lowercase().starts_with("llama-")
            && win::process_path(p.pid).is_some_and(|path| Path::new(&path).starts_with(&build.dir))
    };
    win::processes().iter().any(ours)
}

/// Marks an extracted folder as a complete build.
pub fn sign(dir: &Path, tag: &str, backend: Backend, bytes: u64) -> Res<()> {
    let build = Build { tag: tag.into(), backend, bytes, dir: PathBuf::new() };
    Ok(write_json(&dir.join(NOTE), &build)?)
}

/// What decides the build for a graphics card. None of it wakes up a card that is asleep.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub vendor: Vendor,
    pub device_id: u32,
    /// Version published by NVIDIA, such as 581.42.
    pub driver: Option<f64>,
}

impl Card {
    /// First NVIDIA generation that CUDA 13 supports: Turing, whose device ids start here.
    fn turing_or_newer(&self) -> bool {
        self.device_id >= 0x1E00
    }

    /// First one with the CUDA features that llama.cpp uses: Maxwell.
    fn maxwell_or_newer(&self) -> bool {
        self.device_id >= 0x1340
    }
}

pub fn cards() -> Vec<Card> {
    let ids = devices::instance_ids(None, Some(&DISPLAY), true).into_iter().filter(|id| id.starts_with("PCI\\"));
    ids.filter_map(|id| {
        let vendor = Vendor::from_id(devices::code(&id, "VEN_")?);
        let driver = || devices::describe(&id)?.driver_version;
        Some(Card {
            vendor,
            device_id: devices::code(&id, "DEV_")?,
            driver: (vendor == Vendor::Nvidia)
                .then(driver)
                .flatten()
                .and_then(|v| public_version(&v))
                .and_then(|v| v.parse().ok()),
        })
    })
    .collect()
}

/// The fastest build that works with these cards and drivers.
pub fn best(cards: &[Card], vulkan: bool) -> Backend {
    let nvidia = |ok: &dyn Fn(&Card, f64) -> bool| {
        cards.iter().any(|c| c.vendor == Vendor::Nvidia && c.driver.is_some_and(|d| ok(c, d)))
    };
    if nvidia(&|c, driver| c.turing_or_newer() && driver >= 580.0) {
        Backend::Cuda13
    } else if nvidia(&|c, driver| c.maxwell_or_newer() && driver >= 551.61) {
        Backend::Cuda12
    } else if vulkan && !cards.is_empty() {
        Backend::Vulkan
    } else {
        Backend::Cpu
    }
}

/// The part of Vulkan that finds the driver of each card. It comes with the graphics driver.
pub fn vulkan_loader() -> Option<PathBuf> {
    let p = super::folders::windows()?.join(r"System32\vulkan-1.dll");
    p.is_file().then_some(p)
}

pub fn vulkan_version() -> Option<String> {
    let v = win::file_info(&vulkan_loader()?.to_string_lossy()).version;
    v.filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    #[test]
    fn picks_the_build_for_the_card_and_the_driver() {
        let nv = |id, driver| Card { vendor: Vendor::Nvidia, device_id: id, driver };
        let of = |vendor| Card { vendor, device_id: 0x9A60, driver: None };
        let (rtx3060, gtx1060, gtx680) = (0x2520, 0x1C03, 0x1180);
        assert_eq!(best(&[of(Vendor::Intel), nv(rtx3060, Some(610.74))], true), Backend::Cuda13);
        // An old driver still runs CUDA 12, and a very old one leaves Vulkan.
        assert_eq!(best(&[nv(rtx3060, Some(566.36))], true), Backend::Cuda12);
        assert_eq!(best(&[nv(rtx3060, Some(472.12))], true), Backend::Vulkan);
        assert_eq!(best(&[nv(gtx1060, Some(581.42))], true), Backend::Cuda12);
        assert_eq!(best(&[nv(gtx680, Some(581.42))], true), Backend::Vulkan);
        // Without a driver (Microsoft Basic Display), NVIDIA doesn't have CUDA either.
        assert_eq!(best(&[nv(rtx3060, None)], false), Backend::Cpu);
        assert_eq!(best(&[of(Vendor::Amd)], true), Backend::Vulkan);
        assert_eq!(best(&[], true), Backend::Cpu);
    }

    #[test]
    fn lists_only_complete_builds_the_newest_first() {
        let paths = Paths::at(temp_dir("runtime"));
        assert!(builds(&paths).is_empty());
        let make = |tag: &str, backend, complete: bool| {
            let dir = llama_folder(&paths).join(format!("{tag}-{backend:?}"));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(SERVER), b"MZ").unwrap();
            if complete {
                sign(&dir, tag, backend, 10).unwrap();
            }
        };
        make("b9994", Backend::Cpu, true);
        make("b13368", Backend::Vulkan, true);
        make("b13368", Backend::Cuda13, true);
        make("b20000", Backend::Cpu, false);
        let got: Vec<_> = builds(&paths).iter().map(|b| (b.number(), b.backend)).collect();
        assert_eq!(got, [(13368, Backend::Cuda13), (13368, Backend::Vulkan), (9994, Backend::Cpu)]);
        assert!(builds(&paths)[0].exe(SERVER).is_file());
        assert_eq!((number("b13368"), number("v1.2.0")), (Some(13368), None));
    }
}
