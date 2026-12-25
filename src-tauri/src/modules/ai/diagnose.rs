//! A report of this PC for a local model to explain: short, without names or addresses, and shown to the person before it
//! goes anywhere. It's only text: whoever sends it to the model is the person, and only to a model of this PC.

use crate::core::anonymize::{self, Identity};
use crate::core::fmt::{num, size, temp};
use crate::core::outcome::span;
use crate::core::providers::Limit;
use crate::core::telemetry::Snapshot;
use crate::core::win::now_ms;
use crate::core::{Ctx, Res};
use crate::i18n::{msg, Key, Text};
use crate::modules::overview::{self, Severity};
use crate::modules::{bottleneck, crashes, system, throttling};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Parts that the person can leave out.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default)]
pub struct Args {
    pub health: bool,
    pub crashes: bool,
    pub temps: bool,
    pub bottleneck: bool,
}

impl Default for Args {
    fn default() -> Self {
        Self { health: true, crashes: true, temps: true, bottleneck: true }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Diagnosis {
    /// Instructions for the model.
    pub system: Text,
    /// The report, that the person can edit.
    pub text: String,
}

struct Section {
    title: Text,
    lines: Vec<String>,
}

fn section(title: Text, lines: Vec<String>) -> Section {
    Section { title, lines }
}

pub fn status(ctx: &Arc<Ctx>, a: Args) -> Res<Diagnosis> {
    let s = ctx.hub.latest();
    let mut all = vec![section(msg::ai_diag_pc(), pc(ctx))];
    if a.temps {
        all.push(section(msg::ai_diag_now(), now(&s)));
        if let Ok(t) = throttling::status(ctx, ()) {
            all.push(section(msg::ai_diag_limits(), limits(&t)));
        }
    }
    if a.health {
        let audit = overview::run_audit(ctx, false)?;
        all.push(section(msg::ai_diag_health(audit.score), findings(&audit.findings)));
    }
    if a.crashes {
        // Without permission to read the log, the report goes without this part.
        if let Ok(r) = crashes::list(ctx, ()) {
            all.push(section(msg::ai_diag_crashes(r.days), failures(&r, now_ms())));
        }
    }
    if a.bottleneck {
        if let Some(r) = bottleneck::history(ctx, ())?.first() {
            all.push(section(msg::ai_diag_game(&r.process), vec![line(&r.title, &r.text)]));
        }
    }
    Ok(Diagnosis { system: msg::ai_diag_system(), text: compose(&all, &Identity::current()) })
}

fn compose(all: &[Section], id: &Identity) -> String {
    let mut out = String::new();
    for s in all {
        out.push_str(&format!("## {}\n", s.title));
        if s.lines.is_empty() {
            out.push_str(&format!("- {}\n", msg::ai_diag_nothing()));
        }
        for l in &s.lines {
            out.push_str(&format!("- {}\n", l.replace(['\n', '\r'], " ")));
        }
        out.push('\n');
    }
    anonymize::text(out.trim_end(), id, false)
}

fn line(title: &Text, text: &Text) -> String {
    let (title, text) = (title.to_string(), text.to_string());
    if text.is_empty() {
        title
    } else {
        format!("{title}: {text}")
    }
}

fn pc(ctx: &Arc<Ctx>) -> Vec<String> {
    let (sm, cpu) = system::static_info();
    let kind = if sm.is_portable { msg::ai_diag_portable() } else { msg::ai_diag_desktop() };
    let mut l = vec![kind.to_string(), cpu.name.clone()];
    for a in &ctx.hub.gpus.lock().adapters {
        l.push(if a.integrated { a.name.clone() } else { format!("{} ({})", a.name, size(a.dedicated_bytes)) });
    }
    l.push(msg::ai_diag_ram(size(ctx.hub.latest().ram.total as u64)).to_string());
    let os = system::os_info(&ctx.wmi);
    l.push(format!("{} {} ({})", os.name, os.version.unwrap_or_default(), os.build));
    l
}

fn now(s: &Snapshot) -> Vec<String> {
    let mut l = vec![];
    if let (Some(load), Some(clock)) = (s.cpu.load.get(), s.cpu.clock_avg_mhz.get()) {
        l.push(msg::ai_diag_cpu(num(load, 0), num(clock, 0)));
    }
    l.extend(s.cpu.temp.get().map(|t| msg::ai_diag_cpu_temp(temp(t))));
    for g in s.gpus.iter().filter(|g| !g.asleep) {
        l.extend(g.load.get().map(|v| msg::ai_diag_gpu(&g.name, num(v, 0))));
        l.extend(g.temp.get().map(|t| msg::ai_diag_gpu_temp(&g.name, temp(t))));
    }
    if s.ram.total > 0.0 {
        l.push(msg::ai_diag_ram_used(size(s.ram.used as u64), size(s.ram.total as u64)));
    }
    l.iter().map(Text::to_string).collect()
}

pub fn limit_name(l: Limit) -> Key {
    match l {
        Limit::Thermal => Key::ai_limit_thermal,
        Limit::Power => Key::ai_limit_power,
        Limit::Current => Key::ai_limit_current,
        Limit::Vrm => Key::ai_limit_vrm,
        Limit::Reliability => Key::ai_limit_reliability,
        Limit::Policy => Key::ai_limit_policy,
    }
}

fn limits(t: &throttling::Status) -> Vec<String> {
    let of = |p: &throttling::Part| {
        let long = p.reasons.iter().filter(|r| r.seconds >= 5.0);
        long.map(|r| msg::ai_diag_limited(&p.name, limit_name(r.limit), span(r.seconds)).to_string())
            .collect::<Vec<_>>()
    };
    let mut l = of(&t.cpu);
    l.extend(t.gpu.iter().flat_map(of));
    l
}

/// The worst ones first. What is fine doesn't need explaining.
fn findings(all: &[overview::Finding]) -> Vec<String> {
    let mut l: Vec<_> = all.iter().filter(|f| !matches!(f.severity, Severity::Ok | Severity::Unknown)).collect();
    l.sort_by_key(|f| f.severity);
    l.iter().take(12).map(|f| line(&f.title, &f.summary)).collect()
}

fn failures(r: &crashes::Report, now: u64) -> Vec<String> {
    let when = |ts: u64| match now.saturating_sub(ts) / 86_400_000 {
        0 => msg::ai_diag_today(),
        d => msg::ai_diag_ago(d),
    };
    let mut l: Vec<String> = vec![];
    for i in r.items.iter().take(6) {
        let mut s = format!("{} ({}). {}", i.title, msg::ai_diag_times(i.count, when(i.ts)), i.what);
        if let Some(c) = &i.code {
            s.push_str(&format!(" {c}."));
        }
        if let Some(d) = &i.driver {
            s.push_str(&format!(" {}.", msg::ai_diag_driver(d)));
        }
        l.push(s);
    }
    for a in r.apps.iter().take(5) {
        let how = if a.hang { msg::ai_diag_hang() } else { msg::ai_diag_closed() };
        l.push(format!("{}: {how} ({}). {}", a.app, msg::ai_diag_times(a.count, when(a.last)), Text::from(a.what)));
    }
    l
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::overview::Finding;

    fn finding(severity: Severity, title: &str) -> Finding {
        Finding {
            id: title.into(),
            severity,
            title: Text::plain(title),
            summary: Text::plain("why"),
            impact: Text::EMPTY,
            action: None,
        }
    }

    #[test]
    fn the_worst_comes_first_and_what_is_fine_stays_out() {
        let l = findings(&[
            finding(Severity::Ok, "fine"),
            finding(Severity::Info, "small"),
            finding(Severity::Critical, "bad"),
            finding(Severity::Unknown, "no data"),
            finding(Severity::Warn, "medium"),
        ]);
        assert_eq!(l, ["bad: why", "medium: why", "small: why"]);
    }

    #[test]
    fn nothing_identifies_the_person() {
        let id = Identity {
            literals: vec![("joana".into(), "user".into()), ("CASA-PC".into(), "PC".into())],
            mask: "—".into(),
        };
        let lines = vec![r"C:\Users\Joana\driver.sys failed on CASA-PC".into(), "address 192.168.0.7".into()];
        let t = compose(&[section(Text::plain("X"), lines), section(Text::plain("Y"), vec![])], &id);
        assert!(!t.to_lowercase().contains("joana") && !t.contains("CASA") && !t.contains("192.168"), "{t}");
        assert!(
            t.starts_with("## X\n- C:\\Users\\user\\driver.sys") && t.ends_with(&msg::ai_diag_nothing().to_string()),
            "{t}"
        );
    }

    #[test]
    fn counts_the_days_and_the_times() {
        let r = crashes::Report {
            days: 90,
            dumps: crashes::DumpAccess::None,
            items: vec![],
            apps: vec![crashes::AppCrash {
                app: "game.exe".into(),
                module: None,
                code: None,
                what: Key::ai_diag_closed,
                hint: None,
                count: 3,
                last: 1_000,
                hang: false,
            }],
        };
        let l = failures(&r, 1_000 + 2 * 86_400_000);
        assert_eq!(l.len(), 1);
        assert!(l[0].starts_with("game.exe: ") && l[0].contains('3') && l[0].contains('2'), "{}", l[0]);
    }
}
