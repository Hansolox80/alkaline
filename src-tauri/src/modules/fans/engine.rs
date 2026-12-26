//! Curve engine: one reading per second, giving control back to the automatic mode on any exit.
//!
//! Three protections, from the most common to the rarest:
//!
//! 1. when turning off, closing the app or losing the temperature reading, the fan goes back to automatic;
//!
//! 2. if the app crashes, a guardian process gives back what the sidecar doesn't control (graphics card and firmware);
//!
//! 3. if both are killed, the pending file is handled the next time the app opens.
//!
//! A fan that the driver refuses to give back would stay at the last speed with nobody watching the temperature: it's asked
//! again until it goes back.

use super::curve::{Curve, Follower, CRITICAL_CPU, CRITICAL_GPU};
use super::Config;
use crate::core::gpuctl;
use crate::core::paths::{read_json, write_json, Paths};
use crate::core::providers::adlx::FanState;
use crate::core::providers::vendor;
use crate::core::telemetry::Snapshot;
use crate::core::win::{now_ms, CREATE_NO_WINDOW};
use crate::core::wmi::Wmi;
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const HELD: &str = "fans_held.json";
const TICK: Duration = Duration::from_secs(1);
/// The value is sent again at this interval: the sidecar releases the fan without a renewal, and the driver releases it
/// on sleep.
const RENEW: Duration = Duration::from_secs(8);
/// A brief reading failure doesn't bring control down.
const MISSING: Duration = Duration::from_secs(5);
const STALE_MS: u64 = 6000;
const MAX_FAILS: u32 = 3;
/// First wait before asking again for a fan that didn't go back to automatic. Each refusal doubles it, up to the second.
const AGAIN: Duration = Duration::from_secs(5);
const AGAIN_MOST: Duration = Duration::from_secs(60);

/// State of a curve in use.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurveLive {
    pub temp: Option<f64>,
    /// Temperature in effect, with the hysteresis.
    pub held: Option<f64>,
    pub percent: Option<f64>,
    pub critical: bool,
    pub note: Option<Text>,
}

#[derive(Clone, Debug, Default)]
pub struct FanLive {
    pub target: Option<f64>,
    pub error: Option<Text>,
}

/// Who can ask for one curve in all the fans, the most important first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum By {
    /// The profile of the open game.
    Game,
    /// The PC dedicated to AI.
    Ai,
}

#[derive(Default)]
pub struct Runtime {
    alive: bool,
    asked: BTreeMap<By, u32>,
    /// Fan being identified, at 100%, until this moment.
    pub probe: Option<(String, Instant)>,
    pub fans: HashMap<String, FanLive>,
    pub curves: HashMap<u32, CurveLive>,
}

impl Runtime {
    pub fn ask(&mut self, by: By, curve: Option<u32>) {
        match curve {
            Some(id) => self.asked.insert(by, id),
            None => self.asked.remove(&by),
        };
    }

    /// The curve that all the fans follow, and who asked for it.
    pub fn asked(&self) -> Option<(By, u32)> {
        self.asked.first_key_value().map(|(by, id)| (*by, *id))
    }
}

pub static RUN: Mutex<Option<Runtime>> = Mutex::new(None);
static STOP: AtomicBool = AtomicBool::new(false);

pub fn with<R>(f: impl FnOnce(&mut Runtime) -> R) -> R {
    f(RUN.lock().get_or_insert_with(Default::default))
}

fn wanted(r: &Runtime, on: bool) -> bool {
    !STOP.load(Ordering::Relaxed)
        && (on || r.asked().is_some() || r.probe.as_ref().is_some_and(|p| p.1 > Instant::now()))
}

/// Starts the engine if there is something to control.
pub fn ensure(ctx: &Arc<Ctx>) {
    if !ctx.elevated {
        return;
    }
    let on = super::config(ctx).on;
    let start = with(|r| {
        let go = !r.alive && wanted(r, on);
        r.alive |= go;
        go
    });
    if !start {
        return;
    }
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new().name("fans".into()).spawn(move || run(&ctx));
    if spawned.is_err() {
        with(|r| r.alive = false);
    }
}

pub fn is_running() -> bool {
    with(|r| r.alive)
}

/// Gives all the fans back and waits for the engine to finish.
pub fn stop() {
    STOP.store(true, Ordering::Relaxed);
    let t = Instant::now();
    while is_running() && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn run(ctx: &Arc<Ctx>) {
    /// An internal failure also counts as an exit: the engine can be turned on again.
    struct Alive;
    impl Drop for Alive {
        fn drop(&mut self) {
            if std::thread::panicking() {
                with(|r| r.alive = false);
            }
        }
    }
    let _alive = Alive;
    let _steady = ctx.hub.steady();
    let mut e = Engine::new(ctx.clone());
    loop {
        let cfg = super::config(ctx);
        if with(|r| !wanted(r, cfg.on)) {
            let closing = STOP.load(Ordering::Relaxed);
            e.release_all(closing);
            // Someone may have turned it back on while the fans were being given back, and one of them may have refused.
            let done = with(|r| {
                let done = !wanted(r, super::config(ctx).on) && (closing || e.stuck.is_empty());
                if done {
                    r.alive = false;
                    r.fans.clear();
                    r.curves.clear();
                }
                done
            });
            if done {
                return;
            }
        }
        e.tick(&cfg);
        let next = Instant::now() + TICK;
        while Instant::now() < next && !STOP.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

enum Temp {
    Value(f64),
    /// Laptop GPU at idle: cold by definition.
    Asleep,
    Missing,
}

struct Take {
    last: f64,
    at: Instant,
    fails: u32,
}

/// A fan that didn't go back to automatic.
struct Stuck {
    next: Instant,
    wait: Duration,
    why: Text,
}

struct Engine {
    ctx: Arc<Ctx>,
    held: HashMap<String, Take>,
    stuck: HashMap<String, Stuck>,
    followers: HashMap<u32, Follower>,
    missing: HashMap<u32, Instant>,
    /// Gave up on these after repeated failures; tries again when the configuration changes or the sidecar comes back.
    refused: HashMap<String, Text>,
    seen: Config,
    /// [`Sidecar::starts`](crate::core::providers::sidecar::Sidecar::starts) of the last look.
    sidecar: u32,
    guard: Option<Guard>,
    last: Instant,
}

impl Engine {
    fn new(ctx: Arc<Ctx>) -> Self {
        Self {
            ctx,
            held: HashMap::new(),
            stuck: HashMap::new(),
            followers: HashMap::new(),
            missing: HashMap::new(),
            refused: HashMap::new(),
            seen: Config::default(),
            sidecar: 0,
            guard: None,
            last: Instant::now(),
        }
    }

    fn temp(&self, s: &Snapshot, source: &str) -> Temp {
        let v = match source {
            "cpu" => s.cpu.temp.get(),
            "gpu" => match s.gpu() {
                Some(g) if g.asleep => return Temp::Asleep,
                g => g.and_then(|g| g.temp.get()),
            },
            id => self.ctx.hub.table.lock().value(id),
        };
        v.map_or(Temp::Missing, Temp::Value)
    }

    /// Speed requested by the curve; `None` = give back to automatic.
    fn follow(&mut self, c: &Curve, s: &Snapshot, seconds: f64) -> CurveLive {
        let (mut temps, mut critical, mut missing) = (vec![], false, now_ms().saturating_sub(s.ts) > STALE_MS);
        for src in &c.sources {
            match self.temp(s, src) {
                Temp::Value(v) => {
                    critical |= v >= if src == "gpu" { CRITICAL_GPU } else { CRITICAL_CPU };
                    temps.push(v);
                }
                Temp::Asleep => {}
                Temp::Missing => missing = true,
            }
        }
        let f = self.followers.entry(c.id).or_default();
        if missing {
            let since = *self.missing.entry(c.id).or_insert_with(Instant::now);
            if since.elapsed() < MISSING && f.out.is_some() {
                return CurveLive { held: f.held, percent: f.out, ..Default::default() };
            }
            *f = Follower::default();
            let note = Some(msg::fans_no_reading());
            return CurveLive { note, ..Default::default() };
        }
        self.missing.remove(&c.id);
        // Only an idle GPU: stays at the coldest point of the curve.
        let t = c.mixed(&temps).unwrap_or(c.points[0].0);
        let percent = f.step(c, t, critical, seconds);
        CurveLive {
            temp: (!temps.is_empty()).then_some(t),
            held: f.held,
            percent: Some(percent),
            critical,
            note: temps.is_empty().then(msg::fans_gpu_asleep),
        }
    }

    fn tick(&mut self, cfg: &Config) {
        let (fans, curves) = self.turn(cfg);
        with(|r| (r.fans, r.curves) = (fans, curves));
    }

    /// One look at the temperatures. Returns how each fan and each curve ended up.
    fn turn(&mut self, cfg: &Config) -> (HashMap<String, FanLive>, HashMap<u32, CurveLive>) {
        let sidecar = self.ctx.hub.sidecar.lock().starts();
        if self.seen != *cfg || self.sidecar != sidecar {
            self.refused.clear();
            self.seen = cfg.clone();
            self.sidecar = sidecar;
        }
        let seconds = self.last.elapsed().as_secs_f64().clamp(0.5, 5.0);
        self.last = Instant::now();
        let (asked, probe) = with(|r| (r.asked(), r.probe.clone().filter(|p| p.1 > Instant::now()).map(|p| p.0)));
        let snap = self.ctx.hub.latest();

        // Fan → curve. A game profile or the mode for AI swaps the curve of all of them.
        let mut plan: HashMap<String, u32> =
            if cfg.on || asked.is_some() { cfg.assign.clone().into_iter().collect() } else { HashMap::new() };
        if let Some((_, one)) = asked {
            if plan.is_empty() {
                plan = super::fan_ids(&self.ctx).into_iter().map(|f| (f, one)).collect();
            }
            plan.values_mut().for_each(|c| *c = one);
        }
        let mut curves = HashMap::new();
        for c in cfg.curves.iter().filter(|c| plan.values().any(|v| *v == c.id)) {
            curves.insert(c.id, self.follow(c, &snap, seconds));
        }
        self.followers.retain(|id, _| curves.contains_key(id));

        let mut goal: HashMap<String, f64> =
            plan.iter().filter_map(|(fan, c)| Some((fan.clone(), curves.get(c)?.percent?))).collect();
        if let Some(p) = probe {
            goal.insert(p, 100.0);
        }
        let mut live: HashMap<String, FanLive> = HashMap::new();
        for (fan, pct) in &goal {
            let mut l = FanLive { target: Some(*pct), error: self.refused.get(fan).cloned() };
            if l.error.is_none() {
                l.error = self.drive(fan, *pct).err().map(|e| e.message);
            }
            live.insert(fan.clone(), l);
        }
        let idle: Vec<String> = self.held.keys().filter(|f| !goal.contains_key(*f)).cloned().collect();
        for f in idle.into_iter().chain(self.late(false)) {
            self.release(&f);
        }
        for (fan, s) in &self.stuck {
            let error = Some(msg::fans_stuck(&s.why));
            live.entry(fan.clone()).or_insert(FanLive { target: None, error });
        }
        if self.held.is_empty() {
            self.dismiss_guard();
        }
        (live, curves)
    }

    fn drive(&mut self, fan: &str, percent: f64) -> Res<()> {
        let percent = percent.round();
        if let Some(t) = self.held.get(fan) {
            if t.fails == 0 && (t.last - percent).abs() < 1.0 && t.at.elapsed() < RENEW {
                return Ok(());
            }
        } else {
            self.take(fan)?;
        }
        let r = write(&self.ctx, fan, percent);
        let t = self.held.entry(fan.into()).or_insert(Take { last: percent, at: Instant::now(), fails: 0 });
        (t.last, t.at) = (percent, Instant::now());
        t.fails = if r.is_ok() { 0 } else { t.fails + 1 };
        if r.is_ok() {
            self.stuck.remove(fan);
        }
        if let (Err(e), true) = (&r, t.fails >= MAX_FAILS) {
            self.refused.insert(fan.into(), e.message.clone());
            self.release(fan);
        }
        r
    }

    /// Before the first write, saves what has to be given back.
    fn take(&mut self, fan: &str) -> Res<()> {
        if fan.starts_with("lhm:") {
            return Ok(());
        }
        let original = match gpu_fan(fan) {
            Some((k, _)) => gpuctl::take_fan(k)?,
            None => None,
        };
        let mut l = pending(&self.ctx.paths);
        remember(&mut l, fan, original);
        write_json(&self.ctx.paths.undo.join(HELD), &l)?;
        if self.guard.is_none() {
            self.guard = Guard::start(&self.ctx.paths);
        }
        Ok(())
    }

    fn release(&mut self, fan: &str) {
        self.held.remove(fan);
        if let Some(id) = fan.strip_prefix("lhm:") {
            let _ = self.ctx.hub.sidecar.lock().reset_fan(id);
            return;
        }
        let r = match gpu_fan(fan) {
            Some((k, i)) => {
                let original = pending(&self.ctx.paths).into_iter().find(|p| p.id == fan).and_then(|p| p.original);
                gpuctl::release_fan(k, i, original.as_ref())
            }
            None => self.ctx.hub.vendor.lock().set_boost(fan, 0.0),
        };
        self.gave_back(fan, r);
    }

    /// While it's stuck, the fan also stays in the pending file, for the guardian and for the next time the app opens.
    fn gave_back(&mut self, fan: &str, r: Res<()>) {
        match r {
            Ok(()) => {
                self.stuck.remove(fan);
                let mut l = pending(&self.ctx.paths);
                l.retain(|p| p.id != fan);
                save_pending(&self.ctx.paths, &l);
            }
            Err(e) => {
                let wait = self.stuck.get(fan).map_or(AGAIN, |s| (s.wait * 2).min(AGAIN_MOST));
                self.stuck.insert(fan.into(), Stuck { next: Instant::now() + wait, wait, why: e.message });
            }
        }
    }

    /// The stuck ones whose time to ask again has come; `all` doesn't wait for it. The ones that a curve took again are fine.
    fn late(&self, all: bool) -> Vec<String> {
        let now = Instant::now();
        let ask = |(f, s): &(&String, &Stuck)| (all || s.next <= now) && !self.held.contains_key(*f);
        self.stuck.iter().filter(ask).map(|(f, _)| f.clone()).collect()
    }

    fn release_all(&mut self, closing: bool) {
        let fans: Vec<String> = self.held.keys().cloned().chain(self.late(closing)).collect();
        for f in fans {
            self.release(&f);
        }
        self.followers.clear();
        self.dismiss_guard();
    }

    fn dismiss_guard(&mut self) {
        // With pending fans, the guardian tries again after the app exits.
        if pending(&self.ctx.paths).is_empty() {
            if let Some(g) = self.guard.take() {
                g.dismiss();
            }
        }
    }
}

/// This also covers an internal failure: no fan stays stuck at the last value with nobody watching the temperature.
impl Drop for Engine {
    fn drop(&mut self) {
        self.release_all(true);
    }
}

/// "gpu:10de:2504@1#0" → (card, fan)
fn gpu_fan(id: &str) -> Option<(&str, u32)> {
    let (k, i) = id.strip_prefix("gpu:")?.rsplit_once('#')?;
    Some((k, i.parse().ok()?))
}

fn write(ctx: &Ctx, fan: &str, percent: f64) -> Res<()> {
    if let Some(id) = fan.strip_prefix("lhm:") {
        let mut s = ctx.hub.sidecar.lock();
        if !s.controls().iter().any(|c| c.id == id) {
            return Err(ApiError::unsupported(msg::fans_no_answer()));
        }
        s.set_fan(id, percent)
    } else if let Some((k, i)) = gpu_fan(fan) {
        gpuctl::set_fan(k, i, percent)
    } else {
        ctx.hub.vendor.lock().set_boost(fan, percent)
    }
}

/// Fan out of automatic, with the original state when the driver can't go back by itself.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Pending {
    id: String,
    original: Option<FanState>,
}

/// What is already there comes from before alkaline. If the fan didn't go back since then, what the driver answers now is the
/// speed that alkaline itself left.
fn remember(l: &mut Vec<Pending>, fan: &str, original: Option<FanState>) {
    if l.iter().all(|p| p.id != fan) {
        l.push(Pending { id: fan.into(), original });
    }
}

fn pending(p: &Paths) -> Vec<Pending> {
    read_json(&p.undo.join(HELD)).unwrap_or_default()
}

fn save_pending(p: &Paths, l: &[Pending]) {
    if l.is_empty() {
        let _ = std::fs::remove_file(p.undo.join(HELD));
    } else {
        let _ = write_json(&p.undo.join(HELD), &l);
    }
}

/// Gives back what a previous run left out of automatic.
pub fn recover(paths: &Paths, wmi: &Wmi) {
    let mut l = pending(paths);
    if l.is_empty() {
        return;
    }
    let boost_ok = l.iter().any(|p| gpu_fan(&p.id).is_none()) && vendor::release_boost(wmi).is_ok();
    l.retain(|p| match gpu_fan(&p.id) {
        Some((k, i)) => gpuctl::release_fan(k, i, p.original.as_ref()).is_err(),
        None => !boost_ok,
    });
    save_pending(paths, &l);
}

/// Helper process that only acts if the app crashes with fans under manual control.
struct Guard(Child);

impl Guard {
    fn start(paths: &Paths) -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        Command::new(exe)
            .arg("--fan-guard")
            .arg(&paths.undo)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .ok()
            .map(Self)
    }

    fn dismiss(mut self) {
        if let Some(mut s) = self.0.stdin.take() {
            let _ = s.write_all(b"ok\n");
        }
        for _ in 0..40 {
            if matches!(self.0.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.0.kill();
    }
}

/// Entry point of `alkaline.exe --fan-guard <folder>`: waits for the app to end and checks that everything was given
/// back.
pub fn guard_main(dir: &str) {
    if watch(std::io::stdin().lock()) {
        return;
    }
    let paths = Paths::at(dir.into());
    // The driver may be recovering from the same problem that brought the app down.
    for wait in [0, 2, 5] {
        std::thread::sleep(Duration::from_secs(wait));
        recover(&paths, &Wmi::default());
        if pending(&paths).is_empty() {
            return;
        }
    }
}

/// `true` when the app said that it gave everything back; `false` when it vanished.
fn watch(mut from: impl BufRead) -> bool {
    let mut line = String::new();
    let _ = from.read_line(&mut line);
    line.trim() == "ok"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;
    use crate::core::providers::gpu::GpuLive;
    use crate::core::value::SensorValue;

    fn engine(tag: &str) -> Engine {
        Engine::new(Ctx::new(Paths::at(temp_dir(tag))))
    }

    fn snap(cpu: Option<f64>, gpu: Option<f64>, asleep: bool) -> Snapshot {
        let v = |x: Option<f64>| SensorValue::from_opt(x, SensorValue::Unsupported);
        let mut s = Snapshot { ts: now_ms(), ..Default::default() };
        s.cpu.temp = v(cpu);
        s.gpus = vec![GpuLive { temp: v(gpu), asleep, ..GpuLive::for_test() }];
        s
    }

    fn curve() -> Curve {
        super::super::curve::defaults(false).remove(1)
    }

    #[test]
    fn a_game_comes_before_the_mode_for_ai_and_neither_erases_the_other() {
        let mut r = Runtime::default();
        r.ask(By::Ai, Some(3));
        r.ask(By::Game, Some(1));
        assert_eq!(r.asked(), Some((By::Game, 1)));
        r.ask(By::Game, None);
        assert_eq!(r.asked(), Some((By::Ai, 3)), "the end of the game took the curve of the mode");
        // The mode ends in the middle of a game.
        r.ask(By::Game, Some(1));
        r.ask(By::Ai, None);
        assert_eq!(r.asked(), Some((By::Game, 1)));
        r.ask(By::Game, None);
        assert_eq!(r.asked(), None);
    }

    #[test]
    fn uses_the_highest_temperature_and_ignores_an_idle_gpu() {
        let mut e = engine("fan1");
        let c = curve();
        let l = e.follow(&c, &snap(Some(50.0), Some(65.0), false), 1.0);
        assert_eq!((l.temp, l.percent), (Some(65.0), Some(55.0)));
        let l = e.follow(&Curve { id: 9, ..c.clone() }, &snap(Some(50.0), None, true), 1.0);
        assert_eq!((l.temp, l.percent), (Some(50.0), Some(35.0)));
        // Only the GPU, and it's idle.
        let l = e.follow(&Curve { id: 8, sources: vec!["gpu".into()], ..c }, &snap(None, None, true), 1.0);
        assert_eq!((l.temp, l.percent), (None, Some(25.0)));
    }

    #[test]
    fn without_a_reading_it_goes_back_to_automatic() {
        let mut e = engine("fan2");
        let c = curve();
        // There was never a reading: doesn't take control.
        assert_eq!(e.follow(&c, &snap(None, Some(50.0), false), 1.0).percent, None);
        // A short failure keeps the last value; a long one gives it back.
        e.follow(&c, &snap(Some(50.0), Some(50.0), false), 1.0);
        assert_eq!(e.follow(&c, &snap(None, Some(50.0), false), 1.0).percent, Some(35.0));
        e.missing.insert(c.id, Instant::now() - MISSING);
        let l = e.follow(&c, &snap(None, Some(50.0), false), 1.0);
        assert!(l.percent.is_none() && l.note.is_some());
        // Stalled telemetry also counts as a missing reading.
        let old = Snapshot { ts: now_ms() - 60_000, ..snap(Some(50.0), Some(50.0), false) };
        assert!(e.follow(&Curve { id: 5, ..c }, &old, 1.0).percent.is_none());
    }

    #[test]
    fn a_sidecar_that_came_back_gets_its_fans_again() {
        let mut e = engine("fan4");
        let cfg = Config::default();
        e.tick(&cfg);
        e.refused.insert("lhm:/lpc/0/control/1".into(), msg::fans_no_answer());
        e.tick(&cfg);
        assert_eq!(e.refused.len(), 1, "it isn't asked again every second");
        // It opened again since the last look.
        e.sidecar += 1;
        e.tick(&cfg);
        assert!(e.refused.is_empty());
    }

    #[test]
    fn a_critical_temperature_goes_to_100() {
        let mut e = engine("fan3");
        let mut c = curve();
        c.points = vec![(40.0, 10.0), (99.0, 20.0)];
        let l = e.follow(&c, &snap(Some(60.0), Some(91.0), false), 1.0);
        assert!(l.critical);
        assert_eq!(l.percent, Some(100.0));
    }

    #[test]
    fn a_fan_that_does_not_respond_is_abandoned() {
        let mut e = engine("fan4");
        for _ in 0..MAX_FAILS {
            assert!(e.drive("lhm:/not/there", 50.0).is_err());
        }
        assert!(e.refused.contains_key("lhm:/not/there") && e.held.is_empty());
    }

    #[test]
    fn the_state_from_before_alkaline_is_never_replaced() {
        let before = FanState::for_test(35);
        let mut l = vec![];
        remember(&mut l, "gpu:1002:744c@3#0", Some(before.clone()));
        // Giving it back failed, and the fan is taken again: what the driver answers now is the speed of alkaline itself.
        remember(&mut l, "gpu:1002:744c@3#0", Some(FanState::for_test(80)));
        remember(&mut l, "awcc/32", None);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].original, Some(before));
    }

    #[test]
    fn a_fan_that_did_not_go_back_is_tried_again() {
        const GONE: &str = "gpu:10de:ffff@99#0";
        let mut e = engine("fan6");
        let cfg = Config::default();
        e.held.insert(GONE.into(), Take { last: 60.0, at: Instant::now(), fails: 0 });
        // Turned off, and the driver refuses: this card doesn't exist here.
        let (fans, _) = e.turn(&cfg);
        assert!(e.held.is_empty() && fans[GONE].target.is_none());
        assert!(fans[GONE].error.is_some(), "the screen says that it's stuck");
        let first = e.stuck[GONE].next;
        // Not at every second.
        e.turn(&cfg);
        assert_eq!(e.stuck[GONE].next, first);
        e.stuck.get_mut(GONE).unwrap().next = Instant::now();
        e.turn(&cfg);
        let s = &e.stuck[GONE];
        assert!(s.next > first && s.wait > AGAIN, "each time later");
        // Also with a curve that still wants it, when the driver refuses everything.
        let on = Config { on: true, assign: [(GONE.to_string(), 1)].into(), curves: super::super::curve::defaults(false) };
        e.followers.insert(1, Follower { held: Some(50.0), out: Some(60.0) });
        let second = e.stuck[GONE].next;
        e.stuck.get_mut(GONE).unwrap().next = Instant::now();
        e.turn(&on);
        assert!(e.stuck[GONE].next > second);
        // The driver answered: nothing else to do.
        e.gave_back(GONE, Ok(()));
        assert!(e.stuck.is_empty() && !e.turn(&cfg).0.contains_key(GONE));
    }

    #[test]
    fn pending_fans_and_guardian() {
        let p = Paths::at(temp_dir("fan5"));
        let l = vec![Pending { id: "gpu:10de:2504@1#0".into(), original: None }];
        save_pending(&p, &l);
        assert_eq!(pending(&p).len(), 1);
        assert_eq!(gpu_fan(&l[0].id), Some(("10de:2504@1", 0)));
        assert_eq!(gpu_fan("awcc/32"), None);
        // The card doesn't exist here: the pending entry stays on record.
        recover(&p, &Wmi::default());
        assert_eq!(pending(&p).len(), 1);
        save_pending(&p, &[]);
        assert!(!p.undo.join(HELD).exists());

        assert!(watch(&b"ok\n"[..]));
        assert!(!watch(&b""[..]));
    }
}
