//! Printers of this account, straight from the Registry: the spooler doesn't have to be running.

use crate::core::reg::{self, Hive};

const LOCAL: &str = r"SYSTEM\CurrentControlSet\Control\Print\Printers";
/// Printers shared by another PC or by a server.
const NETWORK: &str = r"Printers\Connections";
/// Ports of what "prints" to a file, to OneNote or to a fax that doesn't exist.
const NOT_PAPER: [&str; 6] = ["nul:", "file:", "portprompt:", "shrfax:", "xpsport:", "onenote"];

/// Printers that put something on paper. PDF, XPS, OneNote and Fax, which come with Windows, stay out.
pub fn real() -> Vec<String> {
    let mut out: Vec<String> = reg::subkeys(Hive::Hklm, LOCAL)
        .into_iter()
        .filter(|name| {
            let port = reg::read_str(Hive::Hklm, &format!(r"{LOCAL}\{name}"), "Port").unwrap_or_default();
            let port = port.to_lowercase();
            !port.is_empty() && !NOT_PAPER.iter().any(|p| port.starts_with(p))
        })
        .collect();
    // `,,server,printer`
    let shared = reg::subkeys(Hive::Hkcu, NETWORK).into_iter();
    out.extend(shared.filter_map(|n| n.rsplit(',').next().map(String::from)));
    out
}

#[cfg(test)]
pub fn pretend(all: &[(&str, &str)]) {
    use crate::core::reg::RegValue;
    crate::core::pretend::forget(&format!(r"reg:hklm\{LOCAL}"));
    for (name, port) in all {
        reg::write(Hive::Hklm, &format!(r"{LOCAL}\{name}"), "Port", &RegValue::Sz((*port).into())).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::sys::tweaks::TEST;

    #[test]
    fn what_does_not_use_paper_is_left_out() {
        let _one = TEST.lock();
        let windows = [
            ("microsoft print to pdf", "PORTPROMPT:"),
            ("microsoft xps document writer", "PORTPROMPT:"),
            ("fax", "SHRFAX:"),
            ("onenote (desktop)", "nul:"),
        ];
        pretend(&windows);
        assert!(real().is_empty(), "{:?}", real());
        pretend(&[&windows[..], &[("epson l3250", "WSD-1a2b"), ("office", "192.168.0.50")]].concat());
        assert_eq!(real(), ["epson l3250", "office"]);
        pretend(&[]);
    }
}
