//! Tamanho real de pastas. Lê os diretórios em paralelo, em blocos, sem abrir nenhum arquivo.

use super::error::{ApiError, Res};
use super::win::{read_pod, wide, Handle};
use parking_lot::{Condvar, Mutex};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_NO_MORE_FILES;
use windows::Win32::Storage::FileSystem::*;

/// Um item dentro de uma pasta.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    /// Tamanho do conteúdo.
    pub size: u64,
    /// Espaço que ocupa de fato: menor em arquivos compactados e zero nos que só existem na nuvem.
    pub disk: u64,
    /// Última gravação, em ms desde 1970.
    pub modified: u64,
    id: u64,
}

/// Lista uma pasta. Atalhos para outros lugares (junções e links) ficam de fora, para nada ser contado duas vezes.
pub fn read_dir(path: &str, buf: &mut Vec<u64>, mut each: impl FnMut(Entry)) -> windows::core::Result<()> {
    if buf.is_empty() {
        buf.resize(8192, 0);
    }
    let w = wide(path);
    unsafe {
        let h = Handle(CreateFileW(
            PCWSTR(w.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )?);
        loop {
            let bytes = buf.len() * 8;
            let r =
                GetFileInformationByHandleEx(h.raw(), FileIdBothDirectoryInfo, buf.as_mut_ptr().cast(), bytes as u32);
            if let Err(e) = r {
                return if e.code() == ERROR_NO_MORE_FILES.to_hresult() { Ok(()) } else { Err(e) };
            }
            // SAFETY: qualquer padrão de bits é válido em bytes, e o bloco pertence a `buf`.
            parse(std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), bytes), &mut each);
        }
    }
}

/// Percorre registros FILE_ID_BOTH_DIR_INFO.
fn parse(b: &[u8], each: &mut impl FnMut(Entry)) {
    const NAME: usize = 104;
    let mut o = 0;
    loop {
        let u32_at = |x: usize| read_pod::<u32>(b, o + x).unwrap_or(0);
        let u64_at = |x: usize| read_pod::<u64>(b, o + x).unwrap_or(0);
        let (next, attrs, len, tag) = (u32_at(0), u32_at(56), u32_at(60) as usize, u32_at(64));
        let name = b.get(o + NAME..o + NAME + len).unwrap_or_default();
        let name: Vec<u16> = name.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let name = String::from_utf16_lossy(&name);
        let has = |f: FILE_FLAGS_AND_ATTRIBUTES| attrs & f.0 != 0;
        // Pastas do OneDrive também usam pontos de nova análise, mas o conteúdo está ali mesmo.
        let cloud = tag & 0xFFFF_0FFF == 0x9000_001A;
        let link = has(FILE_ATTRIBUTE_REPARSE_POINT) && !cloud;
        let dir = has(FILE_ATTRIBUTE_DIRECTORY);
        if !(name.is_empty() || name == "." || name == ".." || (dir && link)) {
            each(Entry {
                dir,
                size: if dir { 0 } else { u64_at(40) },
                disk: if dir { 0 } else { u64_at(48) },
                modified: (u64_at(24) / 10_000).saturating_sub(11_644_473_600_000),
                id: u64_at(96),
                name,
            });
        }
        if next == 0 {
            break;
        }
        o += next as usize;
    }
}

/// Uma pasta do resultado. O índice do pai é sempre menor que o dela, e as irmãs ficam lado a lado.
#[derive(Clone, Debug)]
pub struct Dir {
    pub name: Box<str>,
    pub parent: u32,
    /// Espaço em disco com tudo que há dentro.
    pub size: u64,
    /// Só os arquivos que estão direto nela.
    pub own: u64,
    pub files: u32,
    /// Onde começam as subpastas diretas e quantas são.
    pub first: u32,
    pub count: u32,
}

impl Dir {
    fn new(name: Box<str>, parent: u32) -> Self {
        Self { name, parent, size: 0, own: 0, files: 0, first: 0, count: 0 }
    }
}

/// Arquivo grande o bastante para aparecer sozinho no resultado.
#[derive(Clone, Debug)]
pub struct Big {
    pub path: String,
    pub size: u64,
    pub modified: u64,
}

/// Tamanho a partir do qual um arquivo é lembrado pelo nome.
const BIG: u64 = 64 << 20;

pub struct Tree {
    pub root: PathBuf,
    pub dirs: Vec<Dir>,
    /// Os maiores arquivos, do maior ao menor.
    pub big: Vec<Big>,
    /// Pastas que o Windows não deixou ler.
    pub denied: u32,
}

#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
}

struct Shared {
    dirs: Vec<Dir>,
    big: Vec<Big>,
    /// Pasta a ler: índice e caminho.
    queue: Vec<(u32, String)>,
    busy: usize,
    denied: u32,
}

/// Arquivos já contados. O mesmo arquivo pode aparecer em várias pastas (vínculos físicos): no Windows (WinSxS) e em
/// jogos que reaproveitam conteúdo.
#[derive(Default)]
struct Seen {
    /// No NTFS, os 48 bits baixos do código são a posição na tabela de arquivos. Um bit por posição ocupa 250 KB
    /// para dois milhões de arquivos.
    bits: Vec<u64>,
    /// Sistemas com códigos espalhados, como o ReFS.
    other: HashSet<u64>,
}

impl Seen {
    const LIMIT: u64 = 1 << 28;

    /// `true` na primeira vez em que o arquivo aparece.
    fn first(&mut self, id: u64) -> bool {
        // FAT e pastas de rede não informam o código.
        if id == 0 {
            return true;
        }
        let at = id & 0xFFFF_FFFF_FFFF;
        if at >= Self::LIMIT {
            return self.other.insert(id);
        }
        let (word, bit) = ((at / 64) as usize, 1u64 << (at % 64));
        if self.bits.len() <= word {
            self.bits.resize((word + 1).next_power_of_two(), 0);
        }
        let new = self.bits[word] & bit == 0;
        self.bits[word] |= bit;
        new
    }
}

/// Caminho no formato que aceita mais de 260 caracteres.
pub fn long(path: &Path) -> String {
    let s = path.to_string_lossy().replace('/', r"\");
    if s.starts_with(r"\\") {
        s
    } else {
        format!(r"\\?\{s}")
    }
}

/// Mede uma pasta inteira. `None` = cancelado.
pub fn scan(root: &Path, threads: usize, progress: &Progress, cancel: &AtomicBool) -> Res<Option<Tree>> {
    let top = long(root).trim_end_matches('\\').to_string();
    // Confere o acesso antes de criar as threads, para o erro chegar com o motivo certo.
    read_dir(&format!("{top}\\"), &mut vec![], |_| {})
        .map_err(|e| ApiError::from(e).context(&format!("Não foi possível abrir {}", root.display())))?;
    let first = Dir::new("".into(), 0);
    let shared = Mutex::new(Shared { dirs: vec![first], big: vec![], queue: vec![(0, top)], busy: 0, denied: 0 });
    let wake = Condvar::new();
    let seen: Mutex<Seen> = Mutex::default();
    std::thread::scope(|s| {
        for _ in 0..threads.max(1) {
            s.spawn(|| {
                let mut buf = vec![];
                let mut found: Vec<Entry> = vec![];
                loop {
                    let mut g = shared.lock();
                    let (index, path) = loop {
                        if cancel.load(Ordering::Relaxed) {
                            wake.notify_all();
                            return;
                        }
                        if let Some(j) = g.queue.pop() {
                            g.busy += 1;
                            break j;
                        }
                        if g.busy == 0 {
                            wake.notify_all();
                            return;
                        }
                        wake.wait(&mut g);
                    };
                    drop(g);
                    let (mut own, mut files) = (0, 0);
                    let mut subs: Vec<Box<str>> = vec![];
                    let mut big: Vec<Big> = vec![];
                    let ok = read_dir(&format!("{path}\\"), &mut buf, |e| {
                        if e.dir {
                            subs.push(e.name.into());
                        } else {
                            found.push(e);
                        }
                    })
                    .is_ok();
                    let mut s = seen.lock();
                    found.retain(|e| s.first(e.id));
                    drop(s);
                    for e in found.drain(..) {
                        own += e.disk;
                        files += 1;
                        if e.disk >= BIG {
                            let path = format!(r"{}\{}", path.trim_start_matches(r"\\?\"), e.name);
                            big.push(Big { path, size: e.disk, modified: e.modified });
                        }
                    }
                    progress.files.fetch_add(files as u64, Ordering::Relaxed);
                    progress.bytes.fetch_add(own, Ordering::Relaxed);
                    let mut g = shared.lock();
                    g.busy -= 1;
                    g.denied += !ok as u32;
                    g.big.extend(big);
                    let next = g.dirs.len() as u32;
                    let d = &mut g.dirs[index as usize];
                    (d.own, d.size, d.files) = (own, own, files);
                    (d.first, d.count) = (next, subs.len() as u32);
                    for name in subs {
                        let i = g.dirs.len() as u32;
                        g.queue.push((i, format!(r"{path}\{name}")));
                        g.dirs.push(Dir::new(name, index));
                    }
                    wake.notify_all();
                }
            });
        }
    });
    if cancel.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let Shared { mut dirs, mut big, denied, .. } = shared.into_inner();
    big.sort_by_key(|b| std::cmp::Reverse(b.size));
    big.truncate(100);
    for i in (1..dirs.len()).rev() {
        let (size, files, parent) = (dirs[i].size, dirs[i].files, dirs[i].parent as usize);
        dirs[parent].size += size;
        dirs[parent].files += files;
    }
    Ok(Some(Tree { root: root.into(), dirs, big, denied }))
}

/// Percorre arquivos até `depth` níveis abaixo de `root`. Pastas sem acesso são ignoradas.
pub fn walk(root: &Path, depth: usize, each: &mut impl FnMut(&Path, &Entry)) {
    fn go(dir: &Path, depth: usize, buf: &mut Vec<u64>, each: &mut impl FnMut(&Path, &Entry)) {
        let mut subs = vec![];
        let _ = read_dir(&format!("{}\\", long(dir).trim_end_matches('\\')), buf, |e| {
            if e.dir {
                subs.push(dir.join(&e.name));
            }
            each(&dir.join(&e.name), &e);
        });
        if depth > 0 {
            for s in subs {
                go(&s, depth - 1, buf, each);
            }
        }
    }
    go(root, depth, &mut vec![], each);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    fn sample(name: &str) -> PathBuf {
        let r = temp_dir(name);
        std::fs::create_dir_all(r.join("a/b/c")).unwrap();
        std::fs::create_dir_all(r.join("vazia")).unwrap();
        std::fs::write(r.join("raiz.bin"), vec![1u8; 10_000]).unwrap();
        std::fs::write(r.join("a/um.bin"), vec![1u8; 20_000]).unwrap();
        std::fs::write(r.join("a/b/c/dois.bin"), vec![1u8; 50_000]).unwrap();
        r
    }

    #[test]
    fn soma_as_subpastas() {
        let r = sample("scan");
        let p = Progress::default();
        let t = scan(&r, 4, &p, &AtomicBool::new(false)).unwrap().unwrap();
        assert_eq!((t.dirs.len(), t.dirs[0].files, t.denied), (5, 3, 0));
        assert!(t.dirs.iter().enumerate().skip(1).all(|(i, d)| (d.parent as usize) < i));
        // O espaço em disco é múltiplo do bloco, então nunca fica abaixo do conteúdo.
        assert!(t.dirs[0].size >= 80_000 && t.dirs[0].size < 200_000, "{}", t.dirs[0].size);
        let a = t.dirs.iter().find(|d| &*d.name == "a").unwrap();
        assert!(a.size >= 70_000 && a.own < a.size);
        assert_eq!(p.files.load(Ordering::Relaxed), 3);
        std::fs::remove_dir_all(r).unwrap();
    }

    #[test]
    fn cada_arquivo_conta_uma_vez() {
        let mut s = Seen::default();
        // A sequência nos 16 bits altos não muda a posição na tabela.
        let id = |at: u64| (7 << 48) | at;
        assert!(s.first(id(100)) && !s.first(id(100)) && s.first(id(101)));
        assert!(s.first(id(5_000_000)) && !s.first(id(5_000_000)));
        assert!(s.first(Seen::LIMIT + 3) && !s.first(Seen::LIMIT + 3));
        assert!(s.first(0) && s.first(0));

        let r = sample("scan-links");
        std::fs::hard_link(r.join(r"a\um.bin"), r.join(r"vazia\outro-nome.bin")).unwrap();
        let t = scan(&r, 2, &Progress::default(), &AtomicBool::new(false)).unwrap().unwrap();
        assert_eq!(t.dirs[0].files, 3);
        std::fs::remove_dir_all(r).unwrap();
    }

    #[test]
    fn cancela_e_informa_pasta_inexistente() {
        let r = sample("scan-cancela");
        assert!(scan(&r, 2, &Progress::default(), &AtomicBool::new(true)).unwrap().is_none());
        assert!(scan(&r.join("nada"), 2, &Progress::default(), &AtomicBool::new(false)).is_err());
        let mut found = vec![];
        walk(&r, 1, &mut |p, e| {
            if !e.dir {
                found.push((p.strip_prefix(&r).unwrap().to_string_lossy().into_owned(), e.size));
            }
        });
        found.sort();
        assert_eq!(found, [(r"a\um.bin".to_string(), 20_000), ("raiz.bin".to_string(), 10_000)]);
        std::fs::remove_dir_all(r).unwrap();
    }
}
