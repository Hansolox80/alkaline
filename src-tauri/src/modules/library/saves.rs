//! Onde ficam os saves de um jogo e o que pode ser limpo sem perder nada.
//!
//! Só aponta pastas que existem, e sempre diz como chegou a cada uma.

use super::stores::Game;
use super::vdf::Vdf;
use crate::core::folders;
use crate::core::scan::{self, Progress};
use crate::core::win::now_ms;
use crate::core::wipe::{self, Freed};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// Pastas da pessoa. Separadas para os testes usarem um lugar próprio.
#[derive(Default)]
pub struct Homes {
    pub documents: Option<PathBuf>,
    pub saved_games: Option<PathBuf>,
    pub local: Option<PathBuf>,
    pub local_low: Option<PathBuf>,
    pub roaming: Option<PathBuf>,
    pub program_data: Option<PathBuf>,
    pub steam: Option<PathBuf>,
}

impl Homes {
    pub fn real() -> Self {
        Self {
            documents: folders::documents(),
            saved_games: folders::saved_games(),
            local: folders::local(),
            local_low: folders::local_low(),
            roaming: folders::roaming(),
            program_data: folders::program_data(),
            steam: super::stores::steam_root(),
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub path: PathBuf,
    pub bytes: u64,
    pub files: u64,
    /// Gravação mais recente, em ms desde 1970.
    pub modified: u64,
    pub source: &'static str,
    /// Falso quando a pasta foi achada só pelo nome.
    pub certain: bool,
}

const CLOUD: &str = "Indicado pela Steam Cloud";
const ENGINE: &str = "Indicado pelos arquivos do jogo";
const BY_NAME: &str = "Pasta com o nome do jogo";

pub fn find(g: &Game, h: &Homes) -> Vec<Place> {
    let mut out: Vec<(PathBuf, &'static str)> = vec![];
    if let (Some(s), "steam") = (&h.steam, g.store) {
        out.extend(steam_cloud(s, &g.key, &g.path, h).into_iter().map(|p| (p, CLOUD)));
    }
    if let (Some(low), Some((company, product))) = (&h.local_low, unity(&g.path)) {
        out.push((low.join(company).join(product), ENGINE));
    }
    if let (Some(local), Some(p)) = (&h.local, unreal(&g.path)) {
        let s = local.join(p).join("Saved");
        let saves = s.join("SaveGames");
        out.push((if saves.is_dir() { saves } else { s }, ENGINE));
    }
    let names = names(g);
    let mut bases: Vec<PathBuf> = vec![];
    if let Some(d) = &h.documents {
        bases.extend([d.join("My Games"), d.join("Saved Games"), d.clone()]);
    }
    bases.extend([&h.saved_games, &h.local, &h.roaming].into_iter().flatten().cloned());
    for b in &bases {
        for dir in subfolders(b) {
            if named(&dir, &names) {
                out.push((dir, BY_NAME));
            } else if !bases.contains(&dir) && !named(&dir, &skip()) {
                // Muitos jogos ficam dentro da pasta da produtora: "CD Projekt Red\\Cyberpunk 2077".
                out.extend(subfolders(&dir).into_iter().filter(|d| named(d, &names)).map(|d| (d, BY_NAME)));
            }
        }
    }
    let mut seen: Vec<Place> = vec![];
    for (path, source) in out {
        // Uma pasta dentro de outra já listada não acrescenta nada.
        if !path.is_dir() || seen.iter().any(|p| path.starts_with(&p.path)) {
            continue;
        }
        let (bytes, files, modified) = measure(&path);
        if files > 0 {
            seen.push(Place { path, bytes, files, modified, source, certain: source != BY_NAME });
        }
    }
    seen
}

fn subfolders(dir: &Path) -> Vec<PathBuf> {
    let l = std::fs::read_dir(dir).into_iter().flatten().flatten();
    l.filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect()
}

fn named(dir: &Path, names: &[String]) -> bool {
    dir.file_name().is_some_and(|n| names.contains(&norm(&n.to_string_lossy())))
}

/// Pastas grandes que nunca guardam saves pelo nome do jogo.
fn skip() -> Vec<String> {
    ["microsoft", "packages", "temp", "google", "programs", "nvidia", "amd", "crashdumps", "npm-cache"]
        .map(norm)
        .to_vec()
}

/// Só letras e números minúsculos: "Baldur's Gate 3" e "Baldurs Gate 3" são o mesmo jogo.
fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn names(g: &Game) -> Vec<String> {
    let folder = g.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // Nomes curtos ou genéricos casariam com pastas que não têm relação com o jogo.
    const GENERIC: &[&str] = &["content", "live", "game", "games", "bin", "microsoft", "google", "steam"];
    // "The Witcher 3: Wild Hunt" salva em "The Witcher 3".
    let short = g.name.split([':', '–']).next().unwrap_or_default();
    let mut v = vec![norm(&g.name), norm(&folder), norm(short)];
    v.retain(|n| n.len() >= 4 && !GENERIC.contains(&n.as_str()));
    v.sort();
    v.dedup();
    v
}

/// `userdata\<conta>\<jogo>`: a pasta `remote` guarda os saves, ou `remotecache.vdf` diz onde eles estão.
fn steam_cloud(steam: &Path, app: &str, install: &Path, h: &Homes) -> Vec<PathBuf> {
    let mut out = vec![];
    for user in std::fs::read_dir(steam.join("userdata")).into_iter().flatten().flatten() {
        let dir = user.path().join(app);
        if let Ok(t) = std::fs::read_to_string(dir.join("remotecache.vdf")) {
            for (name, f) in Vdf::parse(&t).get(app).map(Vdf::items).unwrap_or_default() {
                let base = match f.text("root") {
                    Some("1") => Some(install.to_path_buf()),
                    Some("2") => h.documents.clone(),
                    Some("3") => h.local.clone(),
                    Some("4") => h.roaming.clone(),
                    Some("9") => h.saved_games.clone(),
                    Some("10") => h.program_data.clone(),
                    Some("12") => h.local_low.clone(),
                    _ => None,
                };
                let file = Path::new(name);
                let safe = file.components().all(|c| matches!(c, std::path::Component::Normal(_)));
                if let (Some(b), true) = (base, safe) {
                    let p = b.join(file);
                    // Um arquivo solto direto em Documentos não identifica uma pasta de saves.
                    if let Some(parent) = p.parent().filter(|d| *d != b && p.exists()) {
                        if !out.contains(&parent.to_path_buf()) {
                            out.push(parent.into());
                        }
                    }
                }
            }
        }
        out.push(dir.join("remote"));
    }
    // Da pasta mais rasa para a mais funda, para as internas serem descartadas depois.
    out.sort_by_key(|p| p.components().count());
    out
}

/// Jogos Unity trazem empresa e produto em `<jogo>_Data\app.info`.
fn unity(install: &Path) -> Option<(String, String)> {
    let data = std::fs::read_dir(install)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().ends_with("_Data") && e.path().join("app.info").is_file())?;
    let t = std::fs::read_to_string(data.path().join("app.info")).ok()?;
    let mut l = t.lines().map(str::trim).filter(|s| !s.is_empty() && !s.contains(['\\', '/']) && *s != "..");
    Some((l.next()?.to_string(), l.next()?.to_string()))
}

/// Jogos Unreal têm a pasta do projeto com `Binaries\Win64` dentro da instalação.
fn unreal(install: &Path) -> Option<String> {
    std::fs::read_dir(install).ok()?.flatten().find_map(|e| {
        let n = e.file_name().to_string_lossy().into_owned();
        let win = e.path().join(r"Binaries\Win64");
        (n != "Engine" && win.is_dir()).then_some(n)
    })
}

fn measure(p: &Path) -> (u64, u64, u64) {
    let (mut bytes, mut files, mut modified) = (0, 0, 0);
    scan::walk(p, 8, &mut |_, e| {
        if !e.dir {
            bytes += e.size;
            files += 1;
            modified = modified.max(e.modified);
        }
    });
    (bytes, files, modified)
}

/* ───────────── Limpeza ───────────── */

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Logs,
    Crashes,
    Shaders,
    Webcache,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Junk {
    /// Identifica o item no pedido de limpeza.
    pub id: String,
    pub kind: Kind,
    pub title: &'static str,
    pub path: PathBuf,
    pub bytes: u64,
    pub files: u64,
    #[serde(skip)]
    target: Target,
}

#[derive(Clone, Debug)]
enum Target {
    Dir,
    Files(Vec<PathBuf>),
}

/// Arquivos mais novos que isto podem estar sendo escritos agora.
const FRESH_MS: u64 = 60 * 60 * 1000;

pub fn junk(g: &Game, h: &Homes) -> Vec<Junk> {
    let mut out = vec![];
    let mut dir = |kind: Kind, title: &'static str, path: PathBuf| {
        let (bytes, files, _) = if path.is_dir() { measure(&path) } else { (0, 0, 0) };
        if files > 0 {
            out.push(Junk {
                id: path.to_string_lossy().to_lowercase(),
                kind,
                title,
                path,
                bytes,
                files,
                target: Target::Dir,
            });
        }
    };
    if let (Some(local), Some(p)) = (&h.local, unreal(&g.path)) {
        let s = local.join(p).join("Saved");
        dir(Kind::Logs, "Registros do jogo", s.join("Logs"));
        dir(Kind::Crashes, "Relatórios de travamento", s.join("Crashes"));
        for e in std::fs::read_dir(&s).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().to_lowercase().starts_with("webcache") {
                dir(Kind::Webcache, "Cache do navegador interno", e.path());
            }
        }
    }
    let unity_dir = h.local_low.as_ref().zip(unity(&g.path)).map(|(l, (c, p))| l.join(c).join(p));
    if let Some(u) = &unity_dir {
        dir(Kind::Crashes, "Relatórios de travamento", u.join("Crashes"));
    }
    if let (Some(lib), "steam") = (&g.library, g.store) {
        dir(Kind::Shaders, "Cache de shaders da Steam", lib.join("shadercache").join(&g.key));
    }

    let mut files = |kind: Kind, title: &'static str, root: &Path, depth: usize, pick: &dyn Fn(&str) -> bool| {
        let (mut list, mut bytes) = (vec![], 0);
        let limit = now_ms().saturating_sub(FRESH_MS);
        scan::walk(root, depth, &mut |p, e| {
            if !e.dir && e.modified < limit && pick(&e.name.to_lowercase()) {
                bytes += e.size;
                list.push(p.to_path_buf());
            }
        });
        if !list.is_empty() {
            out.push(Junk {
                id: format!("{}|{title}", root.to_string_lossy().to_lowercase()),
                kind,
                title,
                path: root.into(),
                bytes,
                files: list.len() as u64,
                target: Target::Files(list),
            });
        }
    };
    if let Some(u) = &unity_dir {
        files(Kind::Logs, "Registros do jogo", u, 0, &|n| {
            matches!(n, "player.log" | "player-prev.log" | "output_log.txt")
        });
    }
    files(Kind::Logs, "Registros na pasta do jogo", &g.path, 5, &|n| n.ends_with(".log"));
    files(Kind::Crashes, "Despejos de memória na pasta do jogo", &g.path, 5, &|n| {
        n.ends_with(".dmp") || n.ends_with(".mdmp")
    });
    out
}

/// Limpa só o que a própria busca acabou de confirmar. Um pedido com outro caminho não encontra nada.
pub fn clean(list: &[Junk], ids: &[String]) -> Freed {
    let mut f = Freed::default();
    for j in list.iter().filter(|j| ids.contains(&j.id)) {
        f.add(match &j.target {
            Target::Dir => wipe::empty_dir(&j.path, &|_| false),
            Target::Files(l) => wipe::remove_files(l),
        });
    }
    f
}

/* ───────────── Executáveis ───────────── */

/// Programas que acompanham o jogo mas não são ele.
const HELPERS: &[&str] = &[
    "unitycrashhandler",
    "crashreport",
    "crashpad",
    "crashsender",
    "crashhandler",
    "redist",
    "vc_",
    "vcredist",
    "dxsetup",
    "directx",
    "dotnet",
    "setup",
    "install",
    "unins",
    "easyanticheat",
    "beservice",
    "battleye",
    "eac_launcher",
    "touchup",
    "cleanup",
    "webhelper",
    "cefprocess",
    "subprocess",
    "update",
    "ffmpeg",
    "7z",
    "report",
    "benchmark",
    "oalinst",
    "physx",
    "activation",
    "language",
    "config",
    "dedicated",
    "server",
    "vconsole",
    "hammer",
    "resourcecompiler",
];

/// Siglas usadas no nome do programa: "Counter-Strike 2" é cs2.exe e "Grand Theft Auto V" é gta5.exe.
fn acronyms(name: &str) -> Vec<String> {
    const ROMAN: [&str; 10] = ["i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x"];
    let name = name.replace(['\'', '’', '™', '®'], "").to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let join = |number: &dyn Fn(usize, &str) -> String| -> String {
        words
            .iter()
            .enumerate()
            .map(|(i, w)| match ROMAN.iter().position(|r| r == w).filter(|_| i > 0) {
                Some(n) => number(n + 1, w),
                None if w.chars().all(|c| c.is_ascii_digit()) => w.to_string(),
                None => w.chars().take(1).collect(),
            })
            .collect()
    };
    let mut v = vec![join(&|_, w| w.into()), join(&|n, _| n.to_string())];
    v.retain(|a| a.len() >= 3);
    v.dedup();
    v
}

/// Candidatos a executável do jogo, do mais provável ao menos.
pub fn executables(g: &Game) -> Vec<PathBuf> {
    let (names, short) = (names(g), acronyms(&g.name));
    let mut l: Vec<(i64, PathBuf)> = vec![];
    scan::walk(&g.path, 5, &mut |p, e| {
        let n = e.name.to_lowercase();
        let Some(stem) = n.strip_suffix(".exe").filter(|_| !e.dir) else { return };
        if HELPERS.iter().any(|h| stem.contains(h)) {
            return;
        }
        let k = norm(stem);
        let mut score = (e.size / 1_000_000).min(200) as i64;
        if names.contains(&k) || short.contains(&k) {
            score += 400;
        } else if k.len() >= 3 && names.iter().any(|x| x.contains(&k) || k.contains(x.as_str())) {
            score += 200;
        }
        // O executável final da Unreal; o da raiz é só um iniciador.
        score += if stem.ends_with("-shipping") { 600 } else { 0 };
        score -= if stem.contains("launcher") { 300 } else { 0 };
        l.push((score, p.to_path_buf()));
    });
    l.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    l.truncate(8);
    l.into_iter().map(|(_, p)| p).collect()
}

/// Tamanho da pasta inteira, medido em disco.
pub fn folder_size(p: &Path, threads: usize, progress: &Progress, cancel: &AtomicBool) -> Option<(u64, u64)> {
    let t = scan::scan(p, threads, progress, cancel).ok()??;
    Some((t.dirs[0].size, t.dirs[0].files as u64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    struct Pc {
        root: PathBuf,
        homes: Homes,
    }

    fn pc(name: &str) -> Pc {
        let root = temp_dir(name);
        let d = |n: &str| Some(root.join(n));
        Pc {
            homes: Homes {
                documents: d("Documentos"),
                saved_games: d("Jogos Salvos"),
                local: d("Local"),
                local_low: d("LocalLow"),
                roaming: d("Roaming"),
                program_data: d("ProgramData"),
                steam: d("Steam"),
            },
            root,
        }
    }

    fn put(p: PathBuf, bytes: usize) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![1u8; bytes]).unwrap();
    }

    fn game(pc: &Pc, name: &str, store: &'static str, key: &str) -> Game {
        let lib = pc.root.join(r"Steam\steamapps");
        let path = lib.join("common").join(name);
        std::fs::create_dir_all(&path).unwrap();
        Game {
            id: format!("{store}:{key}"),
            name: name.into(),
            store,
            path,
            declared: None,
            last_played: None,
            launch: None,
            launch_args: String::new(),
            key: key.into(),
            library: Some(lib),
        }
    }

    #[test]
    fn acha_saves_de_cada_origem() {
        let pc = pc("saves");
        let g = game(&pc, "Hollow Knight", "steam", "367520");
        put(g.path.join(r"hollow_knight_Data\app.info"), 0);
        std::fs::write(g.path.join(r"hollow_knight_Data\app.info"), "Team Cherry\nHollow Knight").unwrap();
        put(pc.root.join(r"LocalLow\Team Cherry\Hollow Knight\user1.dat"), 100);
        put(pc.root.join(r"Steam\userdata\99\367520\remote\nuvem.dat"), 50);
        put(pc.root.join(r"Documentos\My Games\Hollow Knight\config.ini"), 10);
        let l = find(&g, &pc.homes);
        let show: Vec<(String, u64, bool)> = l
            .iter()
            .map(|p| (p.path.strip_prefix(&pc.root).unwrap().to_string_lossy().into_owned(), p.bytes, p.certain))
            .collect();
        assert_eq!(
            show,
            [
                (r"Steam\userdata\99\367520\remote".to_string(), 50, true),
                (r"LocalLow\Team Cherry\Hollow Knight".into(), 100, true),
                (r"Documentos\My Games\Hollow Knight".into(), 10, false),
            ]
        );
        std::fs::remove_dir_all(pc.root).unwrap();
    }

    #[test]
    fn procura_dentro_da_pasta_da_produtora() {
        let pc = pc("produtora");
        let g = Game { name: "The Witcher 3: Wild Hunt".into(), ..game(&pc, "W3 GOTY", "gog", "1") };
        put(pc.root.join(r"Documentos\The Witcher 3\gamesaves\a.sav"), 30);
        put(pc.root.join(r"Jogos Salvos\CD Projekt Red\The Witcher 3\b.sav"), 40);
        put(pc.root.join(r"Local\Temp\The Witcher 3\resto.tmp"), 50);
        put(pc.root.join(r"Local\CD Projekt Red\Outro Jogo\c.sav"), 60);
        let l: Vec<u64> = find(&g, &pc.homes).iter().map(|p| p.bytes).collect();
        assert_eq!(l, [30, 40]);
        std::fs::remove_dir_all(pc.root).unwrap();
    }

    #[test]
    fn segue_o_mapa_da_steam_cloud() {
        let pc = pc("nuvem");
        let g = game(&pc, "Jogo Qualquer", "steam", "42");
        put(pc.root.join(r"Roaming\Estudio\Slot1\save.sav"), 70);
        put(pc.root.join(r"Roaming\solto.sav"), 70);
        put(pc.root.join(r"Steam\userdata\1\42\x"), 1);
        std::fs::write(
            pc.root.join(r"Steam\userdata\1\42\remotecache.vdf"),
            r#""42" { "ChangeNumber" "1" "Estudio/Slot1/save.sav" { "root" "4" } "solto.sav" { "root" "4" } "../fora.sav" { "root" "4" } "sumiu/a.sav" { "root" "2" } }"#,
        )
        .unwrap();
        let l = find(&g, &pc.homes);
        assert_eq!(l.len(), 1, "{l:?}");
        assert!(l[0].path.ends_with(r"Roaming\Estudio\Slot1") && l[0].source == CLOUD);
        std::fs::remove_dir_all(pc.root).unwrap();
    }

    #[test]
    fn limpa_so_logs_e_caches_conhecidos() {
        let pc = pc("lixo");
        let g = game(&pc, "Palworld", "steam", "1623730");
        put(g.path.join(r"Pal\Binaries\Win64\Palworld-Win64-Shipping.exe"), 9000);
        put(pc.root.join(r"Local\Pal\Saved\Logs\Pal.log"), 5000);
        put(pc.root.join(r"Local\Pal\Saved\SaveGames\1\Level.sav"), 700);
        put(pc.root.join(r"Local\Pal\Saved\webcache_4430\dados"), 300);
        put(pc.root.join(r"Steam\steamapps\shadercache\1623730\fozpipelinesv6\x.foz"), 400);
        put(g.path.join(r"Pal\erro.dmp"), 800);
        put(g.path.join("agora.log"), 20);
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400);
        std::fs::File::options().write(true).open(g.path.join(r"Pal\erro.dmp")).unwrap().set_modified(old).unwrap();
        let l = junk(&g, &pc.homes);
        let kinds: Vec<Kind> = l.iter().map(|j| j.kind).collect();
        assert_eq!(kinds, [Kind::Logs, Kind::Webcache, Kind::Shaders, Kind::Crashes], "{l:?}");
        // Um id que não veio da busca não apaga nada.
        assert_eq!(clean(&l, &[r"c:\windows".into()]), Freed::default());
        let ids: Vec<String> = l.iter().map(|j| j.id.clone()).collect();
        let f = clean(&l, &ids);
        assert_eq!((f.files, f.kept), (4, 0));
        assert!(pc.root.join(r"Local\Pal\Saved\SaveGames\1\Level.sav").exists());
        assert!(g.path.join("agora.log").exists() && !g.path.join(r"Pal\erro.dmp").exists());
        assert_eq!(executables(&g).len(), 1);
        std::fs::remove_dir_all(pc.root).unwrap();
    }

    #[test]
    fn siglas_dos_jogos() {
        assert_eq!(acronyms("Counter-Strike 2"), ["cs2"]);
        assert_eq!(acronyms("Grand Theft Auto V"), ["gtav", "gta5"]);
        assert_eq!(acronyms("Baldur's Gate 3"), ["bg3"]);
        assert_eq!(acronyms("Red Dead Redemption 2"), ["rdr2"]);
        assert!(acronyms("Hades").is_empty());
    }

    #[test]
    fn escolhe_o_executavel_do_jogo() {
        let pc = pc("exes");
        let g = game(&pc, "Hades", "steam", "1145360");
        for (p, n) in [
            (r"x64\Hades.exe", 2_000_000),
            (r"UnityCrashHandler64.exe", 9_000_000),
            (r"_CommonRedist\vcredist_x64.exe", 9_000_000),
            (r"tools\Editor.exe", 5_000_000),
        ] {
            put(g.path.join(p), n);
        }
        let l = executables(&g);
        assert!(l[0].ends_with(r"x64\Hades.exe"), "{l:?}");
        assert_eq!(l.len(), 2);
        // A ferramenta de console da Valve é maior que o próprio jogo.
        let g = game(&pc, "Counter-Strike 2", "steam", "730");
        for (p, n) in [(r"game\bin\win64\cs2.exe", 3_000_000), (r"game\bin\win64\assettool.exe", 90_000_000)] {
            put(g.path.join(p), n);
        }
        assert!(executables(&g)[0].ends_with("cs2.exe"));
        std::fs::remove_dir_all(pc.root).unwrap();
    }
}
