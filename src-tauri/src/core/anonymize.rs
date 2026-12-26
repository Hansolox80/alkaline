//! Anonymized Mode for support: removes data that identifies the person or the PC.

use crate::i18n::msg;
use serde_json::Value;
use std::net::Ipv6Addr;

/// Fields that are always hidden, whatever they contain.
const SECRET_KEYS: &[&str] = &[
    "serial",
    "systemserial",
    "boardserial",
    "mac",
    "hostname",
    "username",
    "instanceid",
    "ip",
    "gateway",
    "ssid",
    "uuid",
    "host",
    "address",
    "publicip",
];

const FACTORY_LABELS: &[&str] =
    &["os", "windows", "system", "sistema", "recovery", "data", "dados", "new volume", "novo volume"];

/// Numbers with dots in these fields are versions, not addresses.
const VERSION_KEYS: &[&str] = &["version", "build", "firmware", "driver", "bios", "vbios", "revision", "driverversion"];

pub struct Identity {
    /// Exact texts to replace (PC name, user, profile folder) and what goes in their place.
    pub literals: Vec<(String, String)>,
    /// What goes in the place of everything else.
    pub mask: String,
}

impl Identity {
    pub fn current() -> Self {
        let env = |n: &str| std::env::var(n).unwrap_or_default();
        let user = msg::anonymous_user().to_string();
        let mut l = vec![(env("COMPUTERNAME"), "PC".to_string()), (env("USERNAME"), user.clone())];
        if let Some(p) = env("USERPROFILE").rsplit(['\\', '/']).next() {
            l.push((p.to_string(), user));
        }
        // Very short or generic names would cause replacements inside common words.
        l.retain(|(s, _)| {
            s.chars().count() >= 3 && !["user", "admin", "root", "pc", "default"].contains(&s.to_lowercase().as_str())
        });
        l.sort_by_key(|(s, _)| std::cmp::Reverse(s.len()));
        l.dedup_by(|a, b| a.0 == b.0);
        Self { literals: l, mask: msg::anonymous_hidden().to_string() }
    }
}

pub fn apply(v: &mut Value, id: &Identity) {
    walk(v, "", id);
}

fn walk(v: &mut Value, key: &str, id: &Identity) {
    match v {
        Value::Object(m) => {
            // Volume labels are chosen by the person; only the factory ones stay.
            if m.contains_key("letter") && m.contains_key("fs") {
                if let Some(Value::String(l)) = m.get_mut("label") {
                    if !l.is_empty() && !FACTORY_LABELS.contains(&l.to_lowercase().as_str()) {
                        l.clone_from(&id.mask);
                    }
                }
            }
            for (k, x) in m.iter_mut() {
                walk(x, k, id);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| walk(x, key, id)),
        Value::String(s) => {
            let k = key.to_lowercase();
            if SECRET_KEYS.contains(&k.as_str()) {
                if !s.is_empty() {
                    s.clone_from(&id.mask);
                }
            } else {
                *s = text(s, id, VERSION_KEYS.contains(&k.as_str()));
            }
        }
        _ => {}
    }
}

pub fn text(s: &str, id: &Identity, version: bool) -> String {
    let mut out = s.to_string();
    for (lit, sub) in &id.literals {
        out = replace_word(&out, lit, sub);
    }
    mask_tokens(&out, &id.mask, version)
}

/// In lowercase, with each letter in the same place as in the original. The few that would change size ("İ") stay as they are.
fn lower(s: &str) -> String {
    let one = |c: char| {
        let mut l = c.to_lowercase();
        let first = l.next().filter(|x| x.len_utf8() == c.len_utf8());
        first.filter(|_| l.next().is_none()).unwrap_or(c)
    };
    s.chars().map(one).collect()
}

/// Replaces whole occurrences, ignoring case.
fn replace_word(s: &str, what: &str, with: &str) -> String {
    let (ls, lw) = (lower(s), lower(what));
    if lw.is_empty() {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut at = 0;
    while let Some(i) = ls[at..].find(&lw) {
        let (a, b) = (at + i, at + i + lw.len());
        let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        out.push_str(&s[at..a]);
        out.push_str(if edge(s[..a].chars().next_back()) && edge(s[b..].chars().next()) { with } else { &s[a..b] });
        at = b;
    }
    out.push_str(&s[at..]);
    out
}

fn mask_tokens(s: &str, mask: &str, version: bool) -> String {
    let is_tok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '-' | '@' | '_' | '+' | '%');
    let mut out = String::with_capacity(s.len());
    let mut tok = String::new();
    for c in s.chars().map(Some).chain([None]) {
        match c {
            Some(c) if is_tok(c) => tok.push(c),
            _ => {
                let t = tok.trim_end_matches(['.', ':', '-']);
                out.push_str(if sensitive(t, version) { mask } else { t });
                out.push_str(&tok[t.len()..]);
                tok.clear();
                out.extend(c);
            }
        }
    }
    out
}

fn sensitive(t: &str, version: bool) -> bool {
    is_mac(t) || is_email(t) || (!version && is_ipv4(t)) || (t.matches(':').count() >= 2 && is_ipv6(t))
}

fn is_mac(t: &str) -> bool {
    [':', '-'].iter().any(|sep| {
        let p: Vec<&str> = t.split(*sep).collect();
        p.len() == 6 && p.iter().all(|x| x.len() == 2 && x.bytes().all(|b| b.is_ascii_hexdigit()))
    })
}

fn is_ipv4(t: &str) -> bool {
    // Accepts a port at the end; loopback and wildcard addresses identify nobody.
    let host = t.split(':').next().unwrap_or(t);
    host.parse::<std::net::Ipv4Addr>().is_ok_and(|a| !a.is_loopback() && !a.is_unspecified())
}

fn is_ipv6(t: &str) -> bool {
    t.split('%').next().unwrap_or(t).parse::<Ipv6Addr>().is_ok_and(|a| !a.is_loopback() && !a.is_unspecified())
}

fn is_email(t: &str) -> bool {
    t.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.starts_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::shake;
    use serde_json::json;

    fn id() -> Identity {
        Identity {
            literals: vec![("DESKTOP-ABC".into(), "PC".into()), ("Mariana".into(), "user".into())],
            mask: "[hidden]".into(),
        }
    }

    #[test]
    fn masks_fields_and_texts() {
        let mut v = json!({
            "os": {"hostname": "DESKTOP-ABC", "username": "mariana", "build": "10.0.0.1"},
            "disks": [{"serial": "S4EV1234", "model": "Samsung 980"}],
            "nics": [{"mac": "AA:BB:CC:DD:EE:FF", "description": "Intel I225-V"}],
            "note": "C:\\Users\\Mariana\\game.exe via 192.168.0.15:443, fe80::1ff:fe23:4567:890a and mari@example.com.",
            "marianas": "Marianas",
            "driver": "32.0.15.81",
            "volumes": [{"letter": "C:", "fs": "NTFS", "label": "OS"}, {"letter": "D:", "fs": "NTFS", "label": "Family photos"}],
            "action": {"label": "View battery"},
        });
        apply(&mut v, &id());
        let t = v.to_string();
        for leak in ["S4EV1234", "AA:BB", "192.168", "fe80", "mari@", "DESKTOP-ABC", "\\\\Mariana"] {
            assert!(!t.contains(leak), "leaked {leak}: {t}");
        }
        assert_eq!(v["disks"][0]["model"], "Samsung 980");
        assert_eq!(v["os"]["build"], "10.0.0.1");
        assert_eq!(v["driver"], "32.0.15.81");
        assert_eq!(v["marianas"], "Marianas");
        assert_eq!(
            (v["volumes"][0]["label"].as_str(), v["volumes"][1]["label"].as_str()),
            (Some("OS"), Some("[hidden]"))
        );
        assert_eq!(v["action"]["label"], "View battery");
        assert!(v["note"].as_str().unwrap().contains(r"C:\Users\user\game.exe"));
    }

    #[test]
    fn does_not_mask_common_values() {
        for s in ["12:30:45", "PCIe 4.0 x16", "1.2.3", "00-11", "Core 3: 95 °C", "127.0.0.1"] {
            assert_eq!(text(s, &id(), false), s);
        }
    }

    #[test]
    fn a_letter_that_changes_size_does_not_uncover_the_name() {
        let t = |s: &str| text(s, &id(), false);
        // In lowercase, "İ" grows and "ẞ" shrinks.
        assert_eq!(t("İ MARIANA ẞ"), "İ user ẞ");
        assert_eq!(t("İ mariana"), "İ user");
        assert_eq!(t("İ marianas"), "İ marianas");
        shake::text(r"İ C:\Users\Mariana\a.exe ẞ 192.168.0.15:443 a@b.com fe80::1", |s| drop(t(s)));
    }
}
