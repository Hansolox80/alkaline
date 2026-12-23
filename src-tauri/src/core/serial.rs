//! Porta serial (COM): lista as portas presentes e escreve nelas.

use super::error::{ApiError, Res};
use super::reg::{self, Hive};
use super::sys::devices;
use super::win::{wide, Handle};
use serde::Serialize;
use windows::core::PCWSTR;
use windows::Win32::Devices::Communication::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::GUID_DEVCLASS_PORTS;
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_SEM_TIMEOUT, GENERIC_READ, GENERIC_WRITE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_NONE, OPEN_EXISTING,
};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Port {
    /// "COM3"
    pub name: String,
    /// "USB-SERIAL CH340"
    pub label: Option<String>,
}

/// Portas presentes agora, em ordem numérica.
pub fn ports() -> Vec<Port> {
    let known: Vec<(u32, String)> = devices::instance_ids(None, Some(&GUID_DEVCLASS_PORTS), true)
        .iter()
        .filter_map(|id| Some((devices::com_port(id)?, devices::describe(id)?.name)))
        .collect();
    let mut out: Vec<(u32, Port)> = reg::values(Hive::Hklm, r"HARDWARE\DEVICEMAP\SERIALCOMM")
        .iter()
        .filter_map(|(_, v)| {
            let name = v.as_str()?.to_string();
            let n = number(&name)?;
            let label = known.iter().find(|(k, _)| *k == n).map(|(_, l)| clean(l, &name));
            Some((n, Port { name, label: label.filter(|l| !l.is_empty()) }))
        })
        .collect();
    out.sort_by_key(|(n, _)| *n);
    out.dedup_by_key(|(n, _)| *n);
    out.into_iter().map(|(_, p)| p).collect()
}

/// "COM12" → 12
pub fn number(name: &str) -> Option<u32> {
    let (head, n) = name.split_at_checked(3)?;
    n.parse().ok().filter(|n| head.eq_ignore_ascii_case("com") && (1..=256).contains(n))
}

/// "USB-SERIAL CH340 (COM3)" → "USB-SERIAL CH340"
fn clean(label: &str, port: &str) -> String {
    label.replace(&format!("({port})"), "").trim().to_string()
}

/// Campos de bits do `DCB`. DTR e RTS ficam ligados: placas com USB próprio só leem com DTR, e o ESP32 reinicia quando
/// só um dos dois está ligado.
const BINARY: u32 = 1;
const DTR_ON: u32 = 1 << 4;
const RTS_ON: u32 = 1 << 12;

pub struct Serial(Handle);

impl Serial {
    /// 8 bits, sem paridade, 1 bit de parada.
    pub fn open(port: &str, baud: u32) -> Res<Self> {
        number(port).ok_or_else(|| ApiError::invalid("Escolha uma porta COM."))?;
        let path = wide(&format!(r"\\.\{port}"));
        unsafe {
            let h = CreateFileW(
                PCWSTR(path.as_ptr()),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
            .map_err(|e| {
                if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() {
                    ApiError::new(format!("A {port} não está conectada."))
                } else if e.code() == ERROR_ACCESS_DENIED.to_hresult() {
                    ApiError::new(format!("Outro programa está usando a {port}."))
                } else {
                    ApiError::from(e).context(&format!("A {port} não abriu"))
                }
            })?;
            let h = Handle(h);
            let mut dcb = DCB { DCBlength: size_of::<DCB>() as u32, ..Default::default() };
            GetCommState(h.0, &mut dcb)?;
            dcb.BaudRate = baud;
            dcb.ByteSize = 8;
            dcb.Parity = NOPARITY;
            dcb.StopBits = ONESTOPBIT;
            dcb._bitfield = BINARY | DTR_ON | RTS_ON;
            SetCommState(h.0, &dcb)
                .map_err(|e| ApiError::from(e).context(&format!("A {port} não aceita {baud} bauds")))?;
            let t =
                COMMTIMEOUTS { ReadIntervalTimeout: u32::MAX, WriteTotalTimeoutConstant: 1000, ..Default::default() };
            SetCommTimeouts(h.0, &t)?;
            Ok(Self(h))
        }
    }

    pub fn write(&self, data: &[u8]) -> Res<()> {
        let mut n = 0;
        match unsafe { WriteFile(self.0.raw(), Some(data), Some(&mut n), None) } {
            Ok(()) if n as usize == data.len() => Ok(()),
            Err(e) if e.code() != ERROR_SEM_TIMEOUT.to_hresult() => Err(ApiError::new("A porta foi desconectada.")),
            _ => Err(ApiError::new("O aparelho não recebeu os dados a tempo.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nomes_de_porta() {
        assert_eq!(number("COM3"), Some(3));
        assert_eq!(number("com12"), Some(12));
        assert_eq!(number("COM0"), None);
        assert_eq!(number("LPT1"), None);
        assert_eq!(number("CO"), None);
        assert_eq!(number(r"COM1\..\x"), None);
        assert_eq!(clean("USB-SERIAL CH340 (COM3)", "COM3"), "USB-SERIAL CH340");
    }

    #[test]
    fn porta_ausente_tem_mensagem_clara() {
        let _ = ports();
        let e = Serial::open("COM213", 115_200).err().unwrap();
        assert!(e.message.contains("COM213"), "{}", e.message);
        assert!(Serial::open(r"C:\x", 9600).is_err());
    }
}
