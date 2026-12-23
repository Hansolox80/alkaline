//! Ajustes do Windows para jogos, todos reversíveis, e programas em segundo plano que podem ser fechados.

use crate::core::apps::{self, App};
use crate::core::sys::tweaks::{self, Tweak};
use crate::core::win::memory;
use crate::core::{ApiError, Ctx, Res};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    id: Tweak,
    title: &'static str,
    detail: &'static str,
    /// `None` quando não dá para saber; `reason` diz por quê.
    on: Option<bool>,
    reason: Option<String>,
    needs_admin: bool,
    needs_reboot: bool,
    /// Já escolhido, à espera de reiniciar o Windows.
    pending: bool,
    /// Quando o alkaline alterou este ajuste, se ainda dá para desfazer.
    changed: Option<u64>,
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Vec<Row>> {
    Ok(tweaks::ALL
        .into_iter()
        .map(|t| {
            let on = t.is_on();
            Row {
                id: t,
                title: t.title(),
                detail: t.detail(),
                reason: on.as_ref().err().map(|e| e.message.clone()),
                on: on.ok(),
                needs_admin: t.needs_admin(),
                needs_reboot: t.needs_reboot(),
                pending: t.pending(),
                changed: t.active(&ctx.rollback).iter().map(|e| e.ts).min(),
            }
        })
        .collect())
}

#[derive(Deserialize)]
pub struct SetArgs {
    tweaks: Vec<Tweak>,
    on: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    /// Ajustes que mudaram agora.
    changed: usize,
    needs_reboot: bool,
    failed: Vec<Failure>,
}

#[derive(Serialize)]
pub struct Failure {
    title: &'static str,
    message: String,
}

/// Liga ou desliga um ou vários ajustes. Um que falha não impede os outros.
pub fn set(ctx: &Arc<Ctx>, a: SetArgs) -> Res<Applied> {
    let mut out = Applied { changed: 0, needs_reboot: false, failed: vec![] };
    for t in a.tweaks {
        let r = match t.needs_admin() {
            true => ctx.require_admin(t.title()),
            false => Ok(()),
        };
        match r.and_then(|_| t.set(&ctx.rollback, "optimizer", a.on)) {
            Ok(0) => {}
            Ok(_) => {
                out.changed += 1;
                out.needs_reboot |= t.needs_reboot();
            }
            Err(e) => out.failed.push(Failure { title: t.title(), message: e.message }),
        }
    }
    Ok(out)
}

#[derive(Deserialize)]
pub struct UndoArgs {
    tweak: Tweak,
}

/// Devolve o ajuste ao que era antes do alkaline.
pub fn undo(ctx: &Arc<Ctx>, a: UndoArgs) -> Res<usize> {
    if a.tweak.needs_admin() {
        ctx.require_admin(a.tweak.title())?;
    }
    a.tweak.undo(&ctx.rollback)
}

/* ───────────── Programas em segundo plano ───────────── */

/// Programas fechados por aqui, para reabrir.
static CLOSED: Mutex<Vec<App>> = Mutex::new(Vec::new());

#[derive(Serialize)]
pub struct Background {
    #[serde(flatten)]
    app: App,
    /// O que para de funcionar enquanto o programa estiver fechado.
    loses: Option<&'static str>,
}

#[derive(Serialize)]
pub struct Apps {
    apps: Vec<Background>,
    /// Fechados por aqui e ainda não reabertos, com a memória que ocupavam.
    closed: Vec<App>,
    ram: Ram,
}

#[derive(Serialize)]
pub struct Ram {
    used: u64,
    total: u64,
}

pub fn list(_: &Arc<Ctx>, _: ()) -> Res<Apps> {
    let running = apps::running();
    let mut closed = CLOSED.lock();
    // O que voltou a abrir sozinho, ou pela pessoa, sai da lista.
    closed.retain(|c| !running.iter().any(|a| a.path.eq_ignore_ascii_case(&c.path)));
    let (total, free) = memory();
    Ok(Apps {
        closed: closed.clone(),
        apps: running.into_iter().map(|app| Background { loses: loses(&app.exe), app }).collect(),
        ram: Ram { used: total.saturating_sub(free), total },
    })
}

#[derive(Deserialize)]
pub struct CloseArgs {
    /// Nomes dos executáveis.
    apps: Vec<String>,
}

#[derive(Serialize, Debug)]
pub struct Closed {
    closed: Vec<String>,
    /// Continuaram abertos, em geral porque há algo a salvar.
    kept: Vec<String>,
    /// Memória que os programas fechados ocupavam.
    freed: u64,
}

pub fn close(_: &Arc<Ctx>, a: CloseArgs) -> Res<Closed> {
    if a.apps.is_empty() {
        return Err(ApiError::invalid("Escolha ao menos um programa."));
    }
    let before = apps::running();
    let r = apps::close(&a.apps);
    let gone: Vec<App> =
        before.into_iter().filter(|a| r.closed.iter().any(|p| p.eq_ignore_ascii_case(&a.path))).collect();
    let out = Closed {
        closed: gone.iter().map(|a| a.exe.clone()).collect(),
        kept: r.kept,
        freed: gone.iter().map(|a| a.memory).sum(),
    };
    let mut closed = CLOSED.lock();
    closed.retain(|c| !gone.iter().any(|g| g.path == c.path));
    closed.extend(gone);
    Ok(out)
}

#[derive(Deserialize)]
pub struct ReopenArgs {
    /// Nomes dos executáveis; vazio reabre todos.
    apps: Vec<String>,
}

/// Reabre o que foi fechado por aqui. Devolve os que não abriram.
pub fn reopen(_: &Arc<Ctx>, a: ReopenArgs) -> Res<Vec<String>> {
    let list: Vec<App> = {
        let mut closed = CLOSED.lock();
        let (go, stay) = std::mem::take(&mut *closed)
            .into_iter()
            .partition(|c| a.apps.is_empty() || a.apps.iter().any(|n| n.eq_ignore_ascii_case(&c.exe)));
        *closed = stay;
        go
    };
    Ok(apps::reopen(&list.into_iter().map(|c| c.path).collect::<Vec<_>>()))
}

/// Programas conhecidos cuja ausência a pessoa sente.
fn loses(exe: &str) -> Option<&'static str> {
    let n = exe.to_lowercase();
    let any = |l: &[&str]| l.iter().any(|p| n.starts_with(p));
    Some(if any(&["onedrive", "googledrivefs", "dropbox", "icloud", "megasync"]) {
        "Arquivos param de sincronizar"
    } else if any(&["discord", "ms-teams", "teams", "slack", "whatsapp", "telegram", "zoom", "skype", "signal"]) {
        "Mensagens e chamadas param de chegar"
    } else if any(&["steam.exe", "steamservice"]) {
        "Jogos da Steam abertos podem fechar"
    } else if any(&[
        "epicgameslauncher",
        "eadesktop",
        "eabackgroundservice",
        "upc.exe",
        "ubisoftconnect",
        "battle.net",
        "agent.exe",
        "riotclient",
        "galaxyclient",
        "xboxpcapp",
    ]) {
        "Jogos desta loja podem pedir para abri-la de novo"
    } else if any(&["chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc.exe"]) {
        "Abas e downloads abertos se fecham"
    } else if any(&["spotify", "itunes", "applemusic", "deezer", "tidal"]) {
        "A música para"
    } else if any(&["icue", "razer", "lghub", "logioptions", "steelseries", "hyperx", "openrgb", "signalrgb"]) {
        "Iluminação, macros e perfis do periférico voltam ao padrão"
    } else if any(&["obs", "streamlabs", "medal", "outplayed", "nvidia share", "nvsphelper"]) {
        "Gravações e transmissões são interrompidas"
    } else if any(&["wallpaper", "rainmeter", "lively"]) {
        "O papel de parede ou os widgets animados param"
    } else if any(&["phoneexperiencehost", "yourphone", "crossdevice"]) {
        "A conexão com o celular é interrompida"
    } else if any(&["1password", "bitwarden", "keepass", "lastpass", "dashlane"]) {
        "O preenchimento de senhas para"
    } else if any(&["powertoys", "autohotkey", "everything", "sharex", "lightshot"]) {
        "Atalhos deste programa param de funcionar"
    } else if any(&[
        "googleupdate",
        "adobearm",
        "ccxprocess",
        "adobecollabsync",
        "adobeupdate",
        "jusched",
        "opera_autoupdate",
    ]) {
        "Só as atualizações automáticas dele"
    } else {
        return None;
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};

    #[test]
    fn liga_varios_e_desfaz_um() {
        let _one = tweaks::TEST.lock();
        let ctx = Ctx::new(Paths::at(temp_dir("optimizer")));
        let was = |t: Tweak| t.is_on().unwrap();
        let pair = [Tweak::GameMode, Tweak::DisableGameDvr];
        let before = pair.map(was);
        for t in pair {
            t.set(&ctx.rollback, "optimizer", false).unwrap();
        }
        let r = set(&ctx, SetArgs { tweaks: pair.to_vec(), on: true }).unwrap();
        assert!(r.failed.is_empty() && !r.needs_reboot);
        assert!(pair.iter().all(|t| was(*t)));
        let rows = status(&ctx, ()).unwrap();
        assert_eq!(rows.len(), tweaks::ALL.len());
        for t in pair {
            undo(&ctx, UndoArgs { tweak: t }).unwrap();
        }
        assert_eq!(pair.map(was), before);
        assert_eq!(ctx.rollback.active_count(), 0);
    }

    #[test]
    fn diz_o_que_se_perde() {
        assert!(loses("OneDrive.exe").unwrap().contains("sincronizar"));
        assert!(loses("Discord.exe").is_some());
        assert!(loses("programa.exe").is_none());
    }

    #[test]
    fn fechar_exige_escolha() {
        let ctx = Ctx::new(Paths::at(temp_dir("optimizer-close")));
        assert_eq!(close(&ctx, CloseArgs { apps: vec![] }).unwrap_err().code, "invalid");
        let r = close(&ctx, CloseArgs { apps: vec!["lsass.exe".into(), "nao-existe.exe".into()] }).unwrap();
        assert!(r.closed.is_empty() && r.freed == 0, "{r:?}");
    }
}
