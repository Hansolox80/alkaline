//! Programs that alkaline opens in the background: without a window, with what they print at hand, and never left behind
//! when the app closes or crashes.

use super::cmdline::quote;
use super::win::{wide, Handle, CREATE_NO_WINDOW};
use super::{elevation, Res};
use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{FromRawHandle, IntoRawHandle, OwnedHandle};
use std::path::Path;
use std::time::Duration;
use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{SetHandleInformation, GENERIC_ALL, HANDLE, HANDLE_FLAG_INHERIT, WAIT_TIMEOUT};
use windows::Win32::Security::*;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::SystemServices::SE_GROUP_INTEGRITY;
use windows::Win32::System::Threading::*;

/// Everything inside it ends when the last handle closes.
pub fn kill_on_close_job() -> Res<Handle> {
    unsafe {
        let job = Handle(CreateJobObjectW(None, None)?);
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job.raw(),
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of_val(&info) as u32,
        )?;
        Ok(job)
    }
}

/// Ends together with this value.
pub struct Child {
    process: Handle,
    job: Handle,
    pid: u32,
}

// SAFETY: they are handles of the process, valid in any thread.
unsafe impl Send for Child {}
unsafe impl Sync for Child {}

impl Child {
    /// `vars` = environment variables besides those of the app. `on_line` receives, on a thread of its own, each line that
    /// the program prints.
    pub fn start(
        exe: &Path,
        args: &[String],
        vars: &[(&str, &str)],
        mut on_line: impl FnMut(String) + Send + 'static,
    ) -> Res<Self> {
        let job = kill_on_close_job()?;
        // Without the Administrator rights of the app: these programs read files that come from the internet.
        let token = if elevation::is_elevated() { plain_token() } else { None };
        let (process, pid, output) = unsafe { spawn(exe, args, vars, token.as_ref(), &job)? };
        std::thread::Builder::new().name("child-output".into()).spawn(move || {
            let mut r = BufReader::new(output);
            let mut line = vec![];
            while r.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
                on_line(String::from_utf8_lossy(&line).trim_end().to_string());
                line.clear();
            }
        })?;
        Ok(Self { process, job, pid })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn is_running(&self) -> bool {
        !self.wait(Duration::ZERO)
    }

    /// Waits for the end. `false` = it's still open.
    pub fn wait(&self, limit: Duration) -> bool {
        unsafe { WaitForSingleObject(self.process.raw(), limit.as_millis() as u32) != WAIT_TIMEOUT }
    }

    /// `None` while it's open.
    pub fn exit_code(&self) -> Option<u32> {
        let mut code = 0;
        (!self.is_running() && unsafe { GetExitCodeProcess(self.process.raw(), &mut code) }.is_ok()).then_some(code)
    }

    /// Ends the program and the ones it opened.
    pub fn stop(&self) {
        unsafe {
            let _ = TerminateJobObject(self.job.raw(), 1);
        }
        self.wait(Duration::from_secs(5));
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The program starts paused, so that it's already in the job when it runs its first instruction.
unsafe fn spawn(
    exe: &Path,
    args: &[String],
    vars: &[(&str, &str)],
    token: Option<&Handle>,
    job: &Handle,
) -> Res<(Handle, u32, std::fs::File)> {
    let inherit = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        bInheritHandle: BOOL(1),
        ..Default::default()
    };
    let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
    CreatePipe(&mut read, &mut write, Some(&inherit), 0)?;
    let output = std::fs::File::from(OwnedHandle::from_raw_handle(read.0));
    let write = Handle(write);
    SetHandleInformation(read, HANDLE_FLAG_INHERIT.0, Default::default())?;
    let nothing = Handle(HANDLE(std::fs::File::open("NUL")?.into_raw_handle()));
    SetHandleInformation(nothing.raw(), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)?;

    // Only these two handles are inherited, and not whatever else is open in the app at this moment.
    let shared = [nothing.raw(), write.raw()];
    let mut size = 0;
    let _ = InitializeProcThreadAttributeList(None, 1, None, &mut size);
    let mut room = vec![0usize; size.div_ceil(std::mem::size_of::<usize>())];
    let list = LPPROC_THREAD_ATTRIBUTE_LIST(room.as_mut_ptr().cast());
    InitializeProcThreadAttributeList(Some(list), 1, None, &mut size)?;
    struct List(LPPROC_THREAD_ATTRIBUTE_LIST);
    impl Drop for List {
        fn drop(&mut self) {
            unsafe { DeleteProcThreadAttributeList(self.0) };
        }
    }
    let list = List(list);
    UpdateProcThreadAttribute(
        list.0,
        0,
        PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
        Some(shared.as_ptr().cast()),
        std::mem::size_of_val(&shared),
        None,
        None,
    )?;

    let mut start = STARTUPINFOEXW { lpAttributeList: list.0, ..Default::default() };
    start.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    start.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    start.StartupInfo.hStdInput = nothing.raw();
    start.StartupInfo.hStdOutput = write.raw();
    start.StartupInfo.hStdError = write.raw();
    let line: Vec<String> =
        std::iter::once(quote(&exe.to_string_lossy())).chain(args.iter().map(|a| quote(a))).collect();
    let mut line = wide(&line.join(" "));
    let program = wide(&exe.to_string_lossy());
    let folder = wide(&exe.parent().unwrap_or(exe).to_string_lossy());
    let vars = variables(vars);
    let vars = Some(vars.as_ptr().cast());
    let flags = PROCESS_CREATION_FLAGS(CREATE_NO_WINDOW)
        | CREATE_SUSPENDED
        | CREATE_UNICODE_ENVIRONMENT
        | EXTENDED_STARTUPINFO_PRESENT;
    let mut info = PROCESS_INFORMATION::default();
    let (program, line, folder) = (PCWSTR(program.as_ptr()), Some(PWSTR(line.as_mut_ptr())), PCWSTR(folder.as_ptr()));
    let start = &start.StartupInfo;
    match token {
        Some(t) => {
            CreateProcessAsUserW(Some(t.raw()), program, line, None, None, true, flags, vars, folder, start, &mut info)?
        }
        None => CreateProcessW(program, line, None, None, true, flags, vars, folder, start, &mut info)?,
    }
    let (process, thread) = (Handle(info.hProcess), Handle(info.hThread));
    if let Err(e) = AssignProcessToJobObject(job.raw(), process.raw()) {
        let _ = TerminateProcess(process.raw(), 1);
        return Err(e.into());
    }
    ResumeThread(thread.raw());
    Ok((process, info.dwProcessId, output))
}

/// The variables of the app and these others, in the format of `CreateProcessW`: sorted by name, and with a zero after each
/// one and after the last.
fn variables(theirs: &[(&str, &str)]) -> Vec<u16> {
    let ours = std::env::vars_os().filter(|(k, _)| !theirs.iter().any(|(name, _)| k.eq_ignore_ascii_case(name)));
    let mut all: Vec<(OsString, OsString)> = ours.chain(theirs.iter().map(|&(k, v)| (k.into(), v.into()))).collect();
    all.sort_by_key(|(k, _)| k.to_ascii_uppercase());
    let one = |(k, v): &(OsString, OsString)| -> Vec<u16> {
        k.encode_wide().chain([b'='.into()]).chain(v.encode_wide()).chain([0]).collect()
    };
    all.iter().flat_map(one).chain([0]).collect()
}

/// The rights that a program opened normally would have. `None` = Windows refused, and the program keeps those of the
/// app.
fn plain_token() -> Option<Handle> {
    /// Largest SID there is.
    const SID: usize = 68;
    unsafe {
        let mut own = HANDLE::default();
        let access = TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT;
        OpenProcessToken(GetCurrentProcess(), access, &mut own).ok()?;
        let own = Handle(own);
        let mut token = HANDLE::default();
        CreateRestrictedToken(own.raw(), LUA_TOKEN, None, None, None, &mut token).ok()?;
        let token = Handle(token);

        let known = |kind| {
            let (mut sid, mut n) = (vec![0u8; SID], SID as u32);
            CreateWellKnownSid(kind, None, Some(PSID(sid.as_mut_ptr().cast())), &mut n).ok()?;
            Some((sid, n))
        };
        let (mut medium, n) = known(WinMediumLabelSid)?;
        let label = TOKEN_MANDATORY_LABEL {
            Label: SID_AND_ATTRIBUTES { Sid: PSID(medium.as_mut_ptr().cast()), Attributes: SE_GROUP_INTEGRITY as u32 },
        };
        let size = std::mem::size_of_val(&label) as u32 + n;
        SetTokenInformation(token.raw(), TokenIntegrityLevel, &label as *const _ as *const _, size).ok()?;

        // What the program creates has to belong to the person: the Administrators group no longer counts for it.
        let mut user = [0usize; 32];
        let mut n = 0;
        let size = std::mem::size_of_val(&user) as u32;
        GetTokenInformation(own.raw(), TokenUser, Some(user.as_mut_ptr().cast()), size, &mut n).ok()?;
        let person = (*(user.as_ptr() as *const TOKEN_USER)).User.Sid;
        let owner = TOKEN_OWNER { Owner: person };
        let _ = SetTokenInformation(
            token.raw(),
            TokenOwner,
            &owner as *const _ as *const _,
            std::mem::size_of_val(&owner) as u32,
        );
        let (mut system, _) = known(WinLocalSystemSid)?;
        let mut acl = [0usize; 64];
        let list = acl.as_mut_ptr() as *mut ACL;
        InitializeAcl(list, std::mem::size_of_val(&acl) as u32, ACL_REVISION).ok()?;
        for sid in [person, PSID(system.as_mut_ptr().cast())] {
            AddAccessAllowedAce(list, ACL_REVISION, GENERIC_ALL.0, sid).ok()?;
        }
        let dacl = TOKEN_DEFAULT_DACL { DefaultDacl: list };
        let _ = SetTokenInformation(
            token.raw(),
            TokenDefaultDacl,
            &dacl as *const _ as *const _,
            std::mem::size_of_val(&dacl) as u32,
        );
        Some(token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{folders, until};
    use parking_lot::Mutex;
    use std::sync::Arc;

    fn cmd() -> std::path::PathBuf {
        folders::windows().unwrap().join(r"System32\cmd.exe")
    }

    fn run(token: Option<&Handle>, vars: &[(&str, &str)], script: &str) -> (Vec<String>, u32) {
        let job = kill_on_close_job().unwrap();
        let args = ["/d".to_string(), "/c".into(), script.into()];
        let (process, pid, output) = unsafe { spawn(&cmd(), &args, vars, token, &job).unwrap() };
        let c = Child { process, job, pid };
        let lines = BufReader::new(output).lines().map_while(Result::ok).map(|l| l.trim_end().to_string()).collect();
        assert!(c.wait(Duration::from_secs(20)));
        (lines, c.exit_code().unwrap())
    }

    #[test]
    fn reads_what_the_program_prints() {
        let lines: Arc<Mutex<Vec<String>>> = Arc::default();
        let l = lines.clone();
        let args = ["/d", "/c", "echo first&echo second 1>&2&exit 3"].map(String::from);
        let c = Child::start(&cmd(), &args, &[], move |s| l.lock().push(s)).unwrap();
        assert!(c.wait(Duration::from_secs(20)));
        assert_eq!(c.exit_code(), Some(3));
        assert!(until(20, || lines.lock().len() == 2), "{:?}", lines.lock());
        assert_eq!(lines.lock().iter().map(|s| s.trim()).collect::<Vec<_>>(), ["first", "second"]);
    }

    #[test]
    fn ends_together_with_its_owner() {
        let args = ["/d", "/c", "pause"].map(String::from);
        let c = Child::start(&cmd(), &args, &[], |_| {}).unwrap();
        let pid = c.pid();
        // `pause` has nobody to press a key: without input it may end by itself, and that is fine too.
        drop(c);
        assert!(until(20, || crate::core::win::process_path(pid).is_none()));
    }

    #[test]
    fn a_program_that_does_not_exist_is_an_error() {
        assert!(Child::start(Path::new(r"C:\no\such.exe"), &[], &[], |_| {}).is_err());
    }

    /// The same path taken in Full Mode, which works without being Administrator too.
    #[test]
    fn opens_a_program_without_the_rights_of_the_app() {
        let token = plain_token().expect("Windows gives the token to any process");
        assert_eq!(run(Some(&token), &[], "echo plain&exit 5"), (vec!["plain".to_string()], 5));
    }

    #[test]
    fn receives_the_variables_of_the_app_and_its_own() {
        std::env::set_var("ALKALINE_TEST_OLD", "of the app");
        let theirs = [("ALKALINE_TEST_NEW", "none"), ("Alkaline_Test_Old", "of the program")];
        let script = "echo %ALKALINE_TEST_NEW%&echo %ALKALINE_TEST_OLD%&echo %SystemRoot%";
        let root = std::env::var("SystemRoot").unwrap();
        for token in [None, plain_token()] {
            assert_eq!(run(token.as_ref(), &theirs, script).0, ["none", "of the program", &root]);
            assert_eq!(run(token.as_ref(), &[], "echo %ALKALINE_TEST_OLD%").0, ["of the app"]);
        }
    }
}
