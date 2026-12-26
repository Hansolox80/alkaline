//! Automatic profiles: when a game opens, applies its choices; when it closes, gives everything back. An aggregator
//! module: it uses the overlay, the fan curves and the lighting presets.
//!
//! What is going to change is written down before it takes effect. If the app closes halfway, everything is given back
//! the next time it opens.

use crate::core::bell::Bell;
use crate::core::dialogs::{pick, Pick};
use crate::core::gpuctl::{self, Preset};
use crate::core::paths::{read_json, write_json};
use crate::core::rollback::Change;
use crate::core::sys::power;
use crate::core::sys::protected::is_protected;
use crate::core::win::{now_ms, process_path};
use crate::core::{apps, procs, ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use crate::modules::{fans, overlay, rgb};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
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
    /// Full path, or just the name of the executable.
    pub exe: String,
    pub enabled: bool,
    /// Power plan during the game; missing = leave it alone.
    pub power: Option<String>,
    /// Graphics card limit during the game; missing = leave it alone.
    pub gpu: Option<Preset>,
    /// Curve applied to every controllable fan; missing = leave them alone.
    pub fan_curve: Option<u32>,
    /// Lighting preset during the game; missing = leave it alone.
    pub rgb: Option<u64>,
    /// Executables closed when the game opens.
    pub close: Vec<String>,
    /// Reopens the closed programs when the game ends.
    pub reopen: bool,
    pub overlay: bool,
}

/// The profile in effect and what has to be given back.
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
    /// Applied since alkaline opened. The one that comes from the file isn't: exiting gave the settings back.
    #[serde(skip)]
    live: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Event {
    ts: u64,
    profile: String,
    text: Text,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    profiles: Vec<Profile>,
    active: Option<Active>,
    log: Vec<Event>,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);
/// Applying and giving back take a few seconds and never cross: the watcher and the screen take the same turn.
static TURN: Mutex<()> = Mutex::new(());
/// Rings when a profile changes, and closes with the app.
static BELL: Bell = Bell::new();

impl Store {
    /// How long until the next look at the open programs. `None` = there is nothing to look for, until a profile changes.
    fn pause(&self) -> Option<Duration> {
        (self.active.is_some() || self.profiles.iter().any(|p| p.enabled)).then_some(STEP)
    }
}

/// Reads and changes the data. Only writes to disk when something changed.
fn with<R>(ctx: &Ctx, f: impl FnOnce(&mut Store) -> R) -> Res<R> {
    let path = ctx.paths.file(FILE);
    let mut g = STORE.lock();
    let s = g.get_or_insert_with(|| read_json(&path).unwrap_or_default());
    let before = serde_json::to_vec(s).unwrap_or_default();
    let r = f(s);
    if serde_json::to_vec(s).unwrap_or_default() != before {
        BELL.ring();
        write_json(&path, s).map_err(|e| ApiError::from(e).context(msg::profiles_not_saved()))?;
    }
    Ok(r)
}

fn note(s: &mut Store, profile: &str, text: Text) {
    s.log.push(Event { ts: now_ms(), profile: profile.into(), text });
    let extra = s.log.len().saturating_sub(LOG);
    s.log.drain(..extra);
}

pub fn start(ctx: &Arc<Ctx>) {
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new().name("profiles".into()).spawn(move || loop {
        tick(&ctx);
        let pause = STORE.lock().as_ref().map_or(Some(STEP), Store::pause);
        if !BELL.wait(pause) {
            return;
        }
    });
}

/// When the app exits, the power plan and the graphics card limit go back right away. If alkaline opens again with the game
/// still running, they are applied again; if not, that is when the closed programs come back.
pub fn stop(ctx: &Ctx) {
    BELL.close();
    // Windows gives only a few seconds to shut down.
    let _turn = TURN.try_lock_for(Duration::from_secs(3));
    ctx.rollback.revert_all(Some(MODULE));
}

fn tick(ctx: &Arc<Ctx>) {
    let _turn = TURN.lock();
    if BELL.closed() {
        return;
    }
    let (active, profiles) = {
        let mut g = STORE.lock();
        let s = g.get_or_insert_with(|| read_json(&ctx.paths.file(FILE)).unwrap_or_default());
        if s.pause().is_none() {
            return;
        }
        (s.active.clone(), s.profiles.clone())
    };
    let procs = procs::list(false);
    match active {
        Some(a) if !is_open(&a.exe, &procs) => finish(ctx),
        Some(a) if a.live => {}
        Some(a) => match profiles.iter().find(|p| p.id == a.profile && p.enabled) {
            Some(p) => begin(ctx, p, Some(a)),
            None => finish(ctx),
        },
        None => {
            if let Some(p) = profiles.iter().find(|p| p.enabled && is_open(&p.exe, &procs)) {
                begin(ctx, p, None);
            }
        }
    }
}

/// The full path is only checked in processes with the same name.
fn is_open(exe: &str, procs: &[procs::Proc]) -> bool {
    let name = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    procs.iter().filter(|p| p.name.eq_ignore_ascii_case(name)).any(|p| {
        // Games with anti-cheat don't let the path be read; the name is enough.
        name == exe || process_path(p.pid).is_none_or(|x| x.eq_ignore_ascii_case(exe))
    })
}

/// Applies the choices of a profile. `before` is the same game, left open when alkaline exited: the programs were already
/// closed, and the lighting module remembers the lights by itself.
fn begin(ctx: &Arc<Ctx>, p: &Profile, before: Option<Active>) {
    let again = before.is_some();
    let mut done: Vec<Text> = vec![];
    let mut a = before.unwrap_or_else(|| Active {
        profile: p.id,
        name: p.name.clone(),
        exe: p.exe.clone(),
        since: now_ms(),
        reopen: p.reopen,
        ..Default::default()
    });
    a.live = true;
    // Writes before touching anything.
    let _ = with(ctx, |s| s.active = Some(a.clone()));
    if let Some(plan) = &p.power {
        let title = msg::profile_plan_title(&p.name);
        let r = power::plan_of(plan)
            .and_then(|g| Change::power_scheme(&g))
            .and_then(|c| ctx.rollback.apply(MODULE, &title, c));
        match r {
            Ok(_) => {
                let name = power::list().into_iter().find(|s| s.active).map(|s| s.name).unwrap_or_default();
                done.push(msg::profile_plan(name));
            }
            Err(e) => done.push(msg::profile_plan_failed(e)),
        }
    }
    if let Some(level) = p.gpu {
        match limit_gpus(ctx, &p.name, level) {
            Ok(true) => done.push(msg::profile_gpu()),
            Ok(false) => {}
            Err(e) => done.push(msg::profile_gpu_failed(e)),
        }
    }
    if let Some(curve) = p.fan_curve {
        let follow = if again { fans::follow_soon } else { fans::follow };
        match follow(ctx, fans::By::Game, Some(curve)) {
            Ok(()) => {
                a.fans = true;
                done.push(msg::profile_fans());
            }
            Err(e) => done.push(msg::profile_fans_failed(e)),
        }
    }
    if let Some(id) = p.rgb.filter(|_| !again) {
        // The lighting module writes to disk what was in effect before.
        done.push(match rgb::hold(ctx, id) {
            Ok((name, 0)) => msg::profile_lights_waiting(name),
            Ok((name, _)) => msg::profile_lights(name),
            Err(e) => msg::profile_lights_failed(e),
        });
    }
    if p.overlay && !overlay::is_on() {
        overlay::turn_on(ctx);
        a.overlay = true;
        done.push(msg::profile_overlay());
    }
    if !again && !p.close.is_empty() {
        let c = apps::close(&p.close);
        if !c.closed.is_empty() {
            done.push(msg::profile_closed(list(&c.closed)));
        }
        if !c.kept.is_empty() {
            done.push(msg::profile_kept(list(&c.kept)));
        }
        a.closed = c.closed;
    }
    let _ = with(ctx, |s| {
        s.active = Some(a);
        match (again, done.is_empty()) {
            (true, true) => {}
            (true, false) => note(s, &p.name, msg::profile_again(Text::join(&done, "; "))),
            (false, true) => note(s, &p.name, msg::profile_opened(msg::profile_nothing())),
            (false, false) => note(s, &p.name, msg::profile_opened(Text::join(&done, "; "))),
        }
    });
}

/// Returns whether something changed.
fn limit_gpus(ctx: &Ctx, name: &str, level: Preset) -> Res<bool> {
    ctx.require_admin(msg::profile_gpu_admin())?;
    let title = msg::profile_gpu_title(name);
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

/// Gives back everything that the profile changed.
fn finish(ctx: &Arc<Ctx>) {
    let Some(a) = with(ctx, |s| s.active.clone()).ok().flatten() else { return };
    let mut done = vec![];
    // Through the history, and not through a list of its own: this also covers what was left halfway by a crash.
    for e in ctx.rollback.active_of(MODULE) {
        let gpu = matches!(e.change, Change::GpuLimit { .. });
        let text = match ctx.rollback.revert(e.id) {
            Ok(()) if gpu => msg::profile_gpu_back(),
            Ok(()) => msg::profile_plan_back(),
            Err(e) if gpu => msg::profile_gpu_stuck(e),
            Err(e) => msg::profile_plan_stuck(e),
        };
        if !done.contains(&text) {
            done.push(text);
        }
    }
    if a.fans {
        let _ = fans::follow(ctx, fans::By::Game, None);
        done.push(msg::profile_fans_back());
    }
    match rgb::unhold(ctx) {
        Ok(true) => done.push(msg::profile_lights_back()),
        Ok(false) => {}
        Err(e) => done.push(msg::profile_lights_stuck(e)),
    }
    if a.overlay {
        overlay::turn_off();
        done.push(msg::profile_overlay_off());
    }
    if a.reopen && !a.closed.is_empty() {
        let failed = apps::reopen(&a.closed);
        done.push(if failed.is_empty() {
            msg::profile_reopened(list(&a.closed))
        } else {
            msg::profile_not_reopened(failed.join(", "))
        });
    }
    let _ = with(ctx, |s| {
        s.active = None;
        let text = if done.is_empty() { msg::profile_nothing_back() } else { Text::join(&done, "; ") };
        note(s, &a.name, msg::profile_ended(text));
    });
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    profiles: Vec<Profile>,
    active: Option<Active>,
    /// From newest to oldest.
    log: Vec<Event>,
    plans: Vec<power::Scheme>,
    curves: Vec<CurveName>,
    lights: Vec<rgb::PresetName>,
}

#[derive(Serialize)]
pub struct CurveName {
    id: u32,
    name: Text,
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let mut plans = power::list();
    // On some PCs High performance comes hidden; it's created from the template when it's used.
    let copy = power::copy_of(power::HIGH_PERFORMANCE)?;
    if !plans.iter().any(|p| p.guid == power::HIGH_PERFORMANCE) {
        match plans.iter_mut().find(|p| p.guid == copy) {
            // The profiles keep the code of the template; the copy created by alkaline appears in its place.
            Some(p) => p.guid = power::HIGH_PERFORMANCE.into(),
            None => plans.push(power::Scheme {
                guid: power::HIGH_PERFORMANCE.into(),
                name: msg::plan_high().to_string(),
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

/// Creates (id 0) or updates a profile.
pub fn save(ctx: &Arc<Ctx>, mut p: Profile) -> Res<Status> {
    p.name = p.name.trim().chars().take(80).collect();
    p.exe = p.exe.trim().trim_matches('"').replace('/', r"\");
    if p.name.is_empty() {
        return Err(ApiError::invalid(msg::profile_no_name()));
    }
    if !p.exe.to_lowercase().ends_with(".exe") {
        return Err(ApiError::invalid(msg::profile_no_exe()));
    }
    p.close.retain(|c| !is_protected(c) && !p.exe.to_lowercase().ends_with(&c.to_lowercase()));
    if let Some(g) = &p.power {
        power::parse_guid(g)?;
    }
    let off = !p.enabled;
    let current = with(ctx, |s| {
        if s.profiles.iter().any(|o| o.id != p.id && o.exe.eq_ignore_ascii_case(&p.exe)) {
            return Err(ApiError::invalid(msg::profile_repeated()));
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
    // Turning the profile off with the game open gives everything back right away.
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

/// Deleting the profile in effect first gives back what it changed.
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

/// Open programs that can be closed during the game.
pub fn list_apps(_: &Arc<Ctx>, _: ()) -> Res<Vec<apps::App>> {
    Ok(apps::running())
}

/// Chooses the executable in a Windows dialog. `None` = canceled.
pub fn pick_exe(_: &Arc<Ctx>, _: ()) -> Res<Option<String>> {
    let p = pick(Pick::Open { label: msg::dialog_programs(), pattern: "*.exe".into() })?;
    Ok(p.map(|p| p.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{temp_dir, Paths};
    use crate::core::reg::{Hive, RegValue};

    /// The history of the profiles is one for the whole program.
    static ALONE: Mutex<()> = Mutex::new(());

    fn proc(name: &str) -> procs::Proc {
        procs::Proc { pid: 999_999, name: name.into(), ..Default::default() }
    }

    #[test]
    fn recognizes_the_open_game() {
        let l = [proc("Hades.exe"), proc("chrome.exe")];
        assert!(is_open("hades.exe", &l));
        // Without access to the path (anti-cheat), the name counts.
        assert!(is_open(r"D:\Games\Hades\Hades.exe", &l));
        assert!(!is_open("Hades2.exe", &l));
        // With access to the path, it has to match.
        let me = procs::list(false).into_iter().find(|p| p.pid == std::process::id()).unwrap();
        assert!(!is_open(&format!(r"Q:\other\{}", me.name), std::slice::from_ref(&me)));
        assert!(is_open(&process_path(me.pid).unwrap(), &[me]));
    }

    #[test]
    fn opening_alkaline_in_the_middle_of_the_game_applies_the_profile_again() {
        let _alone = ALONE.lock();
        let ctx = Ctx::new(Paths::at(temp_dir("profiles2")));
        // The test itself plays the role of the open game. The plan doesn't exist, so Windows doesn't change, and the
        // attempt shows in the history.
        let exe = process_path(std::process::id()).unwrap();
        let mut p =
            Profile { id: 1, name: "Game".into(), exe: exe.clone(), enabled: true, reopen: true, ..Default::default() };
        p.power = Some("a plan that does not exist".into());
        p.close = vec!["alkaline-test-that-does-not-exist.exe".into()];
        let a = Active { profile: 1, name: "Game".into(), exe, since: 1234, reopen: true, ..Default::default() };
        let left = |p: &Profile, a: &Active| {
            let s = Store { profiles: vec![p.clone()], active: Some(a.clone()), log: vec![] };
            write_json(&ctx.paths.file(FILE), &s).unwrap();
            *STORE.lock() = None;
        };
        let kept = Active { closed: vec![r"C:\x\Discord.exe".into()], ..a.clone() };
        left(&p, &kept);
        tick(&ctx);
        let s = status(&ctx, ()).unwrap();
        let now = s.active.unwrap();
        assert_eq!((now.since, &now.closed), (1234, &kept.closed), "the game is the same one");
        assert_eq!(s.log.len(), 1);
        let text = s.log[0].text.to_string();
        assert!(text.starts_with("alkaline opened again during the game: the power plan"), "{text}");
        // Only once.
        tick(&ctx);
        assert_eq!(status(&ctx, ()).unwrap().log.len(), 1);
        // A profile that isn't there anymore gives everything back.
        left(&Profile { enabled: false, ..p }, &a);
        tick(&ctx);
        assert!(status(&ctx, ()).unwrap().active.is_none());
        *STORE.lock() = None;
    }

    #[test]
    fn with_no_game_to_wait_for_it_sleeps_until_a_profile_changes() {
        let _alone = ALONE.lock();
        *STORE.lock() = None;
        let ctx = Ctx::new(Paths::at(temp_dir("profiles3")));
        let pause = || STORE.lock().as_ref().unwrap().pause();
        let p = Profile { name: "Game".into(), exe: "a-game-that-does-not-exist.exe".into(), ..Default::default() };
        save(&ctx, p.clone()).unwrap();
        assert_eq!(pause(), None);
        // What it is listening to is what the change rings.
        BELL.wait(Some(Duration::ZERO));
        save(&ctx, Profile { id: 1, enabled: true, ..p }).unwrap();
        let t = std::time::Instant::now();
        assert!(BELL.wait(Some(Duration::from_secs(60))) && t.elapsed() < Duration::from_secs(30));
        assert_eq!(pause(), Some(STEP));
        *STORE.lock() = None;
    }

    #[test]
    fn full_cycle_with_a_real_program() {
        let _alone = ALONE.lock();
        *STORE.lock() = None;
        let ctx = Ctx::new(Paths::at(temp_dir("profiles")));
        let base = Profile { name: " Game ".into(), exe: "x".into(), enabled: true, ..Default::default() };
        assert!(save(&ctx, base.clone()).is_err());
        let ok = Profile {
            exe: "hostname-that-does-not-exist.exe".into(),
            close: vec!["explorer.exe".into(), "Discord.exe".into()],
            ..base.clone()
        };
        let s = save(&ctx, ok.clone()).unwrap();
        assert_eq!((s.profiles[0].id, s.profiles[0].name.as_str()), (1, "Game"));
        assert_eq!(s.profiles[0].close, ["Discord.exe"]);
        assert!(save(&ctx, ok).is_err(), "the same game can't have two profiles");

        tick(&ctx);
        assert!(status(&ctx, ()).unwrap().active.is_none());
        // The test itself plays the role of the open game.
        let me = process_path(std::process::id()).unwrap();
        let p = Profile { id: 1, exe: me, enabled: true, name: "Game".into(), rgb: Some(7), ..Default::default() };
        save(&ctx, p).unwrap();
        tick(&ctx);
        let s = status(&ctx, ()).unwrap();
        assert_eq!(s.active.as_ref().unwrap().name, "Game");
        let last = s.log[0].text.to_string();
        assert!(last.starts_with("Game opened: the lights didn't change"), "{last}");
        // Written to disk, to survive a crash.
        let disk: Store = read_json(&ctx.paths.file(FILE)).unwrap();
        assert!(disk.active.is_some());
        // A change that a crash left unrecorded also goes back.
        let key = r"Software\alkaline-test\profiles";
        let c = Change::registry(Hive::Hkcu, key, "plan", Some(RegValue::Dword(1))).unwrap();
        ctx.rollback.apply(MODULE, Text::plain("Power plan during Game"), c).unwrap();
        // Turning the profile off with the game open gives everything back.
        let mut p = s.profiles[0].clone();
        p.enabled = false;
        let s = save(&ctx, p.clone()).unwrap();
        assert!(s.active.is_none() && ctx.rollback.active_count(None) == 0);
        let last = s.log[0].text.to_string();
        assert!(last.contains("previous power plan restored"), "{last}");
        tick(&ctx);
        assert!(status(&ctx, ()).unwrap().active.is_none(), "once off, it doesn't come back by itself");
        p.enabled = true;
        save(&ctx, p).unwrap();
        tick(&ctx);
        let s = delete(&ctx, IdArgs { id: 1 }).unwrap();
        assert!(s.active.is_none() && s.profiles.is_empty());
        assert!(s.log[0].text.to_string().starts_with("Game closed"));
    }
}
