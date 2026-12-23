use std::io::Write;
use std::path::{Path, PathBuf};

/// Tudo que o alkaline persiste fica em `%APPDATA%\alkaline\`.
#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
}

impl Paths {
    pub fn discover() -> Self {
        let base = std::env::var_os("ALKALINE_DATA_DIR")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("alkaline")))
            .unwrap_or_else(|| std::env::temp_dir().join("alkaline"));
        Self::at(base)
    }

    pub fn at(root: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&root);
        Self { root }
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    pub fn dir(&self, name: &str) -> PathBuf {
        let p = self.root.join(name);
        let _ = std::fs::create_dir_all(&p);
        p
    }
}

/// Grava em arquivo temporário, sincroniza e renomeia: uma queda de energia nunca deixa o arquivo pela metade.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

pub fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    let data = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
    write_atomic(path, &data)
}

/// Lê JSON; se o arquivo existir mas estiver corrompido, guarda uma cópia `.corrompido` e devolve `None`.
pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let data = std::fs::read(path).ok()?;
    match serde_json::from_slice(&data) {
        Ok(v) => Some(v),
        Err(_) => {
            let _ = std::fs::copy(path, path.with_extension("corrompido"));
            None
        }
    }
}

#[cfg(test)]
pub fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("alkaline-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escrita_atomica_substitui_e_nao_deixa_tmp() {
        let d = temp_dir("atomic");
        let f = d.join("a.json");
        write_json(&f, &vec![1, 2]).unwrap();
        write_json(&f, &vec![3]).unwrap();
        assert_eq!(read_json::<Vec<i32>>(&f), Some(vec![3]));
        assert!(!f.with_extension("tmp").exists());
    }

    #[test]
    fn json_corrompido_e_preservado() {
        let d = temp_dir("corrupt");
        let f = d.join("a.json");
        std::fs::write(&f, b"{oops").unwrap();
        assert_eq!(read_json::<Vec<i32>>(&f), None);
        assert!(f.with_extension("corrompido").exists());
    }
}
