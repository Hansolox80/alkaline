//! Keeps the connections and draws the effects. A single thread, which sleeps when there is no animation.

use super::chroma::{self, Chroma};
use super::color::Rgb;
use super::effect::{ease, Effect, Inputs, Look};
use super::icue::Icue;
use super::openrgb::OpenRgb;
use super::{log, Ability, Choice, Link, Part, Source};
use crate::core::audio::{loudness, Meter};
use crate::core::ip::is_listening;
use crate::core::telemetry::Steady;
use crate::core::win::processes;
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use parking_lot::{Condvar, Mutex};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const PROBE: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(30);
const KEEP_ALIVE: Duration = Duration::from_secs(1);

/// What the person chose, read by the engine at each change.
#[derive(Clone, Default)]
pub struct Plan {
    pub port: u16,
    /// Uses the effect stored in the component when it exists.
    pub hardware: bool,
    pub looks: BTreeMap<String, Choice>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkState {
    /// The program isn't open or its server is off.
    #[default]
    Absent,
    Connected,
    Failed,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct LinkInfo {
    pub state: LinkState,
    pub version: Option<Text>,
    pub error: Option<Text>,
}

/// State published for the interface.
#[derive(Clone, Default)]
pub struct Shared {
    /// The first search for the programs has finished.
    pub probed: bool,
    pub links: HashMap<Source, LinkInfo>,
    pub parts: Vec<Part>,
    /// Average color last sent to each component.
    pub now: HashMap<String, Rgb>,
    pub errors: HashMap<String, Text>,
    /// Frames sent in the last second.
    pub fps: u32,
}

enum Job {
    Resize { key: String, zone: usize, leds: u32 },
    Refresh,
}

struct Control {
    stop: bool,
    changed: bool,
    plan: Plan,
    jobs: Vec<(Job, Sender<Res<()>>)>,
}

static CONTROL: Mutex<Control> = Mutex::new(Control {
    stop: false,
    changed: false,
    plan: Plan { port: 0, hardware: false, looks: BTreeMap::new() },
    jobs: Vec::new(),
});
static WAKE: Condvar = Condvar::new();
static THREAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);
static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

pub fn shared() -> Shared {
    SHARED.lock().clone().unwrap_or_default()
}

fn publish(f: impl FnOnce(&mut Shared)) {
    f(SHARED.lock().get_or_insert_with(Shared::default));
}

fn is_running() -> bool {
    THREAD.lock().as_ref().is_some_and(|t| !t.is_finished())
}

pub fn start(ctx: &Arc<Ctx>, plan: Plan) -> Res<()> {
    let mut t = THREAD.lock();
    {
        let mut c = CONTROL.lock();
        c.plan = plan;
        c.changed = true;
        if t.as_ref().is_some_and(|t| !t.is_finished()) && !c.stop {
            WAKE.notify_all();
            return Ok(());
        }
        c.stop = false;
    }
    let ctx = ctx.clone();
    *t = Some(std::thread::Builder::new().name("rgb".into()).spawn(move || run(&ctx))?);
    Ok(())
}

/// Waits for the first search, so that the screen already shows what was found.
pub fn settle() {
    let t = Instant::now();
    while is_running() && !shared().probed && t.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// Hands the new choice to the engine. With the engine off, does nothing.
pub fn update(plan: Plan) {
    let mut c = CONTROL.lock();
    c.plan = plan;
    c.changed = true;
    WAKE.notify_all();
}

/// Returns each component to its original state, closes the connections and waits until it's done.
pub fn stop() {
    // The lock is held until the end so that turning on again waits for everything to be given back.
    let mut g = THREAD.lock();
    let Some(t) = g.take() else { return };
    CONTROL.lock().stop = true;
    WAKE.notify_all();
    let _ = t.join();
    *SHARED.lock() = None;
}

fn ask(job: Job) -> Res<()> {
    if !is_running() {
        return Err(ApiError::new(msg::rgb_off()));
    }
    let (tx, rx) = channel();
    CONTROL.lock().jobs.push((job, tx));
    WAKE.notify_all();
    rx.recv_timeout(Duration::from_secs(12)).map_err(|_| ApiError::new(msg::rgb_silent()))?
}

pub fn resize(key: String, zone: usize, leds: u32) -> Res<()> {
    ask(Job::Resize { key, zone, leds })
}

/// Looks for the programs and components again, now.
pub fn refresh() -> Res<()> {
    ask(Job::Refresh)
}

/// A component under control and the last thing it received.
#[derive(Default)]
struct Held {
    colors: Vec<Rgb>,
    native: Option<Look>,
    at: Option<Instant>,
    failed: Option<Instant>,
}

struct Engine {
    ctx: Arc<Ctx>,
    openrgb: Option<OpenRgb>,
    icue: Option<Icue>,
    chroma: Option<Chroma>,
    held: HashMap<String, Held>,
    /// When to try a program that failed again.
    again: HashMap<Source, Instant>,
    plan: Plan,
    started: Instant,
    meter: Option<Meter>,
    steady: Option<Steady>,
    inputs: Inputs,
    eased: Instant,
    sent: u32,
    counted: Instant,
    buffer: Vec<Rgb>,
}

fn run(ctx: &Arc<Ctx>) {
    let mut e = Engine {
        ctx: ctx.clone(),
        openrgb: None,
        icue: None,
        chroma: None,
        held: HashMap::new(),
        again: HashMap::new(),
        plan: Plan::default(),
        started: Instant::now(),
        meter: None,
        steady: None,
        inputs: Inputs::default(),
        eased: Instant::now(),
        sent: 0,
        counted: Instant::now(),
        buffer: vec![],
    };
    let mut probe = Instant::now();
    let mut alive = Instant::now();
    loop {
        let jobs = {
            let mut c = CONTROL.lock();
            if c.stop {
                break;
            }
            if std::mem::take(&mut c.changed) {
                let port = e.plan.port;
                e.plan = c.plan.clone();
                if port != e.plan.port && port != 0 {
                    e.drop_link(Source::Openrgb, None);
                    e.again.clear();
                    probe = Instant::now();
                }
                // A new choice deserves another try on the component that refused the previous one.
                e.held.values_mut().for_each(|h| h.failed = None);
            }
            std::mem::take(&mut c.jobs)
        };
        for (job, reply) in jobs {
            let _ = reply.send(e.job(job));
        }
        if Instant::now() >= probe {
            e.connect();
            publish(|s| s.probed = true);
            probe = Instant::now() + PROBE;
        }
        if alive.elapsed() >= KEEP_ALIVE {
            alive = Instant::now();
            e.keep_alive();
        }
        let next = e.step();
        let until = [Some(probe), e.linked().then_some(alive + KEEP_ALIVE), next].into_iter().flatten().min();
        let mut c = CONTROL.lock();
        if !c.stop && !c.changed && c.jobs.is_empty() {
            WAKE.wait_until(&mut c, until.unwrap_or(probe));
        }
    }
    e.close();
    let left = std::mem::take(&mut CONTROL.lock().jobs);
    for (_, reply) in left {
        let _ = reply.send(Err(ApiError::new(msg::rgb_turned_off())));
    }
    publish(|s| *s = Shared::default());
}

impl Engine {
    fn linked(&self) -> bool {
        self.openrgb.is_some() || self.icue.is_some() || self.chroma.is_some()
    }

    fn links(&mut self) -> Vec<&mut dyn Link> {
        let mut v: Vec<&mut dyn Link> = vec![];
        if let Some(l) = &mut self.openrgb {
            v.push(l);
        }
        if let Some(l) = &mut self.icue {
            v.push(l);
        }
        if let Some(l) = &mut self.chroma {
            v.push(l);
        }
        v
    }

    fn link(&mut self, s: Source) -> Option<&mut dyn Link> {
        self.links().into_iter().find(|l| l.source() == s)
    }

    fn connect(&mut self) {
        for source in [Source::Openrgb, Source::Icue, Source::Chroma] {
            let linked = match source {
                Source::Openrgb => self.openrgb.is_some(),
                Source::Icue => self.icue.is_some(),
                Source::Chroma => self.chroma.is_some(),
            };
            if linked || self.again.get(&source).is_some_and(|t| Instant::now() < *t) {
                continue;
            }
            let there = match source {
                Source::Openrgb => is_listening(self.plan.port),
                Source::Icue => processes().iter().any(|p| p.name.eq_ignore_ascii_case("iCUE.exe")),
                Source::Chroma => chroma::is_up(),
            };
            if !there {
                publish(|s| drop(s.links.insert(source, LinkInfo::default())));
                continue;
            }
            let r = match source {
                Source::Openrgb => OpenRgb::open(self.plan.port, self.ctx.paths.file("rgb_original.json"))
                    .map(|l| (msg::rgb_protocol(l.version()), self.openrgb = Some(l)).0),
                Source::Icue => Icue::open().map(|(l, v)| (Text::Plain(v), self.icue = Some(l)).0),
                Source::Chroma => Chroma::open().map(|(l, v)| (Text::Plain(v), self.chroma = Some(l)).0),
            };
            if r.is_err() {
                // One attempt can take seconds: insisting would freeze the animation of the others.
                self.again.insert(source, Instant::now() + RETRY);
            }
            self.report(source, r);
        }
    }

    fn report(&mut self, source: Source, r: Res<Text>) {
        let info = match r {
            Ok(v) => LinkInfo { state: LinkState::Connected, version: Some(v), error: None },
            Err(e) => {
                log::add(source, e.message.clone());
                LinkInfo { state: LinkState::Failed, version: None, error: Some(e.message) }
            }
        };
        publish(|s| drop(s.links.insert(source, info)));
        self.list();
    }

    fn list(&mut self) {
        let parts: Vec<Part> = self.links().iter().flat_map(|l| l.parts().iter().cloned()).collect();
        publish(|s| {
            s.now.retain(|k, _| parts.iter().any(|p| p.key == *k));
            s.errors.retain(|k, _| parts.iter().any(|p| p.key == *k));
            s.parts = parts;
        });
    }

    /// Drops a connection. With an error, it shows on the screen until the next attempt.
    fn drop_link(&mut self, source: Source, error: Option<ApiError>) {
        let prefix = format!("{}:", source.id());
        self.held.retain(|k, _| !k.starts_with(&prefix));
        match source {
            Source::Openrgb => self.openrgb = None,
            Source::Icue => self.icue = None,
            Source::Chroma => self.chroma = None,
        }
        self.report(source, Err(error.unwrap_or_else(|| ApiError::new(msg::rgb_disconnected()))));
    }

    fn keep_alive(&mut self) {
        let mut lost = vec![];
        let mut changed = vec![];
        for l in self.links() {
            match l.idle() {
                Ok(true) => changed.push(l.source()),
                Ok(false) => {}
                Err(e) => lost.push((l.source(), e)),
            }
        }
        for s in changed {
            let prefix = format!("{}:", s.id());
            self.held.retain(|k, _| !k.starts_with(&prefix));
            self.list();
        }
        for (s, e) in lost {
            self.drop_link(s, Some(e));
        }
        if self.counted.elapsed() >= Duration::from_secs(1) {
            let fps = (self.sent as f64 / self.counted.elapsed().as_secs_f64()).round() as u32;
            self.sent = 0;
            self.counted = Instant::now();
            publish(|s| s.fps = fps);
        }
    }

    fn job(&mut self, job: Job) -> Res<()> {
        match job {
            Job::Resize { key, zone, leds } => {
                let l = self.openrgb.as_mut().ok_or_else(|| ApiError::new(msg::openrgb_not_connected()))?;
                let i = l.parts().iter().position(|p| p.key == key);
                l.resize(i.ok_or_else(|| ApiError::invalid(msg::rgb_part_gone()))?, zone, leds)?;
                self.held.retain(|k, _| !k.starts_with("openrgb:"));
                self.list();
                Ok(())
            }
            Job::Refresh => {
                // Reopens only what isn't in use: the current connections are still valid.
                self.again.clear();
                self.connect();
                self.keep_alive();
                Ok(())
            }
        }
    }

    /// Reads the sensors used by some effect, with a smooth transition between readings.
    fn read(&mut self) {
        let uses = |e: &[Effect]| {
            let all = self.plan.looks.values().flat_map(|c| c.zones.values().chain(std::iter::once(&c.look)));
            all.into_iter().any(|l| e.contains(&l.effect))
        };
        let sensors = uses(&[Effect::CpuTemp, Effect::GpuTemp, Effect::CpuLoad]);
        let audio = uses(&[Effect::Audio]);
        self.inputs.time = self.started.elapsed().as_secs_f64();
        if sensors {
            if self.steady.is_none() {
                self.steady = Some(self.ctx.hub.steady());
            }
            let s = self.ctx.hub.latest();
            // Reaches 90% of the new value in about 1.5 s.
            let k = 1.0 - (-self.eased.elapsed().as_secs_f32() / 0.65).exp();
            let i = &mut self.inputs;
            i.cpu_temp = ease(i.cpu_temp, s.cpu.temp.get().map(|v| v as f32), k);
            i.gpu_temp = ease(i.gpu_temp, s.gpu().and_then(|g| g.temp.get()).map(|v| v as f32), k);
            i.cpu_load = ease(i.cpu_load, s.cpu.load.get().map(|v| v as f32), k);
        } else {
            self.steady = None;
        }
        if audio {
            let peak = self.meter.get_or_insert_with(Meter::open).peak().map(loudness);
            // Rises right away and falls in about a quarter of a second.
            let fall = 1.0 - (-self.eased.elapsed().as_secs_f32() / 0.12).exp();
            self.inputs.audio = match (self.inputs.audio, peak) {
                (Some(a), Some(b)) if b < a => ease(Some(a), Some(b), fall),
                _ => peak,
            };
        } else {
            self.meter = None;
        }
        self.eased = Instant::now();
    }

    /// Sends what changed and returns when to draw again.
    fn step(&mut self) -> Option<Instant> {
        self.read();
        let plan = self.plan.clone();
        let mut buffer = std::mem::take(&mut self.buffer);
        let mut next: Option<Instant> = None;
        let mut lost = vec![];
        for source in [Source::Openrgb, Source::Icue, Source::Chroma] {
            let inputs = self.inputs;
            let mut held = std::mem::take(&mut self.held);
            let mut sent = 0;
            if let Some(link) = self.link(source) {
                let r = draw(link, &plan, &inputs, &mut held, &mut buffer, &mut sent);
                match r {
                    Ok(t) => next = [next, t].into_iter().flatten().min(),
                    Err(e) => lost.push((source, e)),
                }
            }
            self.held = held;
            self.sent += sent;
        }
        self.buffer = buffer;
        for (s, e) in lost {
            self.drop_link(s, Some(e));
        }
        next
    }

    fn close(&mut self) {
        for l in self.links() {
            l.close();
            log::add(l.source(), msg::rgb_log_released());
        }
    }
}

/// Calculates the colors of a component, with the own choice of each zone.
fn compose(p: &Part, c: &Choice, now: &Inputs, out: &mut Vec<Rgb>) {
    out.clear();
    if c.zones.is_empty() {
        return c.look.frame(now, &p.pos, out);
    }
    for (i, z) in p.zones.iter().enumerate() {
        let look = c.zones.get(&i).unwrap_or(&c.look);
        look.frame(now, &p.pos[z.start..z.start + z.count], out);
    }
    out.resize(p.pos.len(), Rgb::BLACK);
}

/// Goes through the components of a program. An error here drops the connection; refusals of a component stay with it.
fn draw(
    link: &mut dyn Link,
    plan: &Plan,
    now: &Inputs,
    held: &mut HashMap<String, Held>,
    buffer: &mut Vec<Rgb>,
    sent: &mut u32,
) -> Res<Option<Instant>> {
    let mut next: Option<Instant> = None;
    for i in 0..link.parts().len() {
        let p = &link.parts()[i];
        let key = p.key.clone();
        let Some(choice) = plan.looks.get(&key) else {
            if held.remove(&key).is_some() {
                publish(|s| drop((s.now.remove(&key), s.errors.remove(&key))));
                link.release(i)?;
            }
            continue;
        };
        let h = held.entry(key.clone()).or_default();
        if h.failed.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
            continue;
        }
        let slow = matches!(p.ability, Ability::Slow | Ability::None);
        let own = choice.zones.is_empty() && p.native.contains(&choice.look.effect);
        let r = if own && (plan.hardware || slow) {
            if h.native == Some(choice.look) {
                continue;
            }
            h.colors.clear();
            link.native(i, &choice.look).map(|_| h.native = Some(choice.look))
        } else {
            compose(p, choice, now, buffer);
            h.native = None;
            // Changing the whole mode at each frame costs more than sending just the colors.
            let pace = if p.ability == Ability::Single { Duration::from_millis(100) } else { link.pace() };
            if let Some(period) = choice.period() {
                let at = Instant::now() + period.max(pace);
                next = Some(next.map_or(at, |n| n.min(at)));
            }
            let early =
                choice.period().is_some() && h.at.is_some_and(|t| t.elapsed() + Duration::from_millis(5) < pace);
            if early || (h.colors == *buffer && h.at.is_some()) {
                continue;
            }
            *sent += 1;
            link.paint(i, buffer).map(|_| {
                h.colors.clone_from(buffer);
                h.at = Some(Instant::now());
            })
        };
        match r {
            Ok(()) => {
                h.failed = None;
                let c = h.native.map(|l| l.color).or_else(|| Rgb::average(&h.colors)).unwrap_or_default();
                publish(|s| {
                    s.now.insert(key.clone(), c);
                    s.errors.remove(&key);
                });
            }
            // Only this component refused.
            Err(e) if e.code == "unsupported" => {
                log::add(link.source(), Text::join(&[link.parts()[i].name.clone(), e.message.clone()], ": "));
                h.failed = Some(Instant::now());
                publish(|s| drop(s.errors.insert(key.clone(), e.message)));
            }
            Err(e) => return Err(e),
        }
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::super::PartZone;
    use super::*;

    /// A pretend program that writes down what it received.
    #[derive(Default)]
    struct Spy {
        parts: Vec<Part>,
        painted: Vec<(usize, Vec<Rgb>)>,
        native: Vec<Effect>,
        released: Vec<usize>,
        refuse: bool,
    }

    impl Link for Spy {
        fn source(&self) -> Source {
            Source::Openrgb
        }
        fn parts(&self) -> &[Part] {
            &self.parts
        }
        fn paint(&mut self, part: usize, colors: &[Rgb]) -> Res<()> {
            if self.refuse {
                return Err(ApiError::unsupported("Not accepted."));
            }
            self.painted.push((part, colors.to_vec()));
            Ok(())
        }
        fn native(&mut self, _: usize, look: &Look) -> Res<bool> {
            self.native.push(look.effect);
            Ok(true)
        }
        fn release(&mut self, part: usize) -> Res<()> {
            self.released.push(part);
            Ok(())
        }
        fn idle(&mut self) -> Res<bool> {
            Ok(false)
        }
    }

    fn part(key: &str, ability: Ability, zones: &[usize]) -> Part {
        let mut at = 0;
        let list = zones.iter().map(|n| {
            at += n;
            PartZone { name: "zona".into(), start: at - n, count: *n, leds: *n as u32, min: 0, max: 0 }
        });
        let zones: Vec<PartZone> = list.collect();
        Part {
            key: key.into(),
            source: Source::Openrgb,
            name: key.into(),
            vendor: String::new(),
            kind: "ram",
            pos: vec![0.0; zones.iter().map(|z| z.count).sum()],
            zones,
            ability,
            native: vec![Effect::Breathing],
            info: vec![],
        }
    }

    fn plan(key: &str, look: Look) -> Plan {
        let c = Choice { look, zones: BTreeMap::new() };
        Plan { port: 1, hardware: false, looks: BTreeMap::from([(key.to_string(), c)]) }
    }

    fn go(l: &mut Spy, p: &Plan, held: &mut HashMap<String, Held>) -> Option<Instant> {
        draw(l, p, &Inputs::default(), held, &mut vec![], &mut 0).unwrap()
    }

    #[test]
    fn a_fixed_color_goes_once_and_the_rest_stays_untouched() {
        let mut l = Spy {
            parts: vec![part("a", Ability::PerLed, &[3]), part("b", Ability::PerLed, &[2])],
            ..Default::default()
        };
        let mut held = HashMap::new();
        let p = plan("a", Look { color: Rgb::new(10, 20, 30), brightness: 100, ..Default::default() });
        assert!(go(&mut l, &p, &mut held).is_none());
        go(&mut l, &p, &mut held);
        assert_eq!(l.painted, vec![(0, vec![Rgb::new(10, 20, 30); 3])]);
        // Without a choice, the component goes back to the original only once.
        go(&mut l, &Plan::default(), &mut held);
        go(&mut l, &Plan::default(), &mut held);
        assert_eq!(l.released, vec![0]);
    }

    #[test]
    fn a_zone_with_its_own_choice() {
        let mut l = Spy { parts: vec![part("a", Ability::PerLed, &[1, 2])], ..Default::default() };
        let mut p = plan("a", Look { color: Rgb::new(255, 0, 0), brightness: 100, ..Default::default() });
        let blue = Look { color: Rgb::new(0, 0, 255), brightness: 100, ..Default::default() };
        p.looks.get_mut("a").unwrap().zones.insert(1, blue);
        go(&mut l, &p, &mut HashMap::new());
        let (red, blue) = (Rgb::new(255, 0, 0), Rgb::new(0, 0, 255));
        assert_eq!(l.painted, vec![(0, vec![red, blue, blue])]);
    }

    #[test]
    fn the_component_effect_when_the_memory_always_saves() {
        let mut l = Spy { parts: vec![part("a", Ability::Slow, &[4])], ..Default::default() };
        let mut held = HashMap::new();
        let p = plan("a", Look { effect: Effect::Breathing, ..Default::default() });
        for _ in 0..3 {
            assert!(go(&mut l, &p, &mut held).is_none());
        }
        assert_eq!(l.native, vec![Effect::Breathing]);
        assert!(l.painted.is_empty());
    }

    #[test]
    fn an_animation_asks_for_the_next_frame() {
        let mut l = Spy { parts: vec![part("a", Ability::PerLed, &[4])], ..Default::default() };
        let p = plan("a", Look { effect: Effect::Rainbow, ..Default::default() });
        let next = go(&mut l, &p, &mut HashMap::new()).expect("next frame");
        let wait = next.saturating_duration_since(Instant::now());
        assert!(wait <= Duration::from_millis(45) && wait >= Duration::from_millis(20), "{wait:?}");
        assert!(l.native.is_empty());
    }

    #[test]
    fn the_refusal_of_one_component_does_not_drop_the_connection() {
        let mut l = Spy { parts: vec![part("recusa", Ability::PerLed, &[1])], refuse: true, ..Default::default() };
        let mut held = HashMap::new();
        let p = plan("recusa", Look::default());
        go(&mut l, &p, &mut held);
        assert_eq!(shared().errors.get("recusa").map(String::as_str), Some("Not accepted."));
        assert!(held["recusa"].failed.is_some());
        publish(|s| drop(s.errors.remove("recusa")));
    }
}
