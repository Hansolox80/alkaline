//! The components that alkaline can install: where each one comes from and what proves that the file is the right one.
//! Only official pages of who makes each program, all free.

use crate::core::runtime::Backend;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Id {
    Pawnio,
    Webview2,
    Llama,
    Openrgb,
    Vcredist,
    Sensors,
    Vulkan,
}

/// What a file must show before it runs. Nothing runs without one of them.
#[derive(Clone, Debug, PartialEq)]
pub enum Proof {
    /// A valid digital signature with this name.
    Signed(&'static str),
    /// Exactly these bytes.
    Sha256(Cow<'static, str>),
    /// Any of the two: these bytes, or a newer file signed by the same author.
    Either(&'static str, &'static str),
}

impl Proof {
    pub fn sha256(hash: &str) -> Self {
        Self::Sha256(Cow::Owned(hash.to_string()))
    }
}

/// One address and the proof of what it gives.
pub struct Source {
    pub url: &'static str,
    pub proof: Proof,
}

const fn from(url: &'static str, proof: Proof) -> Source {
    Source { url, proof }
}

const fn pinned(hash: &'static str) -> Proof {
    Proof::Sha256(Cow::Borrowed(hash))
}

/// A program with its own installer.
pub struct Setup {
    /// Name of the file on the drive. An .msi runs in the Windows installer.
    pub file: &'static str,
    pub args: &'static [&'static str],
    /// Tried in order.
    pub sources: &'static [Source],
    /// Size of the download, rounded, to tell before it starts.
    pub bytes: u64,
    /// Package of the Windows package manager, for when nothing else works.
    pub winget: Option<&'static str>,
    /// Exit codes that mean "done", besides 0 and "restart to finish".
    pub fine: &'static [i32],
    /// Needs Administrator.
    pub admin: bool,
}

pub struct Item {
    pub id: Id,
    /// Name of the product, the same in every language.
    pub name: &'static str,
    pub page: &'static str,
    /// Newest release known when this alkaline was made, with the name that the project gives it.
    pub tag: Option<&'static str>,
    pub setup: Option<Setup>,
}

const MICROSOFT: Proof = Proof::Signed("Microsoft Corporation");
const PAWNIO: &str = "1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032";
const OPENRGB: Proof = pinned("a4ce48a5e1532750ad4f5248424d42f7f2c710775cee88db070ccdb63c549caa");
const VULKAN: &str = "4f4951fbe5079805157d17a9138f1dcbc82eb4dac6c362e646e98282a7e02856";

/// In the order of the screen.
pub static ITEMS: [Item; 7] = [
    Item {
        id: Id::Pawnio,
        name: "PawnIO",
        page: "https://pawnio.eu",
        tag: Some("2.2.0"),
        setup: Some(Setup {
            file: "PawnIO_setup.exe",
            args: &["-install", "-silent"],
            sources: &[
                from(
                    "https://github.com/namazso/PawnIO.Setup/releases/latest/download/PawnIO_setup.exe",
                    Proof::Either(PAWNIO, "namazso.eu"),
                ),
                from(
                    "https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe",
                    pinned(PAWNIO),
                ),
            ],
            bytes: 3_410_960,
            winget: Some("namazso.PawnIO"),
            fine: &[],
            admin: true,
        }),
    },
    Item {
        id: Id::Webview2,
        name: "Microsoft Edge WebView2 Runtime",
        page: "https://developer.microsoft.com/microsoft-edge/webview2/",
        tag: None,
        setup: Some(Setup {
            file: "MicrosoftEdgeWebview2Setup.exe",
            args: &["/silent", "/install"],
            sources: &[from("https://go.microsoft.com/fwlink/p/?LinkId=2124703", MICROSOFT)],
            bytes: 1_700_000,
            winget: Some("Microsoft.EdgeWebView2Runtime"),
            fine: &[],
            admin: false,
        }),
    },
    Item {
        id: Id::Llama,
        name: "llama.cpp",
        page: "https://github.com/ggml-org/llama.cpp/releases",
        tag: Some(LLAMA),
        setup: None,
    },
    Item {
        id: Id::Openrgb,
        name: "OpenRGB",
        page: "https://openrgb.org/releases.html",
        tag: Some("release_1.1"),
        setup: Some(Setup {
            file: "OpenRGB.msi",
            args: &[],
            sources: &[
                from(
                    "https://github.com/CalcProgrammer1/OpenRGB/releases/download/release_1.1/OpenRGB_1.1_Windows_64_8e16de2.msi",
                    OPENRGB,
                ),
                from(
                    "https://codeberg.org/OpenRGB/OpenRGB/releases/download/release_1.1/OpenRGB_1.1_Windows_64_8e16de2.msi",
                    OPENRGB,
                ),
            ],
            bytes: 23_345_664,
            winget: Some("OpenRGB.OpenRGB"),
            fine: &[],
            admin: true,
        }),
    },
    Item {
        id: Id::Vcredist,
        name: "Microsoft Visual C++ Redistributable (x64)",
        page: "https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist",
        tag: None,
        setup: Some(Setup {
            file: "vc_redist.x64.exe",
            args: &["/install", "/quiet", "/norestart"],
            sources: &[from("https://aka.ms/vc14/vc_redist.x64.exe", MICROSOFT)],
            bytes: 18_863_152,
            winget: Some("Microsoft.VCRedist.2015+.x64"),
            // A newer version is already there.
            fine: &[1638],
            admin: true,
        }),
    },
    Item {
        id: Id::Sensors,
        name: "alkaline-sensors + .NET Framework 4.7.2",
        page: "https://dotnet.microsoft.com/download/dotnet-framework/net48",
        tag: None,
        setup: Some(Setup {
            file: "ndp48-web.exe",
            args: &["/q", "/norestart"],
            sources: &[from("https://go.microsoft.com/fwlink/?LinkId=2085155", MICROSOFT)],
            // The small installer fetches the rest from Microsoft: about 70 MB in the worst case.
            bytes: 72_000_000,
            winget: None,
            fine: &[],
            admin: true,
        }),
    },
    Item {
        id: Id::Vulkan,
        name: "Vulkan Runtime",
        page: "https://vulkan.lunarg.com/sdk/home#windows",
        tag: Some("1.4.370.0"),
        setup: Some(Setup {
            file: "VulkanRT-Installer.exe",
            args: &["/S"],
            sources: &[
                from(
                    "https://sdk.lunarg.com/sdk/download/latest/windows/vulkan-runtime.exe",
                    Proof::Either(VULKAN, "LunarG, Inc."),
                ),
                from(
                    "https://sdk.lunarg.com/sdk/download/1.4.370.0/windows/VulkanRT-X64-1.4.370.0-Installer.exe",
                    pinned(VULKAN),
                ),
            ],
            bytes: 25_706_936,
            winget: Some("KhronosGroup.VulkanRT"),
            fine: &[],
            admin: true,
        }),
    },
];

pub fn item(id: Id) -> &'static Item {
    ITEMS.iter().find(|i| i.id == id).expect("every id is in the catalog")
}

impl Item {
    /// Hash of the file of the release in `tag`.
    pub fn sha256(&self) -> Option<&str> {
        self.setup.as_ref()?.sources.iter().find_map(|s| match &s.proof {
            Proof::Sha256(hash) => Some(hash.as_ref()),
            Proof::Either(hash, _) => Some(hash),
            Proof::Signed(_) => None,
        })
    }
}

/// Official build of llama.cpp that this alkaline was tested with (release 1.2.0).
pub const LLAMA: &str = "b13368";
pub const LLAMA_FILES: &str = "https://github.com/ggml-org/llama.cpp/releases/download";

/// One package of a llama.cpp build.
#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub file: String,
    pub sha256: String,
    pub bytes: u64,
}

/// Names of the packages of a build. The CUDA ones come in two: the program and NVIDIA's libraries.
pub fn llama_names(tag: &str, backend: Backend) -> Vec<String> {
    let cuda = |v: &str| {
        vec![format!("llama-{tag}-bin-win-cuda-{v}-x64.zip"), format!("cudart-llama-bin-win-cuda-{v}-x64.zip")]
    };
    match backend {
        Backend::Cuda13 => cuda("13.5"),
        Backend::Cuda12 => cuda("12.4"),
        Backend::Vulkan => vec![format!("llama-{tag}-bin-win-vulkan-x64.zip")],
        Backend::Cpu => vec![format!("llama-{tag}-bin-win-cpu-x64.zip")],
    }
}

/// The packages of the build in [`LLAMA`], with the hashes published by the project.
pub fn llama_packages(backend: Backend) -> Vec<Package> {
    let known: &[(u64, &str)] = match backend {
        Backend::Cuda13 => &[
            (229_711_961, "587ec596e095bfdfa796197e47a8cd7116e580bf654d853f46fa5dd6e4efe70e"),
            (426_314_199, "c2bf4cc202bfbaaa7a0b75f5082457c3811326947bb216059b72839d844e9cba"),
        ],
        Backend::Cuda12 => &[
            (389_543_210, "3295675782a69300436556f588fc56c3bd09200c6c9a259aca1114c0bcd56654"),
            (391_443_627, "8c79a9b226de4b3cacfd1f83d24f962d0773be79f1e7b75c6af4ded7e32ae1d6"),
        ],
        Backend::Vulkan => &[(30_696_248, "77549767d85ad0fa04d8c5823394baad7b24ee032e2f444b065c65d51e125a07")],
        Backend::Cpu => &[(27_446_602, "6ddc1b22f4d41c191097cb1474e6ccc64d76f006c2b178cb04c61e64cddc103f")],
    };
    llama_names(LLAMA, backend)
        .into_iter()
        .zip(known)
        .map(|(file, (bytes, sha256))| Package { file, sha256: sha256.to_string(), bytes: *bytes })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_comes_from_an_official_page_with_a_proof() {
        const OFFICIAL: [&str; 7] = [
            "https://github.com/namazso/PawnIO.Setup/",
            "https://github.com/CalcProgrammer1/OpenRGB/",
            "https://codeberg.org/OpenRGB/OpenRGB/",
            "https://go.microsoft.com/fwlink/",
            "https://aka.ms/",
            "https://sdk.lunarg.com/",
            "https://github.com/ggml-org/llama.cpp/",
        ];
        assert!(LLAMA_FILES.starts_with(OFFICIAL[6]));
        for i in &ITEMS {
            assert!(std::ptr::eq(item(i.id), i));
            // A release that can be compared has a name with numbers and, except for the engine, the hash of its file.
            assert!(i.tag.is_none_or(|t| super::super::version::normalize_component_version(t).is_some()));
            assert_eq!(i.sha256().is_some(), i.tag.is_some() && i.id != Id::Llama, "{}", i.name);
            assert!(i.page.starts_with("https://"), "{}", i.name);
            let Some(s) = &i.setup else { continue };
            assert!(!s.sources.is_empty() && s.bytes > 0);
            assert!(s.file.ends_with(".exe") != s.args.is_empty(), "{}", s.file);
            for source in s.sources {
                assert!(OFFICIAL.iter().any(|o| source.url.starts_with(o)), "{}", source.url);
                match &source.proof {
                    Proof::Sha256(h) => assert!(is_hash(h), "{h}"),
                    Proof::Either(h, name) => assert!(is_hash(h) && !name.is_empty(), "{h}"),
                    Proof::Signed(name) => assert!(!name.is_empty()),
                }
            }
        }
    }

    fn is_hash(h: &str) -> bool {
        h.len() == 64 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }

    #[test]
    fn every_backend_has_its_packages() {
        for b in Backend::ALL {
            let all = llama_packages(b);
            assert_eq!(all.len(), if b.is_cuda() { 2 } else { 1 });
            assert!(all[0].file.contains(LLAMA) && all.iter().all(|p| is_hash(&p.sha256)));
        }
        assert_eq!(llama_names("b1", Backend::Cpu), ["llama-b1-bin-win-cpu-x64.zip"]);
    }
}
