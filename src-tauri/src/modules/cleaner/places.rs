//! Lista fechada de pastas que podem ser esvaziadas. Nada fora dela é apagado.

use crate::core::folders;
use crate::core::reg::{self, Hive};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rule {
    /// Cache recriado pelo driver ou pelo jogo: tudo pode sair.
    All,
    /// Só o que não muda há tantas horas: programas abertos usam os arquivos novos.
    OlderThan(u64),
}

pub struct Place {
    pub id: &'static str,
    pub group: &'static str,
    pub title: &'static str,
    pub detail: &'static str,
    pub admin: bool,
    pub rule: Rule,
    /// Pastas desta categoria que existem neste PC.
    pub found: Vec<PathBuf>,
}

/// Raízes usadas para montar os caminhos. Separadas para os testes.
#[derive(Default)]
pub struct Roots {
    pub local: Option<PathBuf>,
    pub local_low: Option<PathBuf>,
    pub windows: Option<PathBuf>,
    pub steam: Vec<PathBuf>,
}

impl Roots {
    pub fn real() -> Self {
        Self {
            local: folders::local(),
            local_low: folders::local_low(),
            windows: folders::windows(),
            steam: steam_libraries(),
        }
    }
}

pub fn all() -> Vec<Place> {
    build(&Roots::real())
}

fn build(r: &Roots) -> Vec<Place> {
    let local = |l: &[&str]| -> Vec<PathBuf> { l.iter().filter_map(|p| Some(r.local.as_ref()?.join(p))).collect() };
    let low = |l: &[&str]| -> Vec<PathBuf> { l.iter().filter_map(|p| Some(r.local_low.as_ref()?.join(p))).collect() };
    let win = |p: &str| -> Vec<PathBuf> { r.windows.iter().map(|w| w.join(p)).collect() };
    let shaders = "Os shaders são recompilados no próximo uso. A primeira partida de cada jogo pode engasgar um pouco.";
    let list = [
        Place {
            id: "nvidia",
            group: "shaders",
            title: "Shaders NVIDIA (DXCache e GLCache)",
            detail: shaders,
            admin: false,
            rule: Rule::All,
            found: [
                local(&[r"NVIDIA\DXCache", r"NVIDIA\GLCache", r"NVIDIA Corporation\NV_Cache"]),
                low(&[r"NVIDIA\PerDriverVersion\DXCache", r"NVIDIA\PerDriverVersion\GLCache"]),
            ]
            .concat(),
        },
        Place {
            id: "amd",
            group: "shaders",
            title: "Shaders AMD",
            detail: shaders,
            admin: false,
            rule: Rule::All,
            found: [
                local(&[
                    r"AMD\DxCache",
                    r"AMD\DxcCache",
                    r"AMD\GLCache",
                    r"AMD\VkCache",
                    r"AMD\OglpCache",
                    r"AMD\Dx9Cache",
                ]),
                low(&[r"AMD\DxCache", r"AMD\DxcCache"]),
            ]
            .concat(),
        },
        Place {
            id: "intel",
            group: "shaders",
            title: "Shaders Intel",
            detail: shaders,
            admin: false,
            rule: Rule::All,
            found: low(&[r"Intel\ShaderCache"]),
        },
        Place {
            id: "directx",
            group: "shaders",
            title: "Cache de shaders do DirectX",
            detail: shaders,
            admin: false,
            rule: Rule::All,
            found: local(&["D3DSCache"]),
        },
        Place {
            id: "steam",
            group: "shaders",
            title: "Cache de shaders da Steam",
            detail: "A Steam baixa ou recria o cache de cada jogo quando ele é aberto.",
            admin: false,
            rule: Rule::All,
            found: r.steam.iter().map(|l| l.join(r"steamapps\shadercache")).collect(),
        },
        Place {
            id: "temp",
            group: "temp",
            title: "Temporários do usuário",
            detail: "Restos de instaladores e programas. O que mudou nas últimas 24 horas fica no lugar.",
            admin: false,
            rule: Rule::OlderThan(24),
            found: local(&["Temp"]),
        },
        Place {
            id: "wintemp",
            group: "temp",
            title: "Temporários do Windows",
            detail: "Restos de instaladores e serviços. O que mudou nas últimas 24 horas fica no lugar.",
            admin: true,
            rule: Rule::OlderThan(24),
            found: win("Temp"),
        },
        Place {
            id: "update",
            group: "update",
            title: "Downloads antigos do Windows Update",
            detail: "Pacotes parados há mais de 10 dias. O Windows baixa de novo se ainda precisar de algum.",
            admin: true,
            rule: Rule::OlderThan(24 * 10),
            found: win(r"SoftwareDistribution\Download"),
        },
    ];
    list.into_iter()
        .map(|p| Place { found: p.found.into_iter().filter(|f| f.is_dir()).collect(), ..p })
        .filter(|p| !p.found.is_empty())
        .collect()
}

/// Bibliotecas da Steam em qualquer unidade.
fn steam_libraries() -> Vec<PathBuf> {
    let root =
        reg::read_str(Hive::Hkcu, r"Software\Valve\Steam", "SteamPath").map(|p| PathBuf::from(p.replace('/', r"\")));
    let Some(root) = root.filter(|p| p.is_dir()) else { return vec![] };
    let text = std::fs::read_to_string(root.join(r"steamapps\libraryfolders.vdf")).unwrap_or_default();
    let mut out = vec![root];
    for p in libraries(&text) {
        if !out.iter().any(|o| o.as_os_str().eq_ignore_ascii_case(&p)) {
            out.push(p);
        }
    }
    out
}

/// Só as linhas `"path"  "D:\\SteamLibrary"` interessam aqui.
fn libraries(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|l| {
            let mut q = l.split('"').skip(1).step_by(2);
            (q.next()? == "path").then(|| q.next())?
        })
        .map(|p| PathBuf::from(p.replace(r"\\", r"\")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    #[test]
    fn so_mostra_o_que_existe() {
        let r = temp_dir("places");
        let d = |p: &str| r.join(p);
        for p in
            [r"Local\NVIDIA\DXCache", r"Low\NVIDIA\PerDriverVersion\DXCache", r"Local\Temp", r"D\steamapps\shadercache"]
        {
            std::fs::create_dir_all(d(p)).unwrap();
        }
        let roots = Roots {
            local: Some(d("Local")),
            local_low: Some(d("Low")),
            windows: Some(d("Windows")),
            steam: vec![d("Steam"), d("D")],
        };
        let l = build(&roots);
        assert_eq!(l.iter().map(|p| p.id).collect::<Vec<_>>(), ["nvidia", "steam", "temp"]);
        assert_eq!((l[0].found.len(), l[1].found.len()), (2, 1));
        // Nada que pertença ao sistema sai sem Admin.
        assert!(build(&Roots { windows: folders::windows(), ..Roots::default() }).iter().all(|p| p.admin));
        std::fs::remove_dir_all(r).unwrap();
    }

    #[test]
    fn bibliotecas_da_steam() {
        let t = "\"libraryfolders\"\n{\n \"0\"\n {\n  \"path\"\t\t\"C:\\\\Steam\"\n  \"label\"\t\"\"\n }\n \"1\" { \n \"path\" \"D:\\\\Jogos\" \n }\n}";
        assert_eq!(libraries(t), [PathBuf::from(r"C:\Steam"), PathBuf::from(r"D:\Jogos")]);
    }
}
