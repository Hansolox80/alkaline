//! Runs the installers that need Administrator.
//!
//! In Standard Mode, alkaline opens a copy of itself as Administrator, with a single Windows prompt for the whole queue.
//! The copy doesn't trust what it receives: it accepts only ids of the catalog, copies each file to a folder that only
//! administrators can change, checks it again there and runs that copy. It tells what happens through a named pipe.

use super::catalog::{item, Id, Item, Proof};
use super::install::Outcome;
use super::version::newer;
use super::{online, prove};
use crate::core::elevation::{self, is_elevated};
use crate::core::error::{ApiError, Res};
use crate::core::providers::sidecar::{pawnio_folder, pawnio_version, FIRST_PAWNIO};
use crate::core::win::{self, random, wide, Handle, CREATE_NO_WINDOW};
use crate::core::{cmdline::quote, folders, signature};
use crate::i18n::{msg, saving, Text};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, HANDLE, HLOCAL, WAIT_OBJECT_0};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{
    CreateDirectoryW, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_ANONYMOUS,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::WaitForSingleObject;

pub const FLAG: &str = "--install-components";
const PIPE: &str = r"\\.\pipe\alkaline-";
/// The slowest one, .NET, downloads the rest by itself.
const PATIENCE: Duration = Duration::from_secs(20 * 60);
/// Only administrators and Windows itself, for the folder and everything inside it.
const ONLY_ADMINS: &str = "D:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)";
const RESTART_NEEDED: [i32; 2] = [3010, 1641];
const REFUSED: i32 = 1602;
/// Another installer is running.
const BUSY: i32 = 1618;
/// winget: no newer version, not newer than the one here, already installed, another version already installed.
const NOTHING_NEWER: [u32; 4] = [0x8A15_002B, 0x8A15_004F, 0x8A15_0061, 0x8A15_010D];

/// What the elevated copy tells.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Report {
    /// The person approved it and the copy is running.
    Ready,
    /// About to install this one. It waits for the answer before going on.
    Start {
        id: Id,
    },
    Say {
        id: Id,
        text: Text,
    },
    End {
        id: Id,
        restart: bool,
        /// Done with the file that alkaline downloaded, and not by the Windows package manager.
        ours: bool,
        error: Option<Text>,
    },
}

/// One item for the copy to install.
#[derive(Serialize, Deserialize)]
struct Wanted {
    id: Id,
    /// The file is newer than the catalog. The copy asks the official page for the hash by itself: it doesn't believe in
    /// one that comes from outside.
    newer: bool,
}

fn wanted((id, proof): &(Id, Proof)) -> Wanted {
    Wanted { id: *id, newer: !known(*id).contains(proof) }
}

/// The proofs in the catalog.
fn known(id: Id) -> Vec<Proof> {
    item(id).setup.iter().flat_map(|s| s.sources).map(|s| s.proof.clone()).collect()
}

impl Wanted {
    fn proofs(&self) -> Vec<Proof> {
        let new = (self.newer && self.id == Id::Openrgb).then(online::newer_openrgb).and_then(Result::ok).flatten();
        new.map(|n| Proof::sha256(&n.package.sha256)).into_iter().chain(known(self.id)).collect()
    }
}

/* ───────────── The side of the app ───────────── */

fn pipe() -> Res<(File, String)> {
    let mut raw = [0u8; 16];
    random(&mut raw)?;
    let name = raw.iter().fold(String::from(PIPE), |s, b| s + &format!("{b:02x}"));
    let w = wide(&name);
    let h = unsafe {
        CreateNamedPipeW(
            PCWSTR(w.as_ptr()),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            64 << 10,
            0,
            None,
        )
    };
    if h.is_invalid() {
        return Err(windows::core::Error::from_thread().into());
    }
    // SAFETY: the handle is ours, and `File` closes it.
    Ok((unsafe { File::from_raw_handle(h.0) }, name))
}

/// Asks Windows for Administrator once and installs the whole batch. `on` returns `false` to stop before the next one.
pub fn ask(folder: &Path, batch: &[(Id, Proof)], on: &mut dyn FnMut(Report) -> bool) -> Res<()> {
    let list = serde_json::to_string(&batch.iter().map(wanted).collect::<Vec<_>>())?;
    talk(on, |name| {
        let args = [FLAG, name, &folder.to_string_lossy(), &crate::core::b64::encode(list.as_bytes())];
        elevation::open_as_admin(&args.map(quote).join(" "))
    })
}

/// Opens the pipe, starts the other side and passes on what it says until it ends.
fn talk(on: &mut dyn FnMut(Report) -> bool, open: impl FnOnce(&str) -> Res<Handle>) -> Res<()> {
    let (server, name) = pipe()?;
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let flag = stop.clone();
    // Whoever reads also answers: Windows handles one operation of the pipe at a time.
    let reader = std::thread::Builder::new().name("components-pipe".into()).spawn(move || {
        // An error here means that the other side was faster.
        let _ = unsafe { ConnectNamedPipe(HANDLE(server.as_raw_handle()), None) };
        let mut lines = BufReader::new(server);
        let mut line = String::new();
        while lines.read_line(&mut line).is_ok_and(|n| n > 0) {
            if let Ok(r) = serde_json::from_str::<Report>(&line) {
                let asks = matches!(r, Report::Start { .. });
                if asks {
                    let go = !flag.load(Ordering::SeqCst);
                    if writeln!(lines.get_mut(), "{}", if go { "go" } else { "stop" }).is_err() || !go {
                        break;
                    }
                }
                if tx.send(r).is_err() {
                    break;
                }
            }
            line.clear();
        }
    })?;
    // Nobody will come: connecting frees the thread that is waiting.
    let release = || drop(OpenOptions::new().read(true).write(true).open(&name));
    let process = open(&name).inspect_err(|_| release())?;
    let mut ended = false;
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(r) => {
                if !on(r) {
                    stop.store(true, Ordering::SeqCst);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) if ended => release(),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                ended = unsafe { WaitForSingleObject(process.raw(), 0) } == WAIT_OBJECT_0;
            }
        }
    }
    let _ = reader.join();
    Ok(())
}

/* ───────────── The elevated side ───────────── */

/// `alkaline.exe --install-components <pipe> <folder> <list>`
pub fn main(args: &[String]) -> i32 {
    let [pipe, folder, list] = args else { return 2 };
    let list = crate::core::b64::decode(list).and_then(|l| serde_json::from_slice::<Vec<Wanted>>(&l).ok());
    let (true, true, Some(list)) = (is_elevated(), pipe.starts_with(PIPE), list) else { return 2 };
    // The other side can't act with the rights of this one.
    let open = || OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_ANONYMOUS.0).open(pipe);
    let Ok(pipe) = open() else { return 3 };
    serve(pipe, &list, &mut |w, say| {
        let i = item(w.id);
        let file = i.setup.as_ref().map(|s| Path::new(folder).join(s.file)).filter(|f| f.is_file());
        install(i, file.as_deref(), &w.proofs(), say)
    })
}

/// Tells one step to who asked.
type Say<'a> = &'a mut dyn FnMut(Text);

/// Goes through the list, telling each step and asking before each one.
fn serve(pipe: File, list: &[Wanted], install: &mut dyn FnMut(&Wanted, Say) -> Res<Outcome>) -> i32 {
    let mut lines = BufReader::new(pipe);
    fn tell(to: &mut BufReader<File>, r: &Report) -> bool {
        // As messages, so that the app shows them in its language.
        let text = saving(|| serde_json::to_string(r)).unwrap_or_default();
        writeln!(to.get_mut(), "{text}").is_ok()
    }
    tell(&mut lines, &Report::Ready);
    for w in list {
        let mut answer = String::new();
        if !tell(&mut lines, &Report::Start { id: w.id })
            || lines.read_line(&mut answer).is_err()
            || answer.trim() != "go"
        {
            return 1;
        }
        let r = install(w, &mut |text| {
            tell(&mut lines, &Report::Say { id: w.id, text });
        });
        let end = match r {
            Ok(o) => Report::End { id: w.id, restart: o.restart, ours: o.ours, error: None },
            Err(e) => Report::End { id: w.id, restart: false, ours: false, error: Some(e.message) },
        };
        tell(&mut lines, &end);
    }
    0
}

/// A folder that disappears with everything in it.
struct Shelter(PathBuf);

impl Shelter {
    /// Where nobody without Administrator can swap a file between the check and the run.
    fn new(admin: bool) -> Res<Self> {
        let mut raw = [0u8; 16];
        random(&mut raw)?;
        let name = raw.iter().fold(String::from("alkaline-"), |s, b| s + &format!("{b:02x}"));
        if admin {
            let base = folders::windows().ok_or_else(|| ApiError::new(msg::error_no_reason()))?.join("Temp");
            Self::with(base.join(name), ONLY_ADMINS)
        } else {
            let dir = std::env::temp_dir().join(name);
            std::fs::create_dir(&dir)?;
            Ok(Self(dir))
        }
    }

    fn with(dir: PathBuf, rights: &str) -> Res<Self> {
        let (rights, path) = (wide(rights), wide(&dir.to_string_lossy()));
        unsafe {
            let mut sd = PSECURITY_DESCRIPTOR::default();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(rights.as_ptr()),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )?;
            let attributes = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd.0,
                bInheritHandle: false.into(),
            };
            // It fails if the folder already exists.
            let r = CreateDirectoryW(PCWSTR(path.as_ptr()), Some(&attributes));
            LocalFree(Some(HLOCAL(sd.0)));
            r?;
        }
        Ok(Self(dir))
    }
}

impl Drop for Shelter {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs the installer, or winget when there is no file or the installer fails.
pub fn install(item: &Item, file: Option<&Path>, proofs: &[Proof], say: &mut dyn FnMut(Text)) -> Res<Outcome> {
    #[cfg(test)]
    crate::core::pretend::stop("it would install a program");
    let direct = match file {
        Some(f) => run(item, f, proofs, say),
        None => Err(ApiError::new(msg::comp_not_here())),
    };
    let e = match direct {
        Err(e) if !matches!(e.code, "canceled" | "wrong_file") => e,
        done => return done.map(|restart| Outcome { restart, ours: true }),
    };
    let (Some(id), Some(exe)) = (item.setup.as_ref().and_then(|s| s.winget), winget()) else { return Err(e) };
    if file.is_some() {
        say(e.message.clone());
    }
    say(msg::comp_log_winget(id));
    const ARGS: [&str; 7] = [
        "--exact",
        "--source",
        "winget",
        "--silent",
        "--accept-package-agreements",
        "--accept-source-agreements",
        "--disable-interactivity",
    ];
    let args: Vec<&str> = ["install", "--id", id].into_iter().chain(ARGS).collect();
    let (code, said) = win::run_code(&exe.to_string_lossy(), &args, PATIENCE)?;
    // It has nothing better than what is here. Whether that is enough is read from the PC later.
    if code == 0 || NOTHING_NEWER.contains(&(code as u32)) {
        return Ok(Outcome::default());
    }
    let last = said.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    Err(ApiError::new(msg::error_context("winget", format!("{} {last}", code_text(code)))))
}

fn run(item: &Item, file: &Path, proofs: &[Proof], say: &mut dyn FnMut(Text)) -> Res<bool> {
    #[cfg(test)]
    crate::core::pretend::stop("it would install a program");
    let s = item.setup.as_ref().ok_or_else(|| ApiError::new(msg::comp_not_here()))?;
    let shelter = Shelter::new(is_elevated())?;
    let copy = shelter.0.join(s.file);
    std::fs::copy(file, &copy)?;
    // Held open, nobody changes it until it ends.
    let _hold = signature::hold(&copy)?;
    let proved = proofs.iter().find_map(|p| prove(&copy, p.clone(), &mut |_, _| true).ok());
    say(proved.ok_or_else(|| ApiError { code: "wrong_file", message: msg::comp_wrong_file() })?);
    if item.id == Id::Pawnio {
        remove_old_pawnio(&shelter, say)?;
    }
    let path = copy.to_string_lossy();
    let (program, args) = if s.file.ends_with(".msi") {
        let msiexec = folders::windows().map(|w| w.join(r"System32\msiexec.exe")).unwrap_or("msiexec.exe".into());
        (msiexec, vec!["/i", &path, "/qn", "/norestart"])
    } else {
        (copy.clone(), s.args.to_vec())
    };
    let since = Instant::now();
    loop {
        let code = wait(&program, &args, &shelter)?;
        say(msg::comp_log_code(s.file, code_text(code)));
        match code {
            0 => return Ok(false),
            c if RESTART_NEEDED.contains(&c) => return Ok(true),
            c if s.fine.contains(&c) => return Ok(false),
            REFUSED => return Err(ApiError { code: "canceled", message: msg::comp_refused() }),
            BUSY if since.elapsed() < Duration::from_secs(120) => std::thread::sleep(Duration::from_secs(5)),
            BUSY => return Err(ApiError { code: "canceled", message: msg::comp_busy() }),
            c => return Err(ApiError::new(msg::comp_code(code_text(c)))),
        }
    }
}

/// The driver before 2.1 doesn't update itself: it has to leave first.
fn remove_old_pawnio(shelter: &Shelter, say: &mut dyn FnMut(Text)) -> Res<()> {
    let Some(old) = pawnio_version().filter(|v| newer(FIRST_PAWNIO, v)) else { return Ok(()) };
    let exe = pawnio_folder().map(|f| f.join("uninstall.exe"));
    // Only from where a program without Administrator can't write.
    let safe = |p: &PathBuf| folders::program_files().is_some_and(|f| p.starts_with(f)) && p.is_file();
    let Some(exe) = exe.filter(safe) else { return Ok(()) };
    let code = wait(&exe, &["-uninstall", "-silent"], shelter)?;
    say(msg::comp_log_removed(format!("PawnIO {old}"), code_text(code)));
    Ok(())
}

/// Runs without a window and waits for the exit code. The temporary files stay in the same protected folder.
fn wait(program: &Path, args: &[&str], shelter: &Shelter) -> Res<i32> {
    let mut c = Command::new(program);
    c.args(args).current_dir(&shelter.0).creation_flags(CREATE_NO_WINDOW);
    if is_elevated() {
        c.env("TEMP", &shelter.0).env("TMP", &shelter.0);
    }
    let mut child = c.spawn()?;
    let since = Instant::now();
    loop {
        if let Some(s) = child.try_wait()? {
            return Ok(s.code().unwrap_or(-1));
        }
        if since.elapsed() > PATIENCE {
            let _ = child.kill();
            let name = program.file_name().unwrap_or_default().to_string_lossy().into_owned();
            return Err(ApiError::new(msg::win_no_answer(name, PATIENCE.as_secs())));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Small codes in decimal and Windows errors in hexadecimal, as their documentation shows them.
fn code_text(code: i32) -> String {
    if (0..0x10000).contains(&code) {
        code.to_string()
    } else {
        format!("0x{:08X}", code as u32)
    }
}

/// The Windows package manager. As Administrator, only the real file counts: the usual shortcut lives in a folder that
/// any program can change.
pub fn winget() -> Option<PathBuf> {
    if !is_elevated() {
        let alias = folders::local()?.join(r"Microsoft\WindowsApps\winget.exe");
        // The shortcut is a special file, without content.
        return std::fs::symlink_metadata(&alias).is_ok().then_some(alias);
    }
    let apps = std::fs::read_dir(folders::program_files()?.join("WindowsApps")).ok()?;
    let mut found: Vec<(Vec<u32>, PathBuf)> = apps
        .filter_map(|e| {
            let e = e.ok()?;
            let name = e.file_name().into_string().ok()?;
            let version = name.strip_prefix("Microsoft.DesktopAppInstaller_")?.strip_suffix("_x64__8wekyb3d8bbwe")?;
            let exe = e.path().join("winget.exe");
            exe.is_file().then(|| (crate::core::fmt::version(version), exe))
        })
        .collect();
    found.sort();
    found.pop().map(|f| f.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::temp_dir;

    #[test]
    fn the_elevated_copy_knows_only_the_catalog() {
        assert_eq!(main(&[]), 2);
        // Without Administrator it doesn't even start, and in Wine and on the CI the pipe doesn't exist.
        assert_ne!(main(&["x".into(), "y".into(), "z".into()]), 0);
        assert!(serde_json::from_str::<Vec<Wanted>>(r#"[{"id":"calc","newer":false}]"#).is_err());
        assert!(!wanted(&(Id::Openrgb, known(Id::Openrgb)[0].clone())).newer);
        // A hash that came from outside isn't used: only the fact that there is a newer file.
        assert!(wanted(&(Id::Openrgb, Proof::sha256(&"a".repeat(64)))).newer);
        assert_eq!(Wanted { id: Id::Vcredist, newer: true }.proofs(), known(Id::Vcredist));
    }

    /// The two sides in this process, without Windows prompts or installers.
    fn conversation(stop_at: Option<Id>) -> (Vec<Report>, usize) {
        let list = [Id::Pawnio, Id::Vcredist, Id::Openrgb].map(|id| Wanted { id, newer: false });
        let (tx, rx) = mpsc::channel();
        let mut got = vec![];
        talk(
            &mut |r| {
                let stop = matches!(&r, Report::Start { id } if Some(*id) == stop_at);
                got.push(r);
                // Gives the other side time to ask about the next one.
                !stop
            },
            |name| {
                let file = OpenOptions::new().read(true).write(true).open(name).unwrap();
                std::thread::spawn(move || {
                    let mut ran = 0;
                    serve(file, &list, &mut |w, say| {
                        ran += 1;
                        say(msg::comp_log_code("x.exe", "0"));
                        std::thread::sleep(Duration::from_millis(300));
                        if w.id == Id::Vcredist {
                            return Err(ApiError::new(msg::comp_busy()));
                        }
                        Ok(Outcome { restart: w.id == Id::Openrgb, ours: true })
                    });
                    tx.send(ran).unwrap();
                });
                // The process of the other side is this one.
                Ok(Handle(unsafe { windows::Win32::System::Threading::GetCurrentProcess() }))
            },
        )
        .unwrap();
        (got, rx.recv().unwrap())
    }

    #[test]
    fn everything_that_happens_on_the_other_side_arrives() {
        let (got, ran) = conversation(None);
        assert_eq!(ran, 3);
        assert_eq!(got.len(), 10, "{got:?}");
        assert_eq!(got[0], Report::Ready);
        // The message arrives as a message, to be shown in the language of the app.
        assert_eq!(got[2], Report::Say { id: Id::Pawnio, text: msg::comp_log_code("x.exe", "0") });
        let refused = Report::End { id: Id::Vcredist, restart: false, ours: false, error: Some(msg::comp_busy()) };
        assert_eq!(got[6], refused);
        assert_eq!(got[9], Report::End { id: Id::Openrgb, restart: true, ours: true, error: None });
    }

    #[test]
    fn a_stop_counts_before_the_next_one() {
        let (got, ran) = conversation(Some(Id::Pawnio));
        assert_eq!(ran, 1, "{got:?}");
    }

    #[test]
    fn a_refusal_ends_at_once() {
        let e = talk(&mut |_| true, |_| Err(ApiError::new(msg::elevation_cancelled()))).unwrap_err();
        assert_eq!(e.message, msg::elevation_cancelled());
    }

    #[test]
    fn a_copy_that_dies_without_a_word_does_not_hang() {
        let t = Instant::now();
        let dead = |_: &str| {
            let mut c = Command::new("cmd.exe").args(["/c", "exit"]).creation_flags(CREATE_NO_WINDOW).spawn()?;
            c.wait()?;
            Ok(Handle(HANDLE(std::os::windows::io::IntoRawHandle::into_raw_handle(c))))
        };
        talk(&mut |_| panic!("nobody spoke"), dead).unwrap();
        assert!(t.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn the_protected_folder_leaves_with_what_is_inside() {
        let dir = temp_dir("shelter").join("a");
        // The owner keeps the access: the test needs to delete it without Administrator.
        let rights = "D:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;FA;;;OW)";
        let s = Shelter::with(dir.clone(), rights).unwrap();
        std::fs::write(s.0.join("x"), b"1").unwrap();
        assert!(Shelter::with(dir.clone(), rights).is_err(), "it accepted a folder that already existed");
        drop(s);
        assert!(!dir.exists());
        assert!(Shelter::with(dir, "nonsense").is_err());
    }

    #[test]
    fn exit_codes_are_shown_as_documented() {
        assert_eq!((code_text(1603), code_text(-2147024891)), ("1603".into(), "0x80070005".into()));
    }
}
