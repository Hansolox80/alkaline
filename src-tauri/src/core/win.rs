//! Win32 utilities with safe ownership of handles.

use super::error::{denied_code, ApiError, Res};
use crate::i18n::{msg, Text};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Globalization::{MultiByteToWideChar, CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::SystemInformation::{
    GetPhysicallyInstalledSystemMemory, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Kernel handle that closes by itself.
#[derive(Debug)]
pub struct Handle(pub HANDLE);

// SAFETY: kernel handles can be used from any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Handle {
    pub fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Runs what a callback of Windows needs. A panic can't cross Windows' own code: it would end the whole app. The failure
/// goes to the log, and only this call is lost.
pub fn guarded(f: impl FnOnce()) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
}

/// Fills the buffer with bytes from the cryptographic generator of Windows.
pub fn random(buf: &mut [u8]) -> Res<()> {
    unsafe { BCryptGenRandom(None, buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok()?;
    Ok(())
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// # Safety
///
/// `p` must be null or point to a zero-terminated UTF-16 string.
pub unsafe fn pwstr(p: PWSTR) -> String {
    if p.is_null() {
        String::new()
    } else {
        String::from_utf16_lossy(p.as_wide())
    }
}

/// Turns a POD struct into bytes for APIs that take buffers.
pub fn bytes_of<T: Copy>(v: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
}

/// Reads a POD struct from a buffer without requiring alignment.
pub fn read_pod<T: Copy>(buf: &[u8], offset: usize) -> Option<T> {
    let end = offset.checked_add(std::mem::size_of::<T>())?;
    if end > buf.len() {
        return None;
    }
    Some(unsafe { std::ptr::read_unaligned(buf.as_ptr().add(offset) as *const T) })
}

/// Synchronous DeviceIoControl; returns how many bytes were written to `out`.
pub fn ioctl(h: &Handle, code: u32, input: &[u8], out: &mut [u8]) -> windows::core::Result<usize> {
    let mut n = 0;
    unsafe {
        DeviceIoControl(
            h.raw(),
            code,
            (!input.is_empty()).then_some(input.as_ptr() as *const _),
            input.len() as u32,
            (!out.is_empty()).then_some(out.as_mut_ptr() as *mut _),
            out.len() as u32,
            Some(&mut n),
            None,
        )?;
    }
    Ok(n as usize)
}

/// Number of the day in the local time zone. The difference between two of them counts calendar days, not blocks of 24
/// h.
pub fn local_day(ms: u64) -> i64 {
    use windows::Win32::System::Time::{GetDynamicTimeZoneInformation, DYNAMIC_TIME_ZONE_INFORMATION};
    let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
    let summer = unsafe { GetDynamicTimeZoneInformation(&mut z) } == 2;
    let bias = z.Bias + if summer { z.DaylightBias } else { z.StandardBias };
    (ms as i64 / 60_000 - bias as i64).div_euclid(1440)
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn uptime_ms() -> u64 {
    unsafe { GetTickCount64() }
}

/// Time since the last key or movement of the mouse, in any program.
pub fn idle_for() -> Duration {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if !unsafe { GetLastInputInfo(&mut last) }.as_bool() {
        return Duration::ZERO;
    }
    // Windows counts it in 32 bits, which start over every 49 days.
    Duration::from_millis((uptime_ms() as u32).wrapping_sub(last.dwTime) as u64)
}

pub fn boot_time_ms() -> u64 {
    now_ms().saturating_sub(uptime_ms())
}

/// Identifies the current startup: changes every time Windows restarts.
pub fn boot_id() -> u64 {
    use super::reg::{read_u32, Hive};
    const KEY: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management\PrefetchParameters";
    // Without the Windows counter, the minute in which it started will do.
    read_u32(Hive::Hklm, KEY, "BootId").map_or_else(|| boot_time_ms() / 60_000, u64::from)
}

pub fn qpc() -> i64 {
    let mut v = 0;
    unsafe {
        let _ = QueryPerformanceCounter(&mut v);
    }
    v
}

pub fn qpc_freq() -> i64 {
    static F: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *F.get_or_init(|| {
        let mut v = 0;
        unsafe {
            let _ = QueryPerformanceFrequency(&mut v);
        }
        v.max(1)
    })
}

pub fn decode_oem(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    unsafe {
        let n = MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, None);
        let mut buf = vec![0u16; n.max(0) as usize];
        MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, Some(&mut buf));
        String::from_utf16_lossy(&buf)
    }
}

/// A tool of Windows by its full path. By the name alone, a file with the same name next to alkaline would run instead of
/// it, and with the same permissions.
pub fn system_exe(name: &str) -> String {
    let dir = super::folders::windows().unwrap_or_else(|| r"C:\Windows".into());
    dir.join("System32").join(name).to_string_lossy().into_owned()
}

/// Runs a Windows utility without opening a console window, with a time limit.
pub fn run_hidden(program: &str, args: &[&str], timeout: Duration) -> Res<String> {
    let (code, said) = run_code(program, args, timeout)?;
    if code == 0 {
        return Ok(said);
    }
    let msg = said.trim();
    let denied = code == 5 || msg.contains("cesso negado") || msg.contains("Access is denied");
    Err(ApiError { code: if denied { denied_code() } else { "error" }, message: msg::error_context(program, msg) })
}

/// The same, with the exit code. The text is what it answered or, in a failure, the reason that it gave.
pub fn run_code(program: &str, args: &[&str], timeout: Duration) -> Res<(i32, String)> {
    let mut child = Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| ApiError::from(e).context(Text::plain(program)))?;
    fn drain(mut r: impl std::io::Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut v = Vec::new();
            let _ = r.read_to_end(&mut v);
            v
        })
    }
    let to = drain(child.stdout.take().expect("redirected stdout"));
    let te = drain(child.stderr.take().expect("redirected stderr"));
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ApiError::new(msg::win_no_answer(program, timeout.as_secs())));
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    let stdout = decode_oem(&to.join().unwrap_or_default());
    let stderr = decode_oem(&te.join().unwrap_or_default());
    let failed = !status.success() && !stderr.trim().is_empty();
    Ok((status.code().unwrap_or(-1), if failed { stderr } else { stdout }))
}

/// Opens a file, folder or URL in the default program.
pub fn shell_open(target: &str) -> Res<()> {
    shell_run(target, "")
}

/// The same, with arguments. A program starts in its own folder, as it does from Explorer.
pub fn shell_run(target: &str, args: &str) -> Res<()> {
    #[cfg(test)]
    crate::core::pretend::stop("it would open another program");
    let dir = std::path::Path::new(target).parent().filter(|_| target.to_lowercase().ends_with(".exe"));
    let dir = dir.map(|d| wide(&d.to_string_lossy()));
    let (op, t, args) = (wide("open"), wide(target), wide(args));
    let r = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(op.as_ptr()),
            PCWSTR(t.as_ptr()),
            PCWSTR(args.as_ptr()),
            dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            SW_SHOWNORMAL,
        )
    };
    if r.0 as isize > 32 {
        Ok(())
    } else {
        Err(ApiError::new(msg::win_open_failed(target)))
    }
}

/// Text stored as a reference to a resource: `@{Package?ms-resource://...}` or `@file.dll,-100`. Ordinary text comes
/// back unchanged.
pub fn resource_text(s: &str) -> Option<String> {
    use windows::Win32::UI::Shell::SHLoadIndirectString;
    if !s.starts_with('@') {
        return Some(s.trim().to_string()).filter(|s| !s.is_empty());
    }
    let src = wide(s);
    let mut buf = [0u16; 512];
    unsafe { SHLoadIndirectString(PCWSTR(src.as_ptr()), &mut buf, None).ok()? };
    Some(from_wide(&buf).trim().to_string()).filter(|s| !s.is_empty())
}

/// "Name_hash" of a Microsoft Store package, from the name and publisher that it declares. The hash is the first 64
/// bits of the SHA-256 of the publisher in UTF-16, written in base 32.
pub fn package_family(name: &str, publisher: &str) -> Option<String> {
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    const DIGITS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
    let text: Vec<u8> = publisher.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut hash = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, &text, &mut hash).ok().ok()? };
    // 13 digits of 5 bits cover 65: the last one gets a zero on the right.
    let bits = u128::from(u64::from_be_bytes(hash[..8].try_into().ok()?)) << 1;
    let id: String = (0..13).map(|i| DIGITS[(bits >> (60 - 5 * i)) as usize & 31] as char).collect();
    Some(format!("{name}_{id}"))
}

/// Shows a file selected in Explorer (or opens the folder).
pub fn reveal(path: &std::path::Path) -> Res<()> {
    if path.is_dir() {
        return shell_open(&path.to_string_lossy());
    }
    if !path.exists() {
        return Err(ApiError::new(msg::win_file_gone()));
    }
    Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn()?;
    Ok(())
}

#[derive(Clone, Debug, Default)]
pub struct ProcEntry {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
}

fn memory_status() -> MEMORYSTATUSEX {
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe {
        let _ = GlobalMemoryStatusEx(&mut m);
    }
    m
}

/// Total and free physical memory, in bytes.
pub fn memory() -> (u64, u64) {
    let m = memory_status();
    (m.ullTotalPhys, m.ullAvailPhys)
}

/// What is plugged into the motherboard, in bytes. It's more than the total of [`memory`]: the BIOS sets a part aside for the
/// devices, mostly for the integrated graphics.
pub fn installed_memory() -> Option<u64> {
    let mut kb = 0;
    unsafe { GetPhysicallyInstalledSystemMemory(&mut kb) }.ok()?;
    Some(kb * 1024)
}

/// Memory promised to the open programs and the most that Windows can promise (RAM plus page file), in bytes.
pub fn commit() -> Option<(u64, u64)> {
    let m = memory_status();
    let promised = m.ullTotalPageFile.checked_sub(m.ullAvailPageFile)?;
    (m.ullTotalPageFile > 0).then_some((promised, m.ullTotalPageFile))
}

/// Is the content of this file only in the cloud, as OneDrive does? Reading it would download all of it.
pub fn only_in_cloud(path: &std::path::Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::metadata(path).is_ok_and(|m| is_far(m.file_attributes()))
}

fn is_far(attributes: u32) -> bool {
    let far = FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    attributes & far.0 != 0
}

/// Bytes free for this account on the drive of a file, which may not exist yet.
pub fn free_space(path: &std::path::Path) -> Option<u64> {
    Some(space(path)?.0)
}

/// Total size of the drive of this path.
pub fn drive_size(path: &std::path::Path) -> Option<u64> {
    Some(space(path)?.1)
}

fn space(path: &std::path::Path) -> Option<(u64, u64)> {
    let folder = path.ancestors().find(|p| p.is_dir())?;
    let (folder, mut free, mut total) = (wide(&folder.to_string_lossy()), 0, 0);
    unsafe { GetDiskFreeSpaceExW(PCWSTR(folder.as_ptr()), Some(&mut free), Some(&mut total), None) }.ok()?;
    Some((free, total))
}

/// Active logical processors as `(group, position)`. PCs with more than 64 threads have several groups.
pub fn processors() -> Vec<(u16, u8)> {
    use windows::Win32::System::Threading::{GetActiveProcessorCount, GetActiveProcessorGroupCount};
    unsafe {
        (0..GetActiveProcessorGroupCount())
            .flat_map(|g| (0..GetActiveProcessorCount(g) as u8).map(move |b| (g, b)))
            .collect()
    }
}

pub fn processes() -> Vec<ProcEntry> {
    let mut out = Vec::with_capacity(256);
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let snap = Handle(snap);
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap.raw(), &mut e).is_ok();
        while more {
            out.push(ProcEntry { pid: e.th32ProcessID, parent: e.th32ParentProcessID, name: from_wide(&e.szExeFile) });
            more = Process32NextW(snap.raw(), &mut e).is_ok();
        }
    }
    out
}

pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let h = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        QueryFullProcessImageNameW(h.raw(), PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// RAM that a process is occupying, in bytes, including the files that it reads as memory.
pub fn working_set(pid: u32) -> Option<u64> {
    use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let mut m = PROCESS_MEMORY_COUNTERS { cb: size, ..Default::default() };
    unsafe {
        let h = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        K32GetProcessMemoryInfo(h.raw(), &mut m, size).as_bool().then_some(m.WorkingSetSize as u64)
    }
}

/// Version data stored in an executable, driver or DLL.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct FileInfo {
    pub description: Option<String>,
    pub company: Option<String>,
    pub version: Option<String>,
}

pub fn file_info(path: &str) -> FileInfo {
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    let p = wide(path);
    let p = PCWSTR(p.as_ptr());
    unsafe {
        let size = GetFileVersionInfoSizeW(p, None);
        if size == 0 {
            return FileInfo::default();
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(p, None, size, buf.as_mut_ptr() as *mut _).is_err() {
            return FileInfo::default();
        }
        let query = |sub: &str| -> Option<(*const u16, u32)> {
            let (mut ptr, mut len) = (std::ptr::null_mut(), 0u32);
            let sub = wide(sub);
            let ok = VerQueryValueW(buf.as_ptr() as *const _, PCWSTR(sub.as_ptr()), &mut ptr, &mut len).as_bool();
            (ok && !ptr.is_null() && len > 0).then_some((ptr as *const u16, len))
        };
        // First language declared in the file; English as a fallback.
        let mut langs = vec![];
        if let Some((t, len)) = query(r"\VarFileInfo\Translation") {
            if len >= 4 {
                langs.push(format!("{:04x}{:04x}", *t, *t.add(1)));
            }
        }
        langs.extend(["040904b0".to_string(), "040904e4".to_string()]);
        let text = |name: &str| {
            langs.iter().find_map(|l| {
                let (t, len) = query(&format!(r"\StringFileInfo\{l}\{name}"))?;
                let s = from_wide(std::slice::from_raw_parts(t, len as usize)).trim().to_string();
                (!s.is_empty()).then_some(s)
            })
        };
        FileInfo { description: text("FileDescription"), company: text("CompanyName"), version: text("FileVersion") }
    }
}

pub fn kill_process(pid: u32) -> Res<()> {
    unsafe {
        let h = Handle(OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid)?);
        TerminateProcess(h.raw(), 1)?;
        WaitForSingleObject(h.raw(), 2000);
    }
    Ok(())
}

/// Waits for another process to end. Used when restarting elevated, to free the single instance.
pub fn wait_pid_exit(pid: u32, timeout: Duration) -> bool {
    let end = Instant::now() + timeout;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
            Ok(h) => {
                let h = Handle(h);
                return unsafe { WaitForSingleObject(h.raw(), left.as_millis() as u32) } == WAIT_OBJECT_0;
            }
            // An elevated process seen from a normal one: we can tell that it exists, but not wait for it.
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() && !left.is_zero() => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return e.code() != ERROR_ACCESS_DENIED.to_hresult(),
        }
    }
}

/// DLL of Windows or of a driver, searched only in System32 and never next to the app.
pub fn system_dll(name: &str) -> Option<libloading::os::windows::Library> {
    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
    unsafe { libloading::os::windows::Library::load_with_flags(name, LOAD_LIBRARY_SEARCH_SYSTEM32).ok() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_there_and_back() {
        assert_eq!(from_wide(&wide("Café, naïve")), "Café, naïve");
        assert_eq!(from_wide(&[65, 0, 66]), "A");
    }

    /// The way that costs 100 times more, to be sure that the numbers are the same.
    #[test]
    fn memory_promised_to_the_programs() {
        use windows::Win32::System::ProcessStatus::{K32GetPerformanceInfo, PERFORMANCE_INFORMATION};
        let size = std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32;
        let mut p = PERFORMANCE_INFORMATION { cb: size, ..Default::default() };
        assert!(unsafe { K32GetPerformanceInfo(&mut p, size) }.as_bool());
        let (now, most) = commit().unwrap();
        let near = |bytes: u64, pages: usize| bytes.abs_diff(pages as u64 * p.PageSize as u64) < 256 << 20;
        assert!(near(now, p.CommitTotal) && near(most, p.CommitLimit), "{now} {most} {p:?}");
    }

    #[test]
    fn knows_the_free_space_even_for_a_file_that_does_not_exist_yet() {
        let there = free_space(&std::env::temp_dir()).unwrap();
        assert!(there > 0);
        assert!(free_space(&std::env::temp_dir().join(r"nothing\here\yet.bin")).is_some());
        assert_eq!(free_space(std::path::Path::new(r"no-such-drive")), None);
    }

    #[test]
    fn a_file_kept_on_the_device_isnt_in_the_cloud() {
        // Archive, sparse, link, offline, not pinned and recall on data access: how OneDrive marks a file that isn't here.
        assert!(is_far(0x0050_1620));
        // Archive, link and pinned: "Always keep on this device".
        assert!(!is_far(0x0008_0420) && !is_far(0x20) && !is_far(0));
    }

    #[test]
    fn read_pod_respects_the_limits() {
        let b = [1u8, 0, 0, 0, 2];
        assert_eq!(read_pod::<u32>(&b, 0), Some(1));
        assert_eq!(read_pod::<u32>(&b, 2), None);
        assert_eq!(read_pod::<u32>(&b, usize::MAX), None);
    }

    #[test]
    fn lists_its_own_process() {
        let me = std::process::id();
        assert!(processes().iter().any(|p| p.pid == me));
        assert!(process_path(me).is_some());
    }

    #[test]
    fn hidden_command_captures_output_and_deadline() {
        let s = run_hidden("cmd.exe", &["/c", "echo hi"], Duration::from_secs(10)).unwrap();
        assert_eq!(s.trim(), "hi");
        assert!(run_hidden("does-not-exist.exe", &[], Duration::from_secs(1)).is_err());
    }
}
