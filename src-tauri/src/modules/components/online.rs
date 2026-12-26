//! Newest versions, asked to the official pages only when the person clicks on "Check again".

use super::catalog::{item, llama_names, Id, Package, LLAMA};
use super::receipt::Newest;
use super::version::newer;
use crate::core::http::fetch;
use crate::core::runtime::{number, Backend};
use crate::core::{ApiError, Res};
use crate::i18n::{msg, Text};
use serde::{Deserialize, Serialize};

const API: &str = "https://api.github.com/repos";
const HEADERS: &str = "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n";

/// A build of llama.cpp newer than the one alkaline already knew.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub tag: String,
    pub packages: Vec<Package>,
}

/// A newer file, with the hash that the project publishes.
#[derive(Clone, Debug, PartialEq)]
pub struct Newer {
    pub tag: String,
    pub url: String,
    pub package: Package,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Online {
    pub checked_ms: Option<u64>,
    pub error: Option<Text>,
    #[serde(skip)]
    pub llama: Option<Release>,
    #[serde(skip)]
    pub openrgb: Option<Newer>,
    #[serde(skip)]
    pub pawnio: Option<Newest>,
}

#[derive(Deserialize)]
struct Answer {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

impl Asset {
    /// Without a published hash there is no way to check the file, and it isn't used.
    fn package(&self) -> Option<Package> {
        let sha256 = self.digest.as_deref()?.strip_prefix("sha256:")?;
        (sha256.len() == 64).then(|| Package { file: self.name.clone(), sha256: sha256.into(), bytes: self.size })
    }
}

fn release(repo: &str, which: &str) -> Res<Answer> {
    Ok(serde_json::from_str(&fetch("GET", &format!("{API}/{repo}/releases/{which}"), HEADERS, &[])?)?)
}

/// Asks everything. What fails doesn't take the rest with it.
pub fn ask(now_ms: u64) -> Online {
    let mut out = Online { checked_ms: Some(now_ms), ..Default::default() };
    let mut failed = |e: ApiError| out.error = Some(e.message);
    let engine = llama().map_err(&mut failed).ok().flatten();
    let rgb = newer_openrgb().map_err(&mut failed).ok().flatten();
    let pawnio = release("namazso/PawnIO.Setup", "latest").map_err(&mut failed).ok();
    out.llama = engine;
    out.openrgb = rgb;
    out.pawnio = pawnio.map(newest_pawnio);
    out
}

/// Its address always gives the newest file, signed by the author: the hash is only to recognize it later.
fn newest_pawnio(a: Answer) -> Newest {
    let file = a.assets.iter().find(|x| x.name.eq_ignore_ascii_case("PawnIO_setup.exe"));
    Newest { sha256: file.and_then(Asset::package).map(|p| p.sha256), tag: a.tag_name }
}

pub fn newer_openrgb() -> Res<Option<Newer>> {
    Ok(openrgb(&release("CalcProgrammer1/OpenRGB", "latest")?))
}

/// The stable releases have a version, and the files live in the build that each one points to.
fn llama() -> Res<Option<Release>> {
    let url = "https://github.com/ggml-org/llama.cpp/releases/latest/download/nightly-tag.txt";
    let tag = fetch("GET", url, "", &[])?.trim().to_string();
    let (Some(new), Some(ours)) = (number(&tag), number(LLAMA)) else {
        return Err(ApiError::new(msg::comp_odd_answer("llama.cpp")));
    };
    if new <= ours {
        return Ok(None);
    }
    Ok(Some(engine(&release("ggml-org/llama.cpp", &format!("tags/{tag}"))?)))
}

fn engine(a: &Answer) -> Release {
    Release { tag: a.tag_name.clone(), packages: a.assets.iter().filter_map(Asset::package).collect() }
}

impl Release {
    /// The packages of a backend, only if all of them are there. The minor version of CUDA changes over time.
    pub fn of(&self, backend: Backend) -> Option<Vec<Package>> {
        let find = |name: &str| self.packages.iter().find(|p| p.file == name).cloned();
        let names = llama_names(&self.tag, backend);
        if let Some(all) = names.iter().map(|n| find(n)).collect::<Option<Vec<_>>>() {
            return Some(all);
        }
        let major = match backend {
            Backend::Cuda13 => "13.",
            Backend::Cuda12 => "12.",
            _ => return None,
        };
        let start = format!("llama-{}-bin-win-cuda-", self.tag);
        self.packages.iter().find_map(|p| {
            let version = p.file.strip_prefix(&start)?.strip_suffix("-x64.zip").filter(|v| v.starts_with(major))?;
            Some(vec![p.clone(), find(&format!("cudart-llama-bin-win-cuda-{version}-x64.zip"))?])
        })
    }
}

fn openrgb(a: &Answer) -> Option<Newer> {
    let known = item(Id::Openrgb).tag?;
    let from = "https://github.com/CalcProgrammer1/OpenRGB/releases/download/";
    a.assets
        .iter()
        .filter(|x| x.name.contains("Windows_64") && x.name.ends_with(".msi"))
        .filter(|x| x.browser_download_url.starts_with(from) && newer(&a.tag_name, known))
        .find_map(|x| {
            Some(Newer { tag: a.tag_name.clone(), url: x.browser_download_url.clone(), package: x.package()? })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(tag: &str, files: &[(&str, bool)]) -> Answer {
        let assets: Vec<_> = files
            .iter()
            .map(|(name, hashed)| {
                serde_json::json!({
                    "name": name, "size": 10,
                    "digest": hashed.then(|| format!("sha256:{}", "a".repeat(64))),
                    "browser_download_url": format!("https://github.com/CalcProgrammer1/OpenRGB/releases/download/x/{name}"),
                })
            })
            .collect();
        serde_json::from_value(serde_json::json!({"tag_name": tag, "assets": assets})).unwrap()
    }

    #[test]
    fn a_new_engine_needs_every_package_with_a_hash() {
        let r = engine(&answer(
            "b14000",
            &[
                ("llama-b14000-bin-win-cpu-x64.zip", true),
                ("llama-b14000-bin-win-vulkan-x64.zip", false),
                ("llama-b14000-bin-win-cuda-13.9-x64.zip", true),
                ("cudart-llama-bin-win-cuda-13.9-x64.zip", true),
                ("llama-b14000-bin-win-cuda-12.4-x64.zip", true),
            ],
        ));
        assert_eq!(r.of(Backend::Cpu).unwrap().len(), 1);
        assert_eq!(r.of(Backend::Vulkan), None);
        assert_eq!(r.of(Backend::Cuda13).unwrap()[1].file, "cudart-llama-bin-win-cuda-13.9-x64.zip");
        // NVIDIA's libraries are missing.
        assert_eq!(r.of(Backend::Cuda12), None);
    }

    #[test]
    fn a_newer_openrgb_comes_with_its_hash() {
        let file = "OpenRGB_1.2_Windows_64_abc.msi";
        let new = openrgb(&answer("release_1.2", &[("OpenRGB_1.2_Windows_64_abc.zip", true), (file, true)])).unwrap();
        assert_eq!((new.tag.as_str(), new.package.file.as_str()), ("release_1.2", file));
        assert_eq!(openrgb(&answer("release_1.1", &[("OpenRGB_1.1_Windows_64_8e16de2.msi", true)])), None);
        assert_eq!(openrgb(&answer("release_1.2", &[(file, false)])), None);
    }

    #[test]
    fn pawnio_is_recognized_by_its_hash() {
        let got = newest_pawnio(answer("2.3.0", &[("PawnIO_setup.exe", true)]));
        assert_eq!(got, Newest { tag: "2.3.0".into(), sha256: Some("a".repeat(64)) });
        assert_eq!(newest_pawnio(answer("2.3.0", &[("PawnIO_setup.exe", false), ("x.zip", true)])).sha256, None);
    }

    /// Only reads the official pages.
    #[test]
    #[ignore = "uses the internet"]
    fn the_official_pages_answer() {
        let o = ask(1);
        assert_eq!(o.error, None);
        assert!(o.pawnio.is_some());
        println!("{o:?}");
    }
}
