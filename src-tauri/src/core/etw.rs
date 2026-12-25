//! Real-time consumption of Windows events (ETW). Requires Administrator.
//!
//! Each session has a fixed name: if the app crashes, the next run ends the orphan session before creating the new one.

use super::error::{ApiError, Res};
use super::win::{guarded, read_pod, wide};
use crate::i18n::Key;
use std::ffi::c_void;
use std::thread::JoinHandle;
use windows::core::{GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Diagnostics::Etw::*;

pub struct Provider {
    pub guid: GUID,
    pub keywords: u64,
    pub level: u8,
    /// Empty = every event. The filter runs in the kernel, which makes it much cheaper.
    pub ids: &'static [u16],
}

pub struct Event<'a> {
    pub provider: GUID,
    pub id: u16,
    pub opcode: u8,
    pub pid: u32,
    /// Moment in QPC units.
    pub qpc: i64,
    pub cpu: u16,
    /// The event came from a 32-bit program: pointers have 4 bytes.
    pub is_32bit: bool,
    pub data: &'a [u8],
}

impl Event<'_> {
    pub fn read<T: Copy>(&self, offset: usize) -> Option<T> {
        read_pod(self.data, offset)
    }
}

/// `EVENT_TRACE_USE_MS_FLUSH_TIMER`, missing from the `windows` crate: makes `FlushTimer` count in milliseconds.
const USE_MS_FLUSH_TIMER: u32 = 0x10;

type Sink = Box<dyn FnMut(&Event) + Send>;

pub struct Session {
    name: Vec<u16>,
    trace: PROCESSTRACE_HANDLE,
    thread: Option<JoinHandle<()>>,
}

/// `EVENT_TRACE_PROPERTIES` followed by the space where Windows copies the session name.
#[repr(C)]
struct Props {
    p: EVENT_TRACE_PROPERTIES,
    name: [u16; 128],
}

fn props() -> Box<Props> {
    let mut b = Box::new(Props { p: Default::default(), name: [0; 128] });
    b.p.Wnode.BufferSize = std::mem::size_of::<Props>() as u32;
    b.p.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    // 1 = timestamps in QPC
    b.p.Wnode.ClientContext = 1;
    b.p.LoggerNameOffset = std::mem::size_of::<EVENT_TRACE_PROPERTIES>() as u32;
    b
}

fn check(e: WIN32_ERROR) -> Res<()> {
    match e {
        ERROR_SUCCESS => Ok(()),
        ERROR_ACCESS_DENIED => Err(ApiError::denied(Key::etw_what)),
        _ => Err(windows::core::Error::from(e).into()),
    }
}

unsafe fn stop(name: &[u16]) {
    let _ =
        ControlTraceW(CONTROLTRACE_HANDLE::default(), PCWSTR(name.as_ptr()), &mut props().p, EVENT_TRACE_CONTROL_STOP);
}

unsafe extern "system" fn callback(rec: *mut EVENT_RECORD) {
    let Some(r) = rec.as_ref() else { return };
    let Some(sink) = (r.UserContext as *mut Sink).as_mut() else {
        return;
    };
    let data = if r.UserData.is_null() {
        &[]
    } else {
        std::slice::from_raw_parts(r.UserData as *const u8, r.UserDataLength as usize)
    };
    let event = Event {
        provider: r.EventHeader.ProviderId,
        id: r.EventHeader.EventDescriptor.Id,
        opcode: r.EventHeader.EventDescriptor.Opcode,
        pid: r.EventHeader.ProcessId,
        qpc: r.EventHeader.TimeStamp,
        cpu: r.BufferContext.Anonymous.ProcessorIndex,
        is_32bit: r.EventHeader.Flags as u32 & EVENT_HEADER_FLAG_32_BIT_HEADER != 0,
        data,
    };
    guarded(|| sink(&event));
}

impl Session {
    /// Session with modern providers (DXGI, kernel network...).
    pub fn start(name: &str, providers: &[Provider], sink: impl FnMut(&Event) + Send + 'static) -> Res<Self> {
        Self::open(name, providers, None, sink)
    }

    /// Like [`Session::start`], but delivers the events within a fraction of a second.
    pub fn live(name: &str, providers: &[Provider], sink: impl FnMut(&Event) + Send + 'static) -> Res<Self> {
        Self::open(name, providers, Some(150), sink)
    }

    fn open(
        name: &str,
        providers: &[Provider],
        flush_ms: Option<u32>,
        sink: impl FnMut(&Event) + Send + 'static,
    ) -> Res<Self> {
        unsafe {
            let (name, handle) = match flush_ms {
                // Old versions of Windows 10 refuse the timer in milliseconds: falls back to the minimum of 1 s.
                Some(ms) => Self::create(name, 0, 0, Some(ms)).or_else(|e| match e.code {
                    "requires_admin" => Err(e),
                    _ => Self::create(name, 0, 0, None),
                })?,
                None => Self::create(name, 0, 0, None)?,
            };
            for p in providers {
                if let Err(e) = enable(handle, p) {
                    stop(&name);
                    return Err(e);
                }
            }
            Self::consume(name, Box::new(sink))
        }
    }

    /// Session with classic kernel events (DPC, ISR). Uses a private system session, without competing with other tools
    /// for the "NT Kernel Logger".
    pub fn kernel(name: &str, flags: EVENT_TRACE_FLAG, sink: impl FnMut(&Event) + Send + 'static) -> Res<Self> {
        unsafe {
            let (name, _) = Self::create(name, EVENT_TRACE_SYSTEM_LOGGER_MODE, flags.0, None)?;
            Self::consume(name, Box::new(sink))
        }
    }

    unsafe fn create(name: &str, mode: u32, flags: u32, flush_ms: Option<u32>) -> Res<(Vec<u16>, CONTROLTRACE_HANDLE)> {
        let name = wide(&format!("alkaline-{name}"));
        stop(&name);
        let mut p = props();
        p.p.BufferSize = 64;
        p.p.MinimumBuffers = 8;
        p.p.MaximumBuffers = 64;
        p.p.FlushTimer = flush_ms.unwrap_or(1);
        let unit = if flush_ms.is_some() { USE_MS_FLUSH_TIMER } else { 0 };
        p.p.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | mode | unit;
        p.p.EnableFlags = EVENT_TRACE_FLAG(flags);
        let mut h = CONTROLTRACE_HANDLE::default();
        check(StartTraceW(&mut h, PCWSTR(name.as_ptr()), &mut p.p))?;
        Ok((name, h))
    }

    unsafe fn consume(mut name: Vec<u16>, sink: Sink) -> Res<Self> {
        let ctx = Box::into_raw(Box::new(sink));
        let mut log = EVENT_TRACE_LOGFILEW { LoggerName: PWSTR(name.as_mut_ptr()), ..Default::default() };
        log.Anonymous1.ProcessTraceMode =
            PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD | PROCESS_TRACE_MODE_RAW_TIMESTAMP;
        log.Anonymous2.EventRecordCallback = Some(callback);
        log.Context = ctx as *mut c_void;
        let trace = OpenTraceW(&mut log);
        // INVALID_PROCESSTRACE_HANDLE
        if trace.Value == u64::MAX || trace.Value == 0 {
            let e = windows::core::Error::from_thread();
            drop(Box::from_raw(ctx));
            stop(&name);
            return Err(e.into());
        }
        let ctx = ctx as usize;
        let thread = std::thread::Builder::new().name("etw".into()).spawn(move || {
            let _ = ProcessTrace(&[trace], None, None);
            // Once `ProcessTrace` returns, no new call happens.
            drop(Box::from_raw(ctx as *mut Sink));
        });
        match thread {
            Ok(t) => Ok(Self { name, trace, thread: Some(t) }),
            Err(e) => {
                // The session belongs to Windows: without this it would go on after the app exits.
                stop(&name);
                let _ = CloseTrace(trace);
                drop(Box::from_raw(ctx as *mut Sink));
                Err(e.into())
            }
        }
    }
}

unsafe fn enable(h: CONTROLTRACE_HANDLE, p: &Provider) -> Res<()> {
    // EVENT_FILTER_EVENT_ID: { FilterIn: u8, Reserved: u8, Count: u16, Events[]: u16 }
    let mut ids: Vec<u16> = vec![1, p.ids.len() as u16];
    ids.extend(p.ids);
    let mut filter = EVENT_FILTER_DESCRIPTOR {
        Ptr: ids.as_ptr() as u64,
        Size: (ids.len() * 2) as u32,
        Type: EVENT_FILTER_TYPE_EVENT_ID,
    };
    let params = ENABLE_TRACE_PARAMETERS {
        Version: ENABLE_TRACE_PARAMETERS_VERSION_2,
        EnableFilterDesc: &mut filter,
        FilterDescCount: 1,
        ..Default::default()
    };
    check(EnableTraceEx2(
        h,
        &p.guid,
        EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
        p.level,
        p.keywords,
        0,
        0,
        (!p.ids.is_empty()).then_some(&params as *const _),
    ))
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            stop(&self.name);
            let _ = CloseTrace(self.trace);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
