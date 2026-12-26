//! "Who is using my hardware?": CPU, RAM, GPU, disk, network, microphone and camera by program.

pub mod memory;
mod privacy;

use crate::core::lease::Leased;
use crate::core::pdh::{Counter, Query};
use crate::core::procs::{Sampler, Usage};
use crate::core::win::{file_info, process_path};
use crate::core::{ip, netmon, Ctx, Res};
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct App {
    /// Name of the executable; processes with the same name are added up.
    name: String,
    title: Option<String>,
    pids: Vec<u32>,
    cpu: f64,
    memory: u64,
    gpu: f64,
    /// Busiest GPU engine: "3D", "Compute", "VideoDecode"...
    engine: Option<String>,
    vram: u64,
    read: f64,
    write: f64,
    /// Bytes/s received and sent; `null` without Administrator.
    down: Option<f64>,
    up: Option<f64>,
    connections: u32,
    /// Part of Windows: it shows up, but shouldn't be closed.
    system: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    ready: bool,
    /// Disk: `true` = real reading of the drive (Administrator); `false` = includes network and devices.
    disk_exact: bool,
    apps: Vec<App>,
    privacy: Vec<privacy::Access>,
}

struct Live {
    sampler: Sampler,
    gpu: Option<Query>,
    c_gpu: Option<Counter>,
    c_vram: Option<Counter>,
    c_shared: Option<Counter>,
    net: Option<(Instant, netmon::Totals)>,
    last: Option<(Instant, Status)>,
    titles: HashMap<u32, Option<String>>,
}

static LIVE: Leased<Mutex<Live>> = Leased::new(Duration::from_secs(8));
/// Queries more frequent than this get the previous result, so that the rates don't jump around.
const MIN_STEP: Duration = Duration::from_millis(800);

pub fn status(ctx: &Arc<Ctx>, _: ()) -> Res<Status> {
    let live = LIVE.get(|| {
        let mut gpu = Query::new();
        let mut add = |p: &str| gpu.as_mut().and_then(|q| q.add(p));
        Ok(Mutex::new(Live {
            sampler: Sampler::default(),
            c_gpu: add(r"\GPU Engine(*)\Utilization Percentage"),
            c_vram: add(r"\GPU Process Memory(*)\Dedicated Usage"),
            c_shared: add(r"\GPU Process Memory(*)\Shared Usage"),
            gpu,
            net: None,
            last: None,
            titles: HashMap::new(),
        }))
    })?;
    let mut l = live.lock();
    if let Some((t, s)) = &l.last {
        if t.elapsed() < MIN_STEP {
            return Ok(s.clone());
        }
    }
    let ready = l.last.is_some();
    let usage = l.sampler.sample(ctx.elevated);
    let (engines, vram) = match l.gpu.as_mut().map(|q| q.collect()) {
        Some(true) => {
            let q = l.gpu.as_ref().unwrap();
            let shared: Vec<String> =
                ctx.hub.latest().gpus.iter().filter(|g| g.integrated).map(|g| g.id.to_lowercase()).collect();
            (by_engine(&q.array(l.c_gpu)), video_memory(&q.array(l.c_vram), &q.array(l.c_shared), &shared))
        }
        _ => Default::default(),
    };
    let net = net_rates(&mut l.net);
    let owners = ip::tcp_owners();
    let disk_exact = usage.iter().any(|u| u.proc.disk.is_some());
    let mut apps = group(&usage, &engines, &vram, net.as_ref(), &owners);
    apps.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.memory.cmp(&a.memory)));
    let alive: Vec<u32> = usage.iter().map(|u| u.proc.pid).collect();
    l.titles.retain(|p, _| alive.contains(p));
    for a in &mut apps {
        let Some(pid) = a.pids.first().copied() else { continue };
        a.title = l
            .titles
            .entry(pid)
            .or_insert_with(|| process_path(pid).and_then(|p| file_info(&p).description))
            .clone()
            .filter(|t| !t.eq_ignore_ascii_case(&a.name));
    }
    let running = usage.iter().map(|u| u.proc.name.to_lowercase()).collect();
    let s = Status { ready, disk_exact, apps, privacy: privacy::list(&running) };
    l.last = Some((Instant::now(), s.clone()));
    Ok(s)
}

/// Without Administrator there is no measurement by process; the rest of the screen still works.
fn net_rates(prev: &mut Option<(Instant, netmon::Totals)>) -> Option<HashMap<u32, [f64; 2]>> {
    let now = netmon::totals().ok()?;
    let at = Instant::now();
    let out = prev.as_ref().map(|(t, old)| {
        let dt = (at - *t).as_secs_f64().max(0.05);
        now.iter()
            .map(|(pid, v)| {
                let o = old.get(pid).copied().unwrap_or_default();
                (*pid, [v[0].saturating_sub(o[0]) as f64 / dt, v[1].saturating_sub(o[1]) as f64 / dt])
            })
            .collect()
    });
    *prev = Some((at, now));
    Some(out.unwrap_or_default())
}

/// "pid_1234_luid_0x..._phys_0_eng_0_engtype_3D" → (1234, "3D")
fn parse_instance(i: &str) -> Option<(u32, Option<&str>)> {
    let pid = i.strip_prefix("pid_")?.split('_').next()?.parse().ok()?;
    Some((pid, i.split_once("engtype_").map(|(_, e)| e)))
}

/// Video memory by process: its own on dedicated cards, and the part borrowed from RAM on integrated ones.
fn video_memory(own: &[(String, f64)], shared: &[(String, f64)], integrated: &[String]) -> HashMap<u32, f64> {
    let on_integrated = |i: &str| {
        let i = i.to_lowercase();
        integrated.iter().any(|l| i.contains(l.as_str()))
    };
    let mut m = HashMap::new();
    let rows = own.iter().filter(|r| !on_integrated(&r.0)).chain(shared.iter().filter(|r| on_integrated(&r.0)));
    for (i, v) in rows {
        if let Some((pid, _)) = parse_instance(i) {
            *m.entry(pid).or_insert(0.0) += v;
        }
    }
    m
}

/// Use by process. As in Task Manager, the busiest engine counts, not the sum.
fn by_engine(rows: &[(String, f64)]) -> HashMap<u32, (f64, String)> {
    let mut sum: HashMap<(u32, &str), f64> = HashMap::new();
    for (i, v) in rows {
        if let Some((pid, Some(e))) = parse_instance(i) {
            *sum.entry((pid, e)).or_insert(0.0) += v;
        }
    }
    let mut m: HashMap<u32, (f64, String)> = HashMap::new();
    for ((pid, e), v) in sum {
        let x = m.entry(pid).or_insert((0.0, String::new()));
        if v > x.0 {
            *x = (v.min(100.0), e.to_string());
        }
    }
    m
}

fn group(
    usage: &[Usage],
    engines: &HashMap<u32, (f64, String)>,
    vram: &HashMap<u32, f64>,
    net: Option<&HashMap<u32, [f64; 2]>>,
    owners: &HashMap<u32, u32>,
) -> Vec<App> {
    let mut by: HashMap<String, App> = HashMap::new();
    for u in usage {
        let p = &u.proc;
        let a = by.entry(p.name.to_lowercase()).or_insert_with(|| App {
            name: p.name.clone(),
            system: crate::core::sys::is_windows_process(&p.name),
            down: net.map(|_| 0.0),
            up: net.map(|_| 0.0),
            ..Default::default()
        });
        a.pids.push(p.pid);
        a.cpu += u.cpu;
        a.memory += p.memory;
        a.read += u.read;
        a.write += u.write;
        a.vram += vram.get(&p.pid).copied().unwrap_or(0.0) as u64;
        a.connections += owners.get(&p.pid).copied().unwrap_or(0);
        if let Some((v, e)) = engines.get(&p.pid) {
            if a.engine.is_none() || *v > a.gpu {
                a.engine = Some(e.clone());
            }
            a.gpu = (a.gpu + v).min(100.0);
        }
        if let Some([d, s]) = net.and_then(|n| n.get(&p.pid)) {
            *a.down.get_or_insert(0.0) += d;
            *a.up.get_or_insert(0.0) += s;
        }
    }
    by.into_values().collect()
}

pub fn stop() {
    LIVE.release();
    netmon::stop();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::procs::Proc;

    #[test]
    fn reads_gpu_instances() {
        let r = |i: &str, v| (i.to_string(), v);
        let e = by_engine(&[
            r("pid_10_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 30.0),
            r("pid_10_luid_0x0_0x1_phys_0_eng_5_engtype_VideoDecode", 45.0),
            r("pid_10_luid_0x0_0x2_phys_0_eng_0_engtype_3D", 10.0),
            r("_Total", 99.0),
        ]);
        assert_eq!(e[&10], (45.0, "VideoDecode".to_string()));
        let own = [r("pid_7_luid_0x0_0xA1_phys_0", 5.0), r("pid_7_luid_0x0_0xB2_phys_0", 1.0)];
        let shared = [r("pid_7_luid_0x0_0xA1_phys_0", 90.0), r("pid_7_luid_0x0_0xB2_phys_0", 40.0)];
        assert_eq!(video_memory(&own, &shared, &["0x0_0xb2".into()])[&7], 45.0);
        assert_eq!(video_memory(&own, &shared, &[])[&7], 6.0);
    }

    #[test]
    fn adds_up_processes_of_the_same_program() {
        let u = |pid, name: &str, cpu| Usage {
            proc: Proc { pid, name: name.into(), memory: 100, ..Default::default() },
            cpu,
            read: 1.0,
            write: 0.0,
        };
        let list = [u(1, "chrome.exe", 5.0), u(2, "Chrome.exe", 7.0), u(3, "game.exe", 50.0)];
        let net = HashMap::from([(2, [10.0, 20.0])]);
        let a = group(
            &list,
            &HashMap::from([(3, (90.0, "3D".into()))]),
            &HashMap::new(),
            Some(&net),
            &HashMap::from([(1, 4)]),
        );
        let c = a.iter().find(|a| a.name == "chrome.exe").unwrap();
        assert_eq!((c.cpu, c.memory, c.connections, c.down, c.up), (12.0, 200, 4, Some(10.0), Some(20.0)));
        let g = a.iter().find(|a| a.name == "game.exe").unwrap();
        assert_eq!((g.gpu, g.engine.as_deref()), (90.0, Some("3D")));
        assert_eq!(group(&list, &HashMap::new(), &HashMap::new(), None, &HashMap::new())[0].down, None);
    }
}
