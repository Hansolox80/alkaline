//! What can do the math of a model on this PC, and whether the drivers are recent enough for the programs of today.

use super::hardware;
use crate::core::providers::gpu::{GpuHub, Vendor};
use crate::core::sys::devices;
use crate::core::{cpuinfo, folders, runtime, win, Ctx, Res};
use crate::i18n::{msg, Text};
use crate::modules::{drivers, system};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use windows::core::GUID;

/// Neural processors: "ComputeAccelerator".
const NPU: GUID = GUID::from_u128(0xf01a9d53_3ff6_48d2_9f97_c8a7004be10c);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Id {
    Cuda,
    Vulkan,
    Rocm,
    Directml,
    Opencl,
    Npu,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Item {
    pub id: Id,
    pub present: bool,
    /// The hardware exists but its driver didn't answer, such as a card that is asleep.
    pub asleep: bool,
    pub version: Option<String>,
    pub detail: Option<Text>,
}

/// What a program needs from the driver of a card.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Need {
    pub name: &'static str,
    pub min: &'static str,
    pub ok: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Driver {
    pub gpu: String,
    pub version: Option<String>,
    pub needs: Vec<Need>,
    /// A newer one that the Driver Center found in its last check.
    pub newer: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    pub items: Vec<Item>,
    pub cpu: Vec<&'static str>,
    pub missing: Vec<&'static str>,
    pub drivers: Vec<Driver>,
}

/// Version of a DLL that drivers and Windows put in System32.
fn system32(name: &str) -> Option<String> {
    let p = folders::windows()?.join("System32").join(name);
    p.is_file().then(|| win::file_info(&p.to_string_lossy()).version.unwrap_or_default())
}

/// `[major, minor]` of "1.4.341.0".
fn numbers(v: &str) -> Vec<u32> {
    v.split(|c: char| !c.is_ascii_digit()).filter_map(|p| p.parse().ok()).collect()
}

fn at_least(have: &str, min: &[u32]) -> bool {
    numbers(have).as_slice() >= min
}

/// The names of the instruction sets that AI programs use, with the ones this CPU lacks at the end.
const USEFUL: [&str; 5] = ["AVX2", "FMA3", "F16C", "AVX-512", "VNNI"];

fn needs(vendor: Vendor, version: Option<&str>, turing: bool, vulkan: Option<&str>) -> Vec<Need> {
    let mut out = vec![];
    let driver = |min: &[u32]| version.is_some_and(|v| at_least(v, min));
    if vendor == Vendor::Nvidia {
        if turing {
            out.push(Need { name: "CUDA 13", min: "580", ok: driver(&[580]) });
        }
        out.push(Need { name: "CUDA 12", min: "551.61", ok: driver(&[551, 61]) });
    }
    out.push(Need { name: "Vulkan", min: "1.2", ok: vulkan.is_some_and(|v| at_least(v, &[1, 2])) });
    out
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let h = hardware::read(ctx);
    let vulkan = h.vulkan.clone();
    let hub = ctx.hub.gpus.lock();
    let nvidia: Vec<_> = hub.adapters.iter().filter(|a| a.vendor == Vendor::Nvidia).collect();
    let asleep = !nvidia.is_empty() && nvidia.iter().all(|a| GpuHub::is_asleep(a));
    let version = hub.nvml.as_ref().filter(|_| !asleep).and_then(|n| n.cuda_version());
    let compute = h.gpus.iter().find_map(|g| g.compute);
    let public = hub.nvml.as_ref().filter(|_| !asleep).and_then(|n| n.driver_version());
    let amd = hub.adapters.iter().any(|a| a.vendor == Vendor::Amd);
    let adapters: Vec<_> =
        hub.adapters.iter().map(|a| (a.name.clone(), a.vendor, a.device_id, a.instance_id.clone())).collect();
    drop(hub);
    let item = |id, version: Option<String>, detail: Option<Text>| Item {
        id,
        present: version.is_some(),
        asleep: false,
        version: version.filter(|v| !v.is_empty()),
        detail,
    };
    let hip = ["amdhip64_7.dll", "amdhip64_6.dll", "amdhip64.dll"].iter().find_map(|n| system32(n));
    let npus: Vec<String> = devices::instance_ids(None, Some(&NPU), true)
        .iter()
        .filter_map(|id| devices::describe(id))
        .map(|d| d.name)
        .collect();
    let items = vec![
        Item {
            asleep: asleep && version.is_none(),
            present: version.is_some() || (asleep && system32("nvcuda.dll").is_some()),
            ..item(
                Id::Cuda,
                version.map(|(a, b)| format!("{a}.{b}")),
                compute.map(|(a, b)| msg::ai_compute(format!("{a}.{b}"))),
            )
        },
        item(Id::Vulkan, vulkan.clone(), None),
        // The driver of AMD brings the part that runs; the complete ROCm is only for developers.
        item(Id::Rocm, hip.filter(|_| amd), rocm_sdk().map(msg::ai_rocm_sdk)),
        item(Id::Directml, system32("DirectML.dll"), None),
        item(Id::Opencl, system32("OpenCL.dll"), None),
        Item { present: !npus.is_empty(), ..item(Id::Npu, None, npus.first().map(|n| Text::plain(n.clone()))) },
    ];
    let features = cpu_features();
    let newer = drivers::outdated(ctx);
    let drivers = adapters
        .into_iter()
        .filter(|(_, v, ..)| matches!(v, Vendor::Nvidia | Vendor::Amd | Vendor::Intel))
        .map(|(gpu, vendor, device, instance)| {
            let installed = match vendor {
                Vendor::Nvidia => public.clone().or_else(|| {
                    let v = instance.as_deref().and_then(devices::describe)?.driver_version?;
                    crate::core::providers::nvml::public_version(&v)
                }),
                _ => instance.as_deref().and_then(devices::describe).and_then(|d| d.driver_version),
            };
            Driver {
                needs: needs(vendor, installed.as_deref(), device >= 0x1E00, vulkan.as_deref()),
                newer: newer.iter().find(|n| n.0 == gpu).map(|n| n.2.clone()),
                version: installed,
                gpu,
            }
        })
        .collect();
    Ok(Status {
        items,
        missing: USEFUL.into_iter().filter(|f| !features.contains(f)).collect(),
        cpu: features,
        drivers,
    })
}

fn cpu_features() -> Vec<&'static str> {
    let (_, info): &(_, cpuinfo::CpuInfo) = system::static_info();
    USEFUL.into_iter().filter(|f| info.features.contains(f)).collect()
}

/// Newest ROCm for developers, by its folder.
fn rocm_sdk() -> Option<String> {
    let dir: PathBuf = folders::program_files()?.join(r"AMD\ROCm");
    let versions = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.file_name().to_string_lossy().into_owned());
    versions.filter(|v| !numbers(v).is_empty()).max_by_key(|v| numbers(v))
}

/// Does the current driver run the fastest build of llama.cpp for this PC?
pub fn build() -> runtime::Backend {
    runtime::best(&runtime::cards(), runtime::vulkan_loader().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions_piece_by_piece() {
        assert!(at_least("580.88", &[580]) && at_least("1.4.341.0", &[1, 2]) && at_least("551.61", &[551, 61]));
        assert!(!at_least("566.36", &[580]) && !at_least("551.23", &[551, 61]) && !at_least("", &[1]));
    }

    #[test]
    fn says_what_the_driver_is_missing() {
        let n = needs(Vendor::Nvidia, Some("566.36"), true, Some("1.3.280.0"));
        let ok: Vec<_> = n.iter().map(|n| (n.name, n.ok)).collect();
        assert_eq!(ok, [("CUDA 13", false), ("CUDA 12", true), ("Vulkan", true)]);
        // Cards before Turing never run CUDA 13: it isn't something that a new driver solves.
        assert_eq!(
            needs(Vendor::Nvidia, Some("582.28"), false, None).iter().map(|n| n.name).collect::<Vec<_>>(),
            ["CUDA 12", "Vulkan"]
        );
        assert_eq!(needs(Vendor::Amd, Some("32.0.1"), false, None), [Need { name: "Vulkan", min: "1.2", ok: false }]);
    }

    #[test]
    fn lists_every_accelerator_even_without_hardware() {
        let ctx = Ctx::new(crate::core::paths::Paths::at(crate::core::paths::temp_dir("ai-accel")));
        let s = status(&ctx, ()).unwrap();
        assert_eq!(s.items.len(), 6);
        assert!(s.items.iter().all(|i| i.present || i.version.is_none()));
        assert_eq!(s.cpu.len() + s.missing.len(), USEFUL.len());
    }
}
