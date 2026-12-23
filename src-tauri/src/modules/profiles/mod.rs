//! Perfis automáticos: quando um jogo abre, aplica as escolhas dele; quando fecha, devolve tudo.
//! Módulo agregador: usa o overlay, as curvas de ventoinha e as predefinições de luzes.
//!
//! O que foi alterado fica gravado antes de valer. Se o app fechar no meio, a devolução acontece na próxima abertura.

use crate::core::dialogs::{pick, Pick};
use crate::core::gpuctl::{self, Preset};
use crate::core::paths::{read_json, write_json};
use crate::core::rollback::Change;
use crate::core::sys::power;
use crate::core::sys::protected::is_protected;
use crate::core::win::{now_ms, process_path};
use crate::core::{apps, procs, ApiError, Ctx, Res};
use crate::modules::{fans, overlay, rgb};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

const FILE: &str = "profiles.json";
const MODULE: &str = "profiles";
const STEP: Duration = Duration::from_secs(2);
const LOG: usize = 40;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Profile {
    pub id: u64,
    pub name: String,
    /// Caminho completo ou só o nome do executável.
    pub exe: String,
    pub enabled: bool,
    /// Plano de energia durante o jogo; ausente = não mexer.
    pub power: Option<String>,
    /// Limite da placa de vídeo durante o jogo; ausente = não mexer.
    pub gpu: Option<Preset>,
    /// Curva aplicada a todas as ventoinhas controláveis; ausente = não mexer.
    pub fan_curve: Option<u32>,
    /// Predefinição de luzes durante o jogo; ausente = não mexer.
    pub rgb: Option<u64>,
    /// Executáveis fechados quando o jogo abre.
    pub close: Vec<String>,
    /// Reabre os programas fechados quando o jogo termina.
    pub reopen: bool,
    pub overlay: bool,
}

/// O perfil em vigor e o que precisa ser devolvido.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Active {
    profile: u64,
    name: String,
    exe: String,
    since: u64,
    fans: bool,
    closed: Vec<String>,
    reopen: bool,
    overlay: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Event {
    ts: u64,
    profile: String,
    text: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    profiles: Vec<Profile>,
    active: Option<Active>,
    log: Vec<Event>,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);
/// Aplicar e devolver levam alguns segundos e nunca se cruzam: a vigia e a tela usam a mesma vez.
static TURN: Mutex<()> = Mutex::new(());
static STOP: AtomicBool = AtomicBool::new(false);

/// Lê e altera os dados. Só grava em disco quando algo mudou.
fn with<R>(ctx: &Ctx, f: impl FnOnce(&mut Store) -> R) -> Res<R> {
    let path = ctx.paths.file(FILE);
    let mut g = STORE.lock();
    let s = g.get_or_insert_with(|| read_json(&path).unwrap_or_default());
    let before = serde_json::to_vec(s).unwrap_or_default();
    let r = f(s);
    if serde_json::to_vec(s).unwrap_or_default() != before {
        write_json(&path, s).map_err(|e| ApiError::from(e).context("Não foi possível salvar os perfis"))?;
    }
    Ok(r)
}

fn note(s: &mut Store, profile: &str, text: String) {
    s.log.push(Event { ts: now_ms(), profile: profile.into(), text });
    let extra = s.log.len().saturating_sub(LOG);
    s.log.drain(..extra);
}

pub fn start(ctx: &Arc<Ctx>) {
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new().name("perfis".into()).spawn(move || {
        while !STOP.load(Ordering::Relaxed) {
            tick(&ctx);
            // Dorme em fatias curtas para encerrar junto com o app.
            for _ in 0..STEP.as_millis() / 100 {
                if STOP.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    });
}

/// Ao sair do app, o plano de energia e o limite da placa de vídeo voltam na hora. Os programas fechados voltam
/// quando o jogo terminar e o alkaline abrir de novo.
pub fn stop(ctx: &Ctx) {
    STOP.store(true, Ordering::Relaxed);
    // O Windows dá poucos segundos para encerrar.
    let _turn = TURN.try_lock_for(Duration::from_secs(3));
    ctx.rollback.revert_all(Some(MODULE));
}

fn tick(ctx: &Arc<Ctx>) {
    let _turn = TURN.lock();
    if STOP.load(Ordering::Relaxed) {
        return;
    }
    let (active, profiles) = {
        let mut g = STORE.lock();
        let s = g.get_or_insert_with(|| read_json(&ctx.paths.file(FILE)).unwrap_or_default());
        // Sem perfis ligados, nem olha a lista de processos.
        if s.active.is_none() && !s.profiles.iter().any(|p| p.enabled) {
            return;
        }
        (s.active.clone(), s.profiles.clone())
    };
    let procs = procs::list(false);
    match active {
        Some(a) if !is_open(&a.exe, &procs) => finish(ctx),
        Some(_) => {}
        None => {
            if let Some(p) = profiles.iter().find(|p| p.enabled && is_open(&p.exe, &procs)) {
                begin(ctx, p);
            }
        }
    }
}

/// O caminho completo só é conferido em processos com o mesmo nome.
fn is_open(exe: &str, procs: &[procs::Proc]) -> bool {
    let name = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    procs.iter().filter(|p| p.name.eq_ignore_ascii_case(name)).any(|p| {
        // Jogos com anti-cheat não deixam ler o caminho; o nome já basta.
        name == exe || process_path(p.pid).is_none_or(|x| x.eq_ignore_ascii_case(exe))
    })
}

fn begin(ctx: &Arc<Ctx>, p: &Profile) {
    let mut done: Vec<String> = vec![];
    let mut a = Active {
        profile: p.id,
        name: p.name.clone(),
        exe: p.exe.clone(),
        since: now_ms(),
        reopen: p.reopen,
        ..Default::default()
    };
    // Grava antes de mexer em qualquer coisa.
    let _ = with(ctx, |s| s.active = Some(a.clone()));
    if let Some(plan) = &p.power {
        let title = format!("Plano de energia durante {}", p.name);
        let r = power::ensure_scheme(plan)
            .and_then(|g| Change::power_scheme(&g))
            .and_then(|c| ctx.rollback.apply(MODULE, &title, c));
        match r {
            Ok(_) => {
                let name = power::list().into_iter().find(|s| s.active).map(|s| s.name).unwrap_or_default();
                done.push(format!("plano de energia {name}"));
            }
            Err(e) => done.push(format!("o plano de energia não mudou ({e})")),
        }
    }
    if let Some(level) = p.gpu {
        match limit_gpus(ctx, &p.name, level) {
            Ok(true) => done.push("limite da placa de vídeo ajustado".into()),
            Ok(false) => {}
            Err(e) => done.push(format!("o limite da placa de vídeo não mudou ({e})")),
        }
    }
    if let Some(curve) = p.fan_curve {
        match fans::set_game(ctx, Some(curve)) {
            Ok(()) => {
                a.fans = true;
                done.push("curva de ventoinha trocada".into());
            }
            Err(e) => done.push(format!("as ventoinhas não mudaram ({e})")),
        }
    }
    if let Some(id) = p.rgb {
        // O módulo de luzes grava em disco o que valia antes.
        done.push(match rgb::hold(ctx, id) {
            Ok((name, 0)) => format!("luzes na predefinição {name}, à espera de um componente conectado"),
            Ok((name, _)) => format!("luzes na predefinição {name}"),
            Err(e) => format!("as luzes não mudaram ({e})"),
        });
    }
    if p.overlay && !overlay::is_on() {
        overlay::turn_on(ctx);
        a.overlay = true;
        done.push("overlay ligado".into());
    }
    if !p.close.is_empty() {
        let c = apps::close(&p.close);
        if !c.closed.is_empty() {
            done.push(format!("{} fechado(s)", list(&c.closed)));
        }
        if !c.kept.is_empty() {
            done.push(format!("{} continuou aberto, talvez com algo a salvar", list(&c.kept)));
        }
        a.closed = c.closed;
    }
    let _ = with(ctx, |s| {
        let text = if done.is_empty() { "nenhum ajuste era necessário".into() } else { done.join("; ") };
        note(s, &p.name, format!("Jogo aberto: {text}."));
        s.active = Some(a);
    });
}

/// Devolve se algo mudou.
fn limit_gpus(ctx: &Ctx, name: &str, level: Preset) -> Res<bool> {
    ctx.require_admin("O limite da placa de vídeo")?;
    let title = format!("Limite da placa de vídeo durante {name}");
    let changed = std::cell::Cell::new(false);
    gpuctl::or_by_clock(|| {
        for c in Change::gpu_limits(|l| level.value(l))? {
            changed.set(ctx.rollback.apply(MODULE, &title, c)?.is_some() || changed.get());
        }
        Ok(())
    })?;
    Ok(changed.get())
}

/// "Discord.exe, chrome.exe"
fn list(paths: &[String]) -> String {
    paths.iter().map(|p| p.rsplit('\\').next().unwrap_or(p)).collect::<Vec<_>>().join(", ")
}

/// Devolve tudo que o perfil mudou.
fn finish(ctx: &Arc<Ctx>) {
    let Some(a) = with(ctx, |s| s.active.clone()).ok().flatten() else { return };
    let mut done = vec![];
    // Pelo histórico, e não por uma lista própria: vale também para o que ficou no meio de uma queda.
    for e in ctx.rollback.active_of(MODULE) {
        let what = match e.change {
            Change::GpuLimit { .. } => "limite da placa de vídeo",
            _ => "plano de energia",
        };
        let text = match ctx.rollback.revert(e.id) {
            Ok(()) => format!("{what} anterior de volta"),
            Err(e) => format!("o {what} não voltou ({e})"),
        };
        if !done.contains(&text) {
            done.push(text);
        }
    }
    if a.fans {
        let _ = fans::set_game(ctx, None);
        done.push("ventoinhas de volta à escolha normal".into());
    }
    match rgb::unhold(ctx) {
        Ok(true) => done.push("luzes de antes de volta".into()),
        Ok(false) => {}
        Err(e) => done.push(format!("as luzes não voltaram ({e})")),
    }
    if a.overlay {
        overlay::turn_off();
        done.push("overlay desligado".into());
    }
    if a.reopen && !a.closed.is_empty() {
        let failed = apps::reopen(&a.closed);
        done.push(if failed.is_empty() {
            format!("{} reaberto(s)", list(&a.closed))
        } else {
            format!("{} não reabriu", failed.join(", "))
        });
    }
    let _ = with(ctx, |s| {
        s.active = None;
        let text = if done.is_empty() { "nada a devolver".into() } else { done.join("; ") };
        note(s, &a.name, format!("Jogo encerrado: {text}."));
    });
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    profiles: Vec<Profile>,
    active: Option<Active>,
    /// Do mais novo ao mais antigo.
    log: Vec<Event>,
    plans: Vec<power::Scheme>,
    curves: Vec<CurveName>,
    lights: Vec<rgb::PresetName>,
}

#[derive(Serialize)]
pub struct CurveName {
    id: u32,
    name: String,
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let mut plans = power::list();
    // Em alguns PCs o Alto Desempenho vem oculto; ele é criado a partir do modelo quando for usado.
    let copy = power::copy_of(power::HIGH_PERFORMANCE)?;
    if !plans.iter().any(|p| p.guid == power::HIGH_PERFORMANCE) {
        match plans.iter_mut().find(|p| p.guid == copy) {
            // Os perfis guardam o código do modelo; a cópia criada pelo alkaline aparece no lugar dele.
            Some(p) => p.guid = power::HIGH_PERFORMANCE.into(),
            None => plans.push(power::Scheme {
                guid: power::HIGH_PERFORMANCE.into(),
                name: "Alto desempenho".into(),
                active: false,
            }),
        }
    }
    let curves = fans::curves(ctx).into_iter().map(|(id, name)| CurveName { id, name }).collect();
    let lights = rgb::preset_names(ctx);
    with(ctx, |s| Status {
        curves,
        lights,
        profiles: s.profiles.clone(),
        active: s.active.clone(),
        log: s.log.iter().rev().cloned().collect(),
        plans,
    })
}

/// Cria (id 0) ou atualiza um perfil.
pub fn save(ctx: &Arc<Ctx>, mut p: Profile) -> Res<Status> {
    p.name = p.name.trim().chars().take(80).collect();
    p.exe = p.exe.trim().trim_matches('"').replace('/', r"\");
    if p.name.is_empty() {
        return Err(ApiError::invalid("Dê um nome ao perfil."));
    }
    if !p.exe.to_lowercase().ends_with(".exe") {
        return Err(ApiError::invalid("Escolha o arquivo .exe do jogo."));
    }
    p.close.retain(|c| !is_protected(c) && !p.exe.to_lowercase().ends_with(&c.to_lowercase()));
    if let Some(g) = &p.power {
        power::parse_guid(g)?;
    }
    let off = !p.enabled;
    let current = with(ctx, |s| {
        if s.profiles.iter().any(|o| o.id != p.id && o.exe.eq_ignore_ascii_case(&p.exe)) {
            return Err(ApiError::invalid("Já existe um perfil para este jogo."));
        }
        let current = s.active.as_ref().is_some_and(|x| x.profile == p.id);
        match s.profiles.iter_mut().find(|o| o.id == p.id && p.id != 0) {
            Some(o) => *o = p,
            None => {
                p.id = s.profiles.iter().map(|o| o.id).max().unwrap_or(0) + 1;
                s.profiles.push(p);
            }
        }
        Ok(current)
    })??;
    // Desligar o perfil com o jogo aberto devolve tudo na hora.
    if current && off {
        let _turn = TURN.lock();
        finish(ctx);
    }
    status(ctx, ())
}

#[derive(Deserialize)]
pub struct IdArgs {
    id: u64,
}

/// Apagar o perfil em vigor devolve antes o que ele mudou.
pub fn delete(ctx: &Arc<Ctx>, a: IdArgs) -> Res<Status> {
    let current = with(ctx, |s| {
        s.profiles.retain(|p| p.id != a.id);
        s.active.as_ref().is_some_and(|x| x.profile == a.id)
    })?;
    if current {
        let _turn = TURN.lock();
        finish(ctx);
    }
    status(ctx, ())
}

/// Programas abertos que podem ser fechados durante o jogo.
pub fn list_apps(_: &Arc<Ctx>, _: ()) -> Res<Vec<apps::App>> {
    Ok(apps::running())
}

/// Escolhe o executável em uma janela do Windows. `None` = cancelado.
pub fn pick_exe(_: &Arc<Ctx>, _: ()) -> Res<Option<String>> {
    let p = pick(Pick::Open { label: "Programas".into(), pattern: "*.exe".into() })?;
    Ok(p.map(|p| p.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::reg::{Hive, RegValue};

    fn proc(name: &str) -> procs::Proc {
        procs::Proc { pid: 999_999, name: name.into(), ..Default::default() }
    }

    #[test]
    fn reconhece_o_jogo_aberto() {
        let l = [proc("Hades.exe"), proc("chrome.exe")];
        assert!(is_open("hades.exe", &l));
        // Sem acesso ao caminho (anti-cheat), vale o nome.
        assert!(is_open(r"D:\Jogos\Hades\Hades.exe", &l));
        assert!(!is_open("Hades2.exe", &l));
        // Com acesso ao caminho, ele precisa bater.
        let me = procs::list(false).into_iter().find(|p| p.pid == std::process::id()).unwrap();
        assert!(!is_open(&format!(r"Q:\outro\{}", me.name), std::slice::from_ref(&me)));
        assert!(is_open(&process_path(me.pid).unwrap(), &[me]));
    }

    #[test]
    fn ciclo_completo_com_um_programa_de_verdade() {
        let ctx = Ctx::new(Paths::at(temp_dir("perfis")));
        let base = Profile { name: " Jogo ".into(), exe: "x".into(), enabled: true, ..Default::default() };
        assert!(save(&ctx, base.clone()).is_err());
        let ok = Profile {
            exe: "hostname-que-nao-existe.exe".into(),
            close: vec!["explorer.exe".into(), "Discord.exe".into()],
            ..base.clone()
        };
        let s = save(&ctx, ok.clone()).unwrap();
        assert_eq!((s.profiles[0].id, s.profiles[0].name.as_str()), (1, "Jogo"));
        assert_eq!(s.profiles[0].close, ["Discord.exe"]);
        assert!(save(&ctx, ok).is_err(), "o mesmo jogo não pode ter dois perfis");

        tick(&ctx);
        assert!(status(&ctx, ()).unwrap().active.is_none());
        // O próprio teste faz o papel do jogo aberto.
        let me = process_path(std::process::id()).unwrap();
        let p = Profile { id: 1, exe: me, enabled: true, name: "Jogo".into(), rgb: Some(7), ..Default::default() };
        save(&ctx, p).unwrap();
        tick(&ctx);
        let s = status(&ctx, ()).unwrap();
        assert_eq!(s.active.as_ref().unwrap().name, "Jogo");
        assert!(s.log[0].text.starts_with("Jogo aberto: as luzes não mudaram"), "{}", s.log[0].text);
        // Gravado em disco, para sobreviver a uma queda.
        let disk: Store = read_json(&ctx.paths.file(FILE)).unwrap();
        assert!(disk.active.is_some());
        // Uma alteração que uma queda deixou sem anotar também volta.
        let key = r"Software\alkaline-test\perfis";
        let c = Change::registry(Hive::Hkcu, key, "plano", Some(RegValue::Dword(1))).unwrap();
        ctx.rollback.apply(MODULE, "Plano de energia durante Jogo", c).unwrap();
        // Desligar o perfil com o jogo aberto devolve tudo.
        let mut p = s.profiles[0].clone();
        p.enabled = false;
        let s = save(&ctx, p.clone()).unwrap();
        assert!(s.active.is_none() && ctx.rollback.active_count() == 0);
        assert!(s.log[0].text.contains("plano de energia anterior de volta"), "{}", s.log[0].text);
        tick(&ctx);
        assert!(status(&ctx, ()).unwrap().active.is_none(), "desligado não volta sozinho");
        p.enabled = true;
        save(&ctx, p).unwrap();
        tick(&ctx);
        let s = delete(&ctx, IdArgs { id: 1 }).unwrap();
        assert!(s.active.is_none() && s.profiles.is_empty() && s.log[0].text.starts_with("Jogo encerrado"));
    }
}
