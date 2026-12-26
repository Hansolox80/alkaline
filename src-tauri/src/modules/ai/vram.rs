//! Who is using the video memory right now, so that a model finds it free.

use crate::core::pdh::{Counter, Query};
use crate::core::providers::gpu::luid_key;
use crate::core::{apps, procs, ApiError, Ctx, Res};
use crate::i18n::msg;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    /// "chrome.exe"
    pub exe: String,
    /// "Google Chrome"
    pub title: String,
    pub processes: u32,
    /// Bytes on the card, and bytes of RAM that the card is using.
    pub dedicated: f64,
    pub shared: f64,
    /// It can be closed and opened again without harm.
    pub closable: bool,
    /// Has a window, which can ask about something to save. Without one, it ends at once.
    pub window: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub gpu: Option<String>,
    pub asleep: bool,
    pub total: f64,
    pub used: Option<f64>,
    pub users: Vec<User>,
}

/// "pid_1234_luid_0x00000000_0x0000D1A2_phys_0" → (1234, luid)
fn instance(i: &str) -> Option<(u32, &str)> {
    let (pid, rest) = i.strip_prefix("pid_")?.split_once("_luid_")?;
    Some((pid.parse().ok()?, rest.split("_phys").next()?))
}

/// Adds up by program what each process uses on a card.
fn group(dedicated: &[(String, f64)], shared: &[(String, f64)], luid: &str, names: &HashMap<u32, String>) -> Vec<User> {
    let mut by: HashMap<String, User> = HashMap::new();
    let mut seen = std::collections::HashSet::new();
    for (rows, on_card) in [(dedicated, true), (shared, false)] {
        for (i, v) in rows.iter().filter(|r| r.1 > 0.0) {
            let Some((pid, _)) = instance(i).filter(|(_, l)| l.eq_ignore_ascii_case(luid)) else { continue };
            let Some(name) = names.get(&pid) else { continue };
            let u = by.entry(name.to_lowercase()).or_insert_with(|| User {
                exe: name.clone(),
                title: name.clone(),
                processes: 0,
                dedicated: 0.0,
                shared: 0.0,
                closable: false,
                window: false,
            });
            u.processes += seen.insert(pid) as u32;
            if on_card {
                u.dedicated += v;
            } else {
                u.shared += v;
            }
        }
    }
    let mut out: Vec<User> = by.into_values().collect();
    out.sort_by(|a, b| b.dedicated.total_cmp(&a.dedicated).then_with(|| b.shared.total_cmp(&a.shared)));
    out
}

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let snap = ctx.hub.latest();
    let Some(g) = super::card(&snap) else {
        return Ok(Status {
            gpu: snap.gpu().map(|g| g.name.clone()),
            asleep: false,
            total: 0.0,
            used: None,
            users: vec![],
        });
    };
    let luid = ctx.hub.gpus.lock().find(&g.id).map(|a| luid_key(a.luid)).unwrap_or_default();
    let mut users = match Query::new() {
        Some(mut q) => {
            let (d, s) =
                (q.add(r"\GPU Process Memory(*)\Dedicated Usage"), q.add(r"\GPU Process Memory(*)\Shared Usage"));
            // They are plain readings, not rates: the first collection already has them.
            q.collect();
            let names = procs::list(false).into_iter().map(|p| (p.pid, p.name)).collect();
            group(&q.array(d), &q.array(s), &luid, &names)
        }
        None => vec![],
    };
    // Below this it's noise: every program with a window has a little.
    users.retain(|u| u.dedicated >= 8.0 * 1048576.0);
    recognize(&mut users, &apps::running());
    Ok(Status {
        gpu: Some(g.name.clone()),
        asleep: g.asleep,
        total: g.vram_total.get().unwrap_or(0.0),
        used: g.vram_used.get(),
        users,
    })
}

/// What is known about the programs that the person can close.
fn recognize(users: &mut [User], open: &[apps::App]) {
    for u in users {
        if let Some(a) = open.iter().find(|a| a.exe.eq_ignore_ascii_case(&u.exe)) {
            u.title = a.title.clone();
            u.window = a.window;
            u.closable = !crate::core::sys::is_protected(&u.exe) && !is_engine(&u.exe);
        }
    }
}

/// What the programs that run models have on the card, added up.
pub fn of_engines(s: &Status) -> f64 {
    s.users.iter().filter(|u| is_engine(&u.exe)).map(|u| u.dedicated).sum()
}

/// The program that is going to use the memory: closing it to free space makes no sense.
fn is_engine(exe: &str) -> bool {
    let n = exe.to_lowercase();
    ["llama-", "ollama", "lm studio", "lms.", "koboldcpp", "jan.", "textgen", "lemonade", "alkaline"]
        .iter()
        .any(|p| n.starts_with(p))
}

#[derive(Debug, Deserialize)]
pub struct Args {
    pub names: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Closed {
    /// Paths, to open them again.
    pub closed: Vec<String>,
    /// Names of the ones that stayed open.
    pub kept: Vec<String>,
}

pub fn close(ctx: &Arc<Ctx>, a: Args) -> Res<Closed> {
    let allowed: Vec<String> = status(ctx, ())?.users.into_iter().filter(|u| u.closable).map(|u| u.exe).collect();
    if let Some(bad) = a.names.iter().find(|n| !allowed.iter().any(|x| x.eq_ignore_ascii_case(n))) {
        return Err(ApiError::invalid(msg::ai_not_closable(bad)));
    }
    let c = apps::close(&a.names);
    Ok(Closed { closed: c.closed, kept: c.kept })
}

/// Follows the video memory of a process, or of all the processes of a program.
pub struct Meter {
    query: Query,
    dedicated: Option<Counter>,
    shared: Option<Counter>,
    /// Empty = the counters already have a single process.
    pids: Vec<u32>,
}

impl Meter {
    /// The process has to be already using the card.
    pub fn of(pid: u32) -> Option<Self> {
        Self::new(&format!("pid_{pid}_*"), vec![])
    }

    pub fn of_all(pids: &[u32]) -> Option<Self> {
        (!pids.is_empty()).then(|| Self::new("*", pids.to_vec())).flatten()
    }

    fn new(which: &str, pids: Vec<u32>) -> Option<Self> {
        let mut query = Query::new()?;
        let mut add = |what: &str| query.add(&format!(r"\GPU Process Memory({which})\{what} Usage"));
        let (dedicated, shared) = (add("Dedicated"), add("Shared"));
        dedicated?;
        Some(Self { query, dedicated, shared, pids })
    }

    /// Bytes on the cards, and bytes of RAM that the cards are using.
    pub fn read(&mut self) -> Option<(f64, f64)> {
        self.query.collect();
        let on_card = sum_of(&self.query.array(self.dedicated), &self.pids);
        // Without instances, the process still hasn't touched the card or has already closed.
        on_card.map(|b| (b, sum_of(&self.query.array(self.shared), &self.pids).unwrap_or(0.0)))
    }
}

/// `None` = none of these processes is in the list. No process = all the rows count.
fn sum_of(rows: &[(String, f64)], pids: &[u32]) -> Option<f64> {
    let mine = |r: &&(String, f64)| pids.is_empty() || instance(&r.0).is_some_and(|(pid, _)| pids.contains(&pid));
    rows.iter().filter(mine).map(|r| r.1).reduce(|a, b| a + b)
}

/// Free video memory on the dedicated card at this moment, in bytes.
pub fn free(ctx: &Ctx) -> Option<f64> {
    let s = ctx.hub.latest();
    let g = super::card(&s)?;
    Some((g.vram_total.get()? - g.vram_used.get()?).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_up_only_the_processes_that_were_asked() {
        let row = |pid: u32, v: f64| (format!("pid_{pid}_luid_0x00000000_0x0000D1A2_phys_0"), v);
        let rows = [row(10, 100.0), row(11, 50.0), row(12, 300.0)];
        assert_eq!(
            (sum_of(&rows, &[10, 12]), sum_of(&rows, &[]), sum_of(&rows, &[9])),
            (Some(400.0), Some(450.0), None)
        );
    }

    #[test]
    fn adds_up_the_processes_of_each_program() {
        let names = HashMap::from([(10, "chrome.exe".to_string()), (11, "Chrome.exe".into()), (12, "dwm.exe".into())]);
        let row = |pid: u32, luid: &str, v: f64| (format!("pid_{pid}_luid_0x00000000_{luid}_phys_0"), v);
        let (mine, other) = ("0x0000D1A2", "0x0000AAAA");
        let d = [
            row(10, mine, 100.0),
            row(11, mine, 50.0),
            row(12, mine, 300.0),
            row(10, other, 999.0),
            row(77, mine, 5.0),
        ];
        let s = [row(11, mine, 7.0), row(12, mine, 0.0)];
        let u = group(&d, &s, "0x00000000_0x0000d1a2", &names);
        assert_eq!(u.len(), 2, "{u:?}");
        assert_eq!((u[0].exe.as_str(), u[0].dedicated), ("dwm.exe", 300.0));
        assert_eq!((u[1].dedicated, u[1].shared, u[1].processes), (150.0, 7.0, 2));
    }

    #[test]
    fn tells_apart_the_programs_without_a_window() {
        let app = |exe: &str, title: &str, window| apps::App {
            exe: exe.into(),
            title: title.into(),
            path: format!(r"C:\{exe}"),
            memory: 0,
            processes: 1,
            window,
        };
        let names =
            HashMap::from([(1, "chrome.exe".to_string()), (2, "wallpaper64.exe".into()), (3, "dwm.exe".into())]);
        let d: Vec<_> = (1..=3).map(|p| (format!("pid_{p}_luid_0x0_0x1_phys_0"), 1e8)).collect();
        let mut users = group(&d, &[], "0x0_0x1", &names);
        recognize(&mut users, &[app("chrome.exe", "Chrome", true), app("wallpaper64.exe", "Wallpaper", false)]);
        let of = |exe: &str| users.iter().find(|u| u.exe == exe).unwrap();
        // One can ask about something to save, and the other ends at once: the person has to know before.
        assert_eq!((of("chrome.exe").closable, of("chrome.exe").window), (true, true));
        assert_eq!((of("wallpaper64.exe").closable, of("wallpaper64.exe").window), (true, false));
        assert!(!of("dwm.exe").closable);
    }

    #[test]
    fn never_offers_the_engine_or_windows() {
        for n in ["llama-server.exe", "Ollama App.exe", "LM Studio.exe", "alkaline.exe"] {
            assert!(is_engine(n), "{n}");
        }
        assert!(!is_engine("chrome.exe"));
        let ctx = Ctx::new(crate::core::paths::Paths::at(crate::core::paths::temp_dir("ai-vram")));
        assert!(status(&ctx, ()).is_ok());
        for n in ["dwm.exe", "explorer.exe", "nothing-like-this.exe"] {
            assert!(close(&ctx, Args { names: vec![n.into()] }).is_err(), "{n}");
        }
    }
}
