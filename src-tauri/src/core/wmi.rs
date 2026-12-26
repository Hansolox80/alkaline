//! WMI on its own thread, with multithreaded COM and a deadline for each query.
//!
//! Third-party WMI providers may hang. When a query goes past its deadline, the thread is abandoned (it ends by itself
//! when the provider answers) and the next query uses another one.

use super::error::{ApiError, Res};
use crate::i18n::msg;
use parking_lot::Mutex;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;
use windows::core::{Interface, BSTR, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoInitializeSecurity, CoSetProxyBlanket, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Ole::{SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::*;
use windows::Win32::System::Wmi::*;

pub type Row = Map<String, Value>;

/// Tolerant reading: WMI returns uint64 as text and mixes types between manufacturers.
pub trait RowExt {
    fn text(&self, k: &str) -> Option<String>;
    fn num(&self, k: &str) -> Option<f64>;
    fn int(&self, k: &str) -> Option<u64>;
    fn flag(&self, k: &str) -> Option<bool>;
}

impl RowExt for Row {
    fn text(&self, k: &str) -> Option<String> {
        let s = match self.get(k)? {
            Value::String(s) => s.trim().to_string(),
            Value::Null => return None,
            v => v.to_string(),
        };
        (!s.is_empty()).then_some(s)
    }
    fn num(&self, k: &str) -> Option<f64> {
        match self.get(k)? {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
    fn int(&self, k: &str) -> Option<u64> {
        self.num(k).filter(|v| *v >= 0.0).map(|v| v as u64)
    }
    fn flag(&self, k: &str) -> Option<bool> {
        self.get(k)?.as_bool()
    }
}

#[derive(Clone, Debug)]
pub enum Arg {
    U32(u32),
    Str(String),
    Bool(bool),
}

type Job = Box<dyn FnOnce(&mut Session) + Send>;

#[derive(Default)]
pub struct Wmi {
    tx: Mutex<Option<Sender<Job>>>,
}

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(8);

impl Wmi {
    pub fn query(&self, ns: &str, wql: &str) -> Res<Vec<Row>> {
        self.query_t(ns, wql, DEFAULT_TIMEOUT)
    }

    pub fn query_t(&self, ns: &str, wql: &str, timeout: Duration) -> Res<Vec<Row>> {
        let (ns, wql) = (ns.to_string(), wql.to_string());
        self.run(timeout, move |s| s.query(&ns, &wql, timeout))
    }

    /// Calls a WMI method and returns the output parameters. Static methods use the name of the class as `path`.
    pub fn exec(&self, ns: &str, path: &str, class: &str, method: &str, args: Vec<(&str, Arg)>) -> Res<Row> {
        self.exec_t(ns, path, class, method, args, Duration::from_secs(60))
    }

    pub fn exec_t(
        &self,
        ns: &str,
        path: &str,
        class: &str,
        method: &str,
        args: Vec<(&str, Arg)>,
        timeout: Duration,
    ) -> Res<Row> {
        let (ns, path, class, method) = (ns.to_string(), path.to_string(), class.to_string(), method.to_string());
        let args: Vec<(String, Arg)> = args.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        self.run(timeout, move |s| s.exec(&ns, &path, &class, &method, &args))
    }

    fn run<T: Send + 'static>(
        &self,
        timeout: Duration,
        f: impl FnOnce(&mut Session) -> Res<T> + Send + 'static,
    ) -> Res<T> {
        let (rtx, rrx) = channel();
        let mut job: Job = Box::new(move |s| {
            let _ = rtx.send(f(s));
        });
        let mut guard = self.tx.lock();
        if let Some(tx) = guard.as_ref() {
            match tx.send(job) {
                Ok(()) => {
                    drop(guard);
                    return self.wait(&rrx, timeout);
                }
                Err(e) => job = e.0,
            }
        }
        let tx = spawn_worker()?;
        let _ = tx.send(job);
        *guard = Some(tx);
        drop(guard);
        self.wait(&rrx, timeout)
    }

    fn wait<T>(&self, rx: &std::sync::mpsc::Receiver<Res<T>>, timeout: Duration) -> Res<T> {
        match rx.recv_timeout(timeout + Duration::from_millis(500)) {
            Ok(r) => r,
            Err(_) => {
                *self.tx.lock() = None;
                Err(ApiError::new(msg::wmi_timeout()))
            }
        }
    }
}

fn spawn_worker() -> Res<Sender<Job>> {
    let (tx, rx) = channel::<Job>();
    std::thread::Builder::new().name("wmi".into()).spawn(move || unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
        // Fails if another part of the process has already set the security; the existing default will do.
        let _ = CoInitializeSecurity(
            None,
            -1,
            None,
            None,
            RPC_C_AUTHN_LEVEL_DEFAULT,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
            None,
        );
        let mut s = Session::default();
        for job in rx {
            job(&mut s);
        }
        drop(s);
        CoUninitialize();
    })?;
    Ok(tx)
}

#[derive(Default)]
struct Session {
    services: HashMap<String, IWbemServices>,
}

impl Session {
    fn connect(&mut self, ns: &str) -> Res<IWbemServices> {
        if let Some(s) = self.services.get(ns) {
            return Ok(s.clone());
        }
        unsafe {
            let loc: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
            let svc =
                loc.ConnectServer(&BSTR::from(ns), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None)?;
            CoSetProxyBlanket(
                &svc,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )?;
            self.services.insert(ns.to_string(), svc.clone());
            Ok(svc)
        }
    }

    fn query(&mut self, ns: &str, wql: &str, timeout: Duration) -> Res<Vec<Row>> {
        let svc = self.connect(ns)?;
        unsafe {
            let en = svc.ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(wql),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )?;
            let mut rows = vec![];
            loop {
                let mut objs = [None];
                let mut n = 0;
                let hr = en.Next(timeout.as_millis() as i32, &mut objs, &mut n);
                if hr.is_err() {
                    return Err(windows::core::Error::from(hr).into());
                }
                if hr.0 == WBEM_S_TIMEDOUT.0 {
                    return Err(ApiError::new(msg::wmi_timeout()));
                }
                let Some(o) = objs[0].take().filter(|_| n > 0) else {
                    break;
                };
                rows.push(object_to_row(&o)?);
            }
            Ok(rows)
        }
    }

    fn exec(&mut self, ns: &str, path: &str, class: &str, method: &str, args: &[(String, Arg)]) -> Res<Row> {
        let svc = self.connect(ns)?;
        unsafe {
            let mut cls = None;
            svc.GetObject(&BSTR::from(class), WBEM_GENERIC_FLAG_TYPE(0), None, Some(&mut cls), None)?;
            let cls = cls.ok_or_else(|| ApiError::unsupported(msg::wmi_no_class(class)))?;
            let mut sig = None;
            let m = super::win::wide(method);
            cls.GetMethod(PCWSTR(m.as_ptr()), 0, &mut sig, std::ptr::null_mut())?;
            let input = match sig {
                Some(sig) => {
                    let inst = sig.SpawnInstance(0)?;
                    for (k, v) in args {
                        let name = super::win::wide(k);
                        let var = match v {
                            Arg::U32(n) => VARIANT::from(*n as i32),
                            Arg::Str(s) => VARIANT::from(BSTR::from(s.as_str())),
                            Arg::Bool(b) => VARIANT::from(*b),
                        };
                        inst.Put(PCWSTR(name.as_ptr()), 0, &var, 0)?;
                    }
                    Some(inst)
                }
                None => None,
            };
            let mut out = None;
            svc.ExecMethod(
                &BSTR::from(path),
                &BSTR::from(method),
                WBEM_GENERIC_FLAG_TYPE(0),
                None,
                input.as_ref(),
                Some(&mut out),
                None,
            )?;
            match out {
                Some(o) => object_to_row(&o),
                None => Ok(Row::new()),
            }
        }
    }
}

unsafe fn object_to_row(o: &IWbemClassObject) -> Res<Row> {
    let mut row = Row::new();
    o.BeginEnumeration(WBEM_FLAG_NONSYSTEM_ONLY.0)?;
    loop {
        let mut name = BSTR::new();
        let mut val = VARIANT::default();
        o.Next(0, &mut name, &mut val, std::ptr::null_mut(), std::ptr::null_mut())?;
        if name.is_empty() {
            break;
        }
        row.insert(name.to_string(), variant_to_json(&val));
    }
    let _ = o.EndEnumeration();
    // The path of the object is needed to call methods on instances.
    let mut val = VARIANT::default();
    if o.Get(windows::core::w!("__PATH"), 0, &mut val, None, None).is_ok() {
        row.insert("__PATH".into(), variant_to_json(&val));
    }
    Ok(row)
}

unsafe fn variant_to_json(v: &VARIANT) -> Value {
    let inner = &v.Anonymous.Anonymous;
    let vt = inner.vt;
    let u = &inner.Anonymous;
    if vt.0 & VT_ARRAY.0 != 0 {
        return safearray_to_json(u.parray, VARENUM(vt.0 & !VT_ARRAY.0));
    }
    match vt {
        VT_BSTR => Value::String(u.bstrVal.to_string()),
        VT_BOOL => Value::Bool(u.boolVal.as_bool()),
        VT_I4 | VT_INT => u.lVal.into(),
        VT_UI4 | VT_UINT => u.ulVal.into(),
        VT_I2 => u.iVal.into(),
        VT_UI2 => u.uiVal.into(),
        VT_UI1 => u.bVal.into(),
        VT_I1 => (u.cVal).into(),
        VT_I8 => u.llVal.into(),
        VT_UI8 => u.ullVal.into(),
        VT_R4 => (u.fltVal as f64).into(),
        VT_R8 => u.dblVal.into(),
        // An object inside another one.
        VT_UNKNOWN => {
            let inside = u.punkVal.as_ref().and_then(|p| p.cast::<IWbemClassObject>().ok());
            inside.and_then(|o| object_to_row(&o).ok()).map_or(Value::Null, Value::Object)
        }
        _ => Value::Null,
    }
}

unsafe fn safearray_to_json(p: *mut windows::Win32::System::Com::SAFEARRAY, elem: VARENUM) -> Value {
    if p.is_null() {
        return Value::Null;
    }
    let (Ok(lo), Ok(hi)) = (SafeArrayGetLBound(p, 1), SafeArrayGetUBound(p, 1)) else {
        return Value::Null;
    };
    let mut out = Vec::with_capacity((hi - lo + 1).max(0) as usize);
    for i in lo..=hi {
        let item = match elem {
            VT_BSTR => {
                let mut b = BSTR::new();
                SafeArrayGetElement(p, &i, &mut b as *mut _ as *mut _).ok().map(|_| Value::String(b.to_string()))
            }
            VT_UI1 | VT_I1 => {
                let mut b = 0u8;
                SafeArrayGetElement(p, &i, &mut b as *mut _ as *mut _).ok().map(|_| b.into())
            }
            VT_I2 | VT_UI2 => {
                let mut b = 0u16;
                SafeArrayGetElement(p, &i, &mut b as *mut _ as *mut _).ok().map(|_| b.into())
            }
            VT_I4 | VT_UI4 => {
                let mut b = 0u32;
                SafeArrayGetElement(p, &i, &mut b as *mut _ as *mut _).ok().map(|_| b.into())
            }
            _ => None,
        };
        out.push(item.unwrap_or(Value::Null));
    }
    Value::Array(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tolerant_reading() {
        let mut r = Row::new();
        r.insert("a".into(), Value::String(" 42 ".into()));
        r.insert("b".into(), 7.into());
        r.insert("c".into(), Value::Null);
        r.insert("d".into(), Value::String("  ".into()));
        assert_eq!(r.int("a"), Some(42));
        assert_eq!(r.num("b"), Some(7.0));
        assert_eq!(r.text("b").as_deref(), Some("7"));
        assert_eq!(r.text("c"), None);
        assert_eq!(r.text("d"), None);
        assert_eq!(r.int("nothing"), None);
    }

    #[test]
    fn a_real_query_and_a_missing_class() {
        let w = Wmi::default();
        let rows = w.query("ROOT\\CIMV2", "SELECT * FROM Win32_OperatingSystem").unwrap();
        assert!(rows[0].text("Version").is_some());
        // Windows returns an error; Wine returns an empty list. Never made-up rows.
        let bad = w.query("ROOT\\CIMV2", "SELECT * FROM Class_That_Does_Not_Exist");
        assert!(bad.map_or(true, |r| r.is_empty()));
        // the session still works after an error
        assert!(w.query("ROOT\\CIMV2", "SELECT Name FROM Win32_ComputerSystem").is_ok());
    }
}
