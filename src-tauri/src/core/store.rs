//! Aplicativos da Microsoft Store: nomes legíveis a partir do pacote instalado.

use super::win::resource_text;
use std::path::{Path, PathBuf};

/// Texto do manifesto. "ms-resource:..." aponta para um texto traduzido dentro do pacote `full`.
pub fn text(full: &str, value: &str) -> Option<String> {
    let v = value.trim();
    if !v.starts_with("ms-resource:") {
        return resource_text(v);
    }
    resource_uris(full, v).iter().find_map(|u| resource_text(&format!("@{{{full}?{u}}}")))
}

/// O manifesto pode abreviar o endereço do recurso; o Windows só aceita a forma completa.
fn resource_uris(full: &str, v: &str) -> Vec<String> {
    let name = full.split('_').next().unwrap_or(full);
    let rest = v.trim_start_matches("ms-resource:");
    if let Some(r) = rest.strip_prefix("///") {
        return vec![format!("ms-resource://{name}/{r}")];
    }
    if rest.starts_with("//") {
        return vec![v.to_string()];
    }
    let r = rest.trim_start_matches('/');
    let (direct, inside) = (format!("ms-resource://{name}/{r}"), format!("ms-resource://{name}/Resources/{r}"));
    if r.contains('/') {
        vec![direct, inside]
    } else {
        vec![inside, direct]
    }
}

/// "Microsoft.WindowsTerminal_8wekyb3d8bbwe" → "Windows Terminal". Para quando o pacote não informa o nome.
pub fn from_identity(id: &str) -> String {
    let name = id.split('_').next().unwrap_or(id);
    let last = name.rsplit('.').next().unwrap_or(name);
    let mut out = String::new();
    let mut before = ' ';
    for c in last.chars() {
        if c.is_uppercase() && before.is_lowercase() {
            out.push(' ');
        }
        out.push(c);
        before = c;
    }
    out
}

/// Um programa declarado no manifesto do pacote.
#[derive(Clone, Debug, Default, PartialEq)]
struct Entry {
    /// Como o manifesto escreve, talvez apontando para um recurso.
    name: Option<String>,
    exe: Option<String>,
    /// Tarefas de inicialização.
    tasks: Vec<String>,
}

fn entries(xml: &str) -> Vec<Entry> {
    let Ok(doc) = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')) else { return vec![] };
    let apps = doc.descendants().filter(|n| n.tag_name().name() == "Application");
    apps.map(|a| {
        let find = |tag: &'static str| a.descendants().filter(move |n| n.tag_name().name() == tag);
        Entry {
            name: find("VisualElements").next().and_then(|v| v.attribute("DisplayName")).map(String::from),
            exe: a.attribute("Executable").map(|e| e.replace('/', r"\")),
            tasks: find("StartupTask").filter_map(|t| t.attribute("TaskId")).map(String::from).collect(),
        }
    })
    .collect()
}

fn manifest(root: &Path) -> Vec<Entry> {
    std::fs::read_to_string(root.join("AppxManifest.xml")).map(|x| entries(&x)).unwrap_or_default()
}

/// Nome do programa que registrou uma tarefa de inicialização. Um pacote pode trazer vários programas.
pub fn startup_name(full: &str, root: &Path, task: &str) -> Option<String> {
    let e = manifest(root).into_iter().find(|e| e.tasks.iter().any(|t| t.eq_ignore_ascii_case(task)))?;
    text(full, &e.name?)
}

/// Nome de um executável instalado pela Loja. `None` para programas comuns.
pub fn name_of(exe: &str) -> Option<String> {
    let (full, root, inside) = split(exe)?;
    let l = manifest(&root);
    let own = |e: &&Entry| e.exe.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(inside));
    let e = l.iter().find(own).or(l.first())?;
    text(full, e.name.as_deref()?).or_else(|| Some(from_identity(full)))
}

/// (pacote, pasta do pacote, caminho dentro dele)
fn split(exe: &str) -> Option<(&str, PathBuf, &str)> {
    const DIR: &str = r"\windowsapps\";
    let at = exe.to_ascii_lowercase().find(DIR)? + DIR.len();
    let (full, inside) = exe[at..].split_once('\\')?;
    Some((full, PathBuf::from(&exe[..at + full.len()]), inside))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: &str = "Microsoft.Todos_2.114_x64__8wekyb3d8bbwe";

    #[test]
    fn completa_o_endereco_do_recurso() {
        let u = |v: &str| resource_uris(FULL, v);
        assert_eq!(u("ms-resource:app_name")[0], "ms-resource://Microsoft.Todos/Resources/app_name");
        assert_eq!(u("ms-resource:Resources/Nome")[0], "ms-resource://Microsoft.Todos/Resources/Nome");
        assert_eq!(u("ms-resource:///Resources/Nome")[0], "ms-resource://Microsoft.Todos/Resources/Nome");
        assert_eq!(u("ms-resource://Outro/Mapa/Nome"), ["ms-resource://Outro/Mapa/Nome"]);
        assert_eq!(text(FULL, "Telegram Desktop").as_deref(), Some("Telegram Desktop"));
    }

    #[test]
    fn nome_a_partir_do_pacote() {
        assert_eq!(from_identity("Microsoft.WindowsTerminal_8wekyb3d8bbwe"), "Windows Terminal");
        assert_eq!(from_identity("SpotifyAB.SpotifyMusic_1.2_x64__zpdnekdrzrea0"), "Spotify Music");
        assert_eq!(from_identity("Claude_pzs8sxrjxfjjc"), "Claude");
    }

    #[test]
    fn le_o_manifesto() {
        let xml = r#"<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10" xmlns:uap="u" xmlns:desktop="d">
<Applications>
<Application Id="Cal" Executable="cal/Calendar.exe"><uap:VisualElements DisplayName="Calendar"/>
<Extensions><desktop:Extension Category="windows.startupTask"><desktop:StartupTask TaskId="CalendarStartupId" DisplayName="x"/></desktop:Extension></Extensions></Application>
<Application Id="Files" Executable="Files.exe"><uap:VisualElements DisplayName="ms-resource:Nome"/></Application>
</Applications></Package>"#;
        let l = entries(xml);
        assert_eq!((l.len(), l[0].exe.as_deref()), (2, Some(r"cal\Calendar.exe")));
        assert_eq!(l[0].tasks, ["CalendarStartupId"]);
        assert!(entries("lixo").is_empty());
        let (full, root, inside) = split(r"C:\Program Files\WindowsApps\A.B_1_x64__h\app\B.exe").unwrap();
        assert_eq!((full, inside), ("A.B_1_x64__h", r"app\B.exe"));
        assert!(root.ends_with("A.B_1_x64__h"));
        assert!(split(r"C:\Program Files\B\B.exe").is_none());
    }
}
