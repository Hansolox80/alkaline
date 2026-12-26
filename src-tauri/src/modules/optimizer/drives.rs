//! TRIM on demand: which volumes are on an SSD, when Windows went over them for the last time, and doing it now.

use crate::core::sys::storage::{self, PhysicalDisk, Volume};
use crate::core::sys::{tasks, trim};
use crate::core::win::now_ms;
use crate::core::worker::{self, Worker};
use crate::core::{ApiError, Ctx, Res};
use crate::i18n::{msg, Text};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, LazyLock};

#[derive(Debug, Serialize)]
pub struct Drive {
    letter: String,
    label: String,
    total: u64,
    model: String,
    /// NVMe, SATA...
    bus: String,
    /// `ssd`, `hdd` or `unknown`
    media: &'static str,
    /// Why it stays out. TRIM only makes sense on an SSD.
    reason: Option<Text>,
    /// When it was optimized for the last time, by Windows or from here.
    last: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct Status {
    drives: Vec<Drive>,
    /// Windows does this by itself, usually once a week. `None` when it doesn't say.
    weekly: Option<bool>,
    /// Windows tells the SSDs about each deleted file, which is how it comes.
    automatic: bool,
}

pub fn status(_: &Arc<Ctx>, _: ()) -> Res<Status> {
    let drives = drives(&storage::volumes(), &storage::physical_disks(), trim::last_run);
    Ok(Status { drives, weekly: tasks::is_enabled(trim::SCHEDULE).ok(), automatic: trim::is_on() })
}

/// Fixed volumes with a letter.
fn drives(volumes: &[Volume], disks: &[PhysicalDisk], last: impl Fn(&str) -> Option<u64>) -> Vec<Drive> {
    let fixed = volumes.iter().filter(|v| v.kind == "fixed");
    fixed
        .map(|v| {
            let disk = disks.iter().find(|d| Some(d.index) == v.disk);
            let media = disk.map_or("unknown", |d| d.media);
            let reason = match media {
                "ssd" if matches!(v.fs.as_str(), "NTFS" | "ReFS") => None,
                "ssd" => Some(msg::trim_other_system(&v.fs)),
                "hdd" => Some(msg::trim_hard_drive()),
                // A volume over several drives, or one that Windows doesn't identify.
                _ => Some(msg::trim_unknown()),
            };
            Drive {
                letter: v.letter.clone(),
                label: v.label.clone(),
                total: v.total,
                model: disk.map(|d| d.model.clone()).unwrap_or_default(),
                bus: disk.map(|d| d.bus.clone()).unwrap_or_default(),
                media,
                reason,
                last: last(&v.letter),
            }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Step {
    Waiting,
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
pub struct Run {
    letter: String,
    step: Step,
    /// When it started and when it ended.
    started: Option<u64>,
    ended: Option<u64>,
    error: Option<Text>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Job {
    runs: Vec<Run>,
}

static WORK: LazyLock<Worker<Job>> = LazyLock::new(Worker::default);

#[derive(Deserialize)]
pub struct TrimArgs {
    letters: Vec<String>,
}

pub fn trim(ctx: &Arc<Ctx>, a: TrimArgs) -> Res<()> {
    ctx.require_admin(msg::trim_title())?;
    let able = drives(&storage::volumes(), &storage::physical_disks(), |_| None);
    start(a.letters.into_iter().filter(|l| able.iter().any(|d| d.letter == *l && d.reason.is_none())).collect())
}

/// One at a time: two at once would only slow each other down.
fn start(letters: Vec<String>) -> Res<()> {
    if letters.is_empty() {
        return Err(ApiError::invalid(msg::trim_no_drive()));
    }
    let waiting = |letter| Run { letter, step: Step::Waiting, started: None, ended: None, error: None };
    let job = Job { runs: letters.iter().cloned().map(waiting).collect() };
    WORK.start("trim", job, move |w| {
        for (i, letter) in letters.iter().enumerate() {
            w.update(|j| (j.runs[i].step, j.runs[i].started) = (Step::Running, Some(now_ms())));
            let r = trim::run(letter);
            w.update(|j| {
                let run = &mut j.runs[i];
                run.ended = Some(now_ms());
                run.step = if r.is_ok() { Step::Done } else { Step::Failed };
                run.error = r.err().map(|e| e.message);
            });
        }
    })
}

pub fn job(_: &Arc<Ctx>, _: ()) -> Res<worker::Status<Job>> {
    Ok(WORK.status())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::pretend;
    use crate::core::sys::tweaks::TEST;
    use crate::core::until;

    #[test]
    fn only_an_ssd_gets_trim_and_the_others_say_why() {
        let volume = |letter: &str, fs: &str, kind, disk| Volume {
            letter: letter.into(),
            fs: fs.into(),
            kind,
            disk,
            ..Default::default()
        };
        let disk = |index, media| PhysicalDisk { index, media, ..Default::default() };
        let volumes = [
            volume("C:", "NTFS", "fixed", Some(0)),
            volume("D:", "NTFS", "fixed", Some(1)),
            volume("E:", "exFAT", "fixed", Some(0)),
            volume("F:", "NTFS", "removable", Some(0)),
            volume("G:", "NTFS", "fixed", None),
        ];
        let all = drives(&volumes, &[disk(0, "ssd"), disk(1, "hdd")], |l| (l == "C:").then_some(7));
        let shown: Vec<_> = all.iter().map(|d| (d.letter.as_str(), d.reason.is_none(), d.last)).collect();
        let expected = [("C:", true, Some(7)), ("D:", false, None), ("E:", false, None), ("G:", false, None)];
        assert_eq!(shown, expected);
        assert!(all[2].reason.as_ref().unwrap().to_string().contains("exFAT"));
    }

    #[test]
    fn goes_through_the_drives_and_one_failure_does_not_stop_the_next() {
        let _one = TEST.lock();
        pretend::put("trim:run:X:", &(1, "It's busy".to_string()));
        pretend::put("trim:run:Y:", &(0, String::new()));
        assert_eq!(start(vec![]).unwrap_err().code, "invalid");
        start(vec!["X:".into(), "Y:".into()]).unwrap();
        assert!(until(20, || !WORK.is_running()));
        let runs = WORK.get().runs;
        assert_eq!((runs[0].step, runs[1].step), (Step::Failed, Step::Done));
        assert_eq!(runs[0].error, Some(Text::plain("It's busy")));
        assert!(runs.iter().all(|r| r.started <= r.ended && r.started.is_some()));
        pretend::forget("trim:run:");
    }
}
