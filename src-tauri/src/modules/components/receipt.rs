//! What alkaline itself installed: `%LOCALAPPDATA%\alkaline\components_state.json`.
//!
//! Some programs don't say which version they are, or say the wrong one. Without this note, the same update would be
//! offered forever. A receipt only counts while the program in this PC is the one that it describes.

use super::catalog::Id;
use super::version::{normalize_component_version, same};
use crate::core::paths::{read_json, write_json, Paths};
use crate::core::{signature, Res};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const FILE: &str = "components_state.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    pub id: Id,
    /// As the project publishes it, such as "release_1.1". `None` when the file didn't tell.
    pub installed_tag: Option<String>,
    pub normalized_version: Option<String>,
    /// Hash of the downloaded file.
    pub asset_sha256: Option<String>,
    /// The main file of the component, where it was installed.
    pub install_path: Option<PathBuf>,
    pub binary_sha256: Option<String>,
    /// Milliseconds since 1970.
    pub installed_at: u64,
    /// Windows asked for a restart to finish, during this startup.
    #[serde(default)]
    pub restart: Option<u64>,
}

/// What the official page publishes now, or what the catalog knows.
#[derive(Clone, Debug, PartialEq)]
pub struct Newest {
    pub tag: String,
    pub sha256: Option<String>,
}

impl Receipt {
    pub fn new(id: Id, tag: Option<&str>, asset: Option<&str>, file: Option<&Path>, now_ms: u64) -> Self {
        Self {
            id,
            installed_tag: tag.map(str::to_string),
            normalized_version: tag.and_then(normalize_component_version),
            asset_sha256: asset.map(str::to_string),
            install_path: file.map(Path::to_path_buf),
            binary_sha256: file.and_then(hash_of),
            installed_at: now_ms,
            restart: None,
        }
    }

    /// Is the program in this PC still the one that alkaline installed? Someone may have changed it since then.
    pub fn describes(&self, file: &Path) -> bool {
        let here = file.to_string_lossy();
        self.install_path.as_ref().is_some_and(|p| p.to_string_lossy().eq_ignore_ascii_case(&here))
            && self.binary_sha256.is_some()
            && self.binary_sha256 == hash_of(file)
    }

    /// Was it installed from this same release?
    pub fn is(&self, newest: &Newest) -> bool {
        let file = self.asset_sha256.is_some() && self.asset_sha256 == newest.sha256;
        file || self.installed_tag.as_ref().is_some_and(|t| *t == newest.tag || same(t, &newest.tag))
    }
}

/// The screen asks again every few seconds, and the program only changes with an installation.
fn hash_of(file: &Path) -> Option<String> {
    type Seen = (PathBuf, u64, SystemTime, String);
    static LAST: Mutex<Vec<Seen>> = Mutex::new(vec![]);
    let m = file.metadata().ok()?;
    let (size, changed) = (m.len(), m.modified().ok()?);
    if let Some(s) = LAST.lock().iter().find(|s| s.0 == file && s.1 == size && s.2 == changed) {
        return Some(s.3.clone());
    }
    let hash = signature::sha256(std::fs::File::open(file).ok()?, |_| true).ok()??;
    let mut last = LAST.lock();
    last.retain(|s| s.0 != file);
    last.push((file.to_path_buf(), size, changed, hash.clone()));
    Some(hash)
}

/// Item by item: one that this version doesn't understand doesn't take the others with it.
fn all(paths: &Paths) -> Vec<Value> {
    read_json(&paths.local.join(FILE)).unwrap_or_default()
}

fn is_of(v: &Value, id: Id) -> bool {
    v.get("id").is_some_and(|x| serde_json::to_value(id).is_ok_and(|id| *x == id))
}

pub fn find(paths: &Paths, id: Id) -> Option<Receipt> {
    all(paths).into_iter().rfind(|v| is_of(v, id)).and_then(|v| serde_json::from_value(v).ok())
}

pub fn save(paths: &Paths, r: &Receipt) -> Res<()> {
    let mut list = all(paths);
    list.retain(|v| !is_of(v, r.id));
    list.push(serde_json::to_value(r)?);
    Ok(write_json(&paths.local.join(FILE), &list)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    fn newest(tag: &str, sha256: Option<&str>) -> Newest {
        Newest { tag: tag.into(), sha256: sha256.map(Into::into) }
    }

    #[test]
    fn a_receipt_has_everything_needed_to_check_it_later() {
        let paths = Paths::at(temp_dir("receipt"));
        let exe = paths.local.join("OpenRGB.exe");
        std::fs::write(&exe, b"abc").unwrap();
        let r = Receipt::new(Id::Openrgb, Some("release_0.9"), Some("a1"), Some(&exe), 5);
        save(&paths, &r).unwrap();
        assert_eq!(find(&paths, Id::Openrgb), Some(r));
        assert_eq!(find(&paths, Id::Pawnio), None);
        let text = std::fs::read_to_string(paths.local.join(FILE)).unwrap();
        let saved: Value = serde_json::from_str(&text).unwrap();
        for (field, value) in [
            ("id", "openrgb"),
            ("installed_tag", "release_0.9"),
            ("normalized_version", "0.9"),
            ("asset_sha256", "a1"),
            ("binary_sha256", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
        ] {
            assert_eq!(saved[0][field], value, "{field}");
        }
        assert_eq!((saved[0]["installed_at"].as_u64(), saved.as_array().unwrap().len()), (Some(5), 1));

        // The next one takes its place, and a line from a newer alkaline stays.
        let odd = serde_json::json!([saved[0], {"id": "from-the-future", "x": 1}]);
        std::fs::write(paths.local.join(FILE), odd.to_string()).unwrap();
        save(&paths, &Receipt::new(Id::Openrgb, Some("release_1.1"), None, None, 6)).unwrap();
        assert_eq!(find(&paths, Id::Openrgb).unwrap().normalized_version.as_deref(), Some("1.1"));
        assert_eq!(all(&paths).len(), 2);
        std::fs::write(paths.local.join(FILE), "{ damaged").unwrap();
        assert_eq!(find(&paths, Id::Openrgb), None);
    }

    #[test]
    fn a_program_changed_by_someone_else_leaves_the_receipt_behind() {
        let dir = temp_dir("receipt-changed");
        let (exe, other) = (dir.join("a.exe"), dir.join("b.exe"));
        std::fs::write(&exe, b"one").unwrap();
        std::fs::write(&other, b"one").unwrap();
        let r = Receipt::new(Id::Openrgb, Some("1.1"), None, Some(&exe), 1);
        assert!(r.describes(&exe) && !r.describes(&other));
        assert!(r.describes(Path::new(&exe.to_string_lossy().to_uppercase())));
        std::fs::write(&exe, b"another one").unwrap();
        assert!(!r.describes(&exe));
        std::fs::remove_file(&exe).unwrap();
        assert!(!r.describes(&exe));
        // Without a file to compare, it describes nothing.
        assert!(!Receipt::new(Id::Webview2, None, None, None, 1).describes(&other));
    }

    #[test]
    fn the_same_release_is_known_by_the_tag_or_by_the_file() {
        let r = Receipt::new(Id::Openrgb, Some("release_1.1"), Some("a1"), None, 1);
        assert!(r.is(&newest("release_1.1", None)) && r.is(&newest("1.1.0", Some("b2"))));
        // The project renamed the tag, and the file is the same.
        assert!(r.is(&newest("release_2.0", Some("a1"))));
        assert!(!r.is(&newest("release_1.2", Some("b2"))) && !r.is(&newest("release_1.2", None)));
        let nameless = Receipt::new(Id::Pawnio, None, None, None, 1);
        assert!(!nameless.is(&newest("2.2.0", None)));
    }
}
