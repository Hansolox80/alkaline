use std::io::Write;
use std::path::{Path, PathBuf};

/// Tudo que o alkaline persiste fica em `%APPDATA%\alkaline\`.
#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
}

/// Arquivo que acompanha o app: ao lado do executável (portátil e instalado). Só em desenvolvimento vale também a pasta
/// do código: em um PC qualquer, outra pessoa poderia criar esse caminho e o app elevado rodaria o que estivesse nele.
pub fn beside_exe(name: &str) -> Option<PathBuf> {
    let near = std::env::current_exe().ok()?.parent()?.join(name);
    let dev = || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources").join(name);
    [Some(near), cfg!(debug_assertions).then(dev)].into_iter().flatten().find(|p| p.is_file())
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

/// Um antivírus ou um backup pode segurar o arquivo por instantes. Insiste por até um segundo antes de desistir.
pub fn insist<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    for _ in 0..20 {
        match f() {
            // Acesso negado, compartilhamento e bloqueio.
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                std::thread::sleep(std::time::Duration::from_millis(50))
            }
            r => return r,
        }
    }
    f()
}

/// Grava em arquivo temporário, sincroniza e renomeia: uma queda de energia nunca deixa o arquivo pela metade.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    // Dois pedidos para o mesmo arquivo usariam o mesmo temporário, e um levaria o do outro.
    static TURN: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let _turn = TURN.lock();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    insist(|| std::fs::rename(&tmp, path))
}

pub fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    let data = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
    write_atomic(path, &data)
}

/// Lê JSON; se o arquivo existir mas estiver corrompido, guarda uma cópia `.corrompido` e devolve `None`.
pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let data = insist(|| std::fs::read(path)).ok()?;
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
    fn gravacoes_ao_mesmo_tempo_nao_se_atropelam() {
        let f = temp_dir("juntas").join("a.json");
        std::thread::scope(|s| {
            for n in 0..6u32 {
                let f = &f;
                s.spawn(move || (0..25).for_each(|_| write_json(f, &vec![n; 200]).unwrap()));
            }
        });
        let v: Vec<u32> = read_json(&f).unwrap();
        assert!(v.len() == 200 && v.iter().all(|x| *x == v[0]));
    }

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
