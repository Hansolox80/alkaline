//! Modo Anonimizado para Suporte: remove dados que identificam a pessoa ou o PC.

use serde_json::Value;
use std::net::Ipv6Addr;

const MASK: &str = "[oculto]";

/// Campos sempre ocultados, qualquer que seja o conteúdo.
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

/// Números com pontos nestes campos são versões, não endereços.
const VERSION_KEYS: &[&str] = &["version", "build", "firmware", "driver", "bios", "vbios", "revision", "driverversion"];

pub struct Identity {
    /// Textos exatos a substituir (nome do PC, usuário, pasta do perfil) e o substituto.
    pub literals: Vec<(String, &'static str)>,
}

impl Identity {
    pub fn current() -> Self {
        let env = |n: &str| std::env::var(n).unwrap_or_default();
        let mut l = vec![(env("COMPUTERNAME"), "PC"), (env("USERNAME"), "usuário")];
        if let Some(p) = env("USERPROFILE").rsplit(['\\', '/']).next() {
            l.push((p.to_string(), "usuário"));
        }
        // Nomes muito curtos ou genéricos causariam trocas em palavras comuns.
        l.retain(|(s, _)| {
            s.chars().count() >= 3 && !["user", "admin", "root", "pc", "default"].contains(&s.to_lowercase().as_str())
        });
        l.sort_by_key(|(s, _)| std::cmp::Reverse(s.len()));
        l.dedup_by(|a, b| a.0 == b.0);
        Self { literals: l }
    }
}

pub fn apply(v: &mut Value, id: &Identity) {
    walk(v, "", id);
}

fn walk(v: &mut Value, key: &str, id: &Identity) {
    match v {
        Value::Object(m) => {
            // Rótulos de volume são escolhidos pela pessoa; só os de fábrica ficam.
            if m.contains_key("letter") && m.contains_key("fs") {
                if let Some(Value::String(l)) = m.get_mut("label") {
                    if !l.is_empty() && !FACTORY_LABELS.contains(&l.to_lowercase().as_str()) {
                        *l = MASK.into();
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
                    *s = MASK.into();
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
    mask_tokens(&out, version)
}

/// Substitui ocorrências inteiras, sem diferenciar maiúsculas.
fn replace_word(s: &str, what: &str, with: &str) -> String {
    let (ls, lw) = (s.to_lowercase(), what.to_lowercase());
    // Se a caixa baixa muda o tamanho em bytes, os índices não valem para o original.
    if ls.len() != s.len() || lw.is_empty() {
        return s.replace(what, with);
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

fn mask_tokens(s: &str, version: bool) -> String {
    let is_tok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '-' | '@' | '_' | '+' | '%');
    let mut out = String::with_capacity(s.len());
    let mut tok = String::new();
    for c in s.chars().map(Some).chain([None]) {
        match c {
            Some(c) if is_tok(c) => tok.push(c),
            _ => {
                let t = tok.trim_end_matches(['.', ':', '-']);
                out.push_str(if sensitive(t, version) { MASK } else { t });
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
    // Aceita porta no final; endereços de laço e coringa não identificam ninguém.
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
    use serde_json::json;

    fn id() -> Identity {
        Identity { literals: vec![("DESKTOP-ABC".into(), "PC"), ("Mariana".into(), "usuário")] }
    }

    #[test]
    fn mascara_campos_e_textos() {
        let mut v = json!({
            "os": {"hostname": "DESKTOP-ABC", "username": "mariana", "build": "10.0.0.1"},
            "disks": [{"serial": "S4EV1234", "model": "Samsung 980"}],
            "nics": [{"mac": "AA:BB:CC:DD:EE:FF", "description": "Intel I225-V"}],
            "nota": "C:\\Users\\Mariana\\jogo.exe via 192.168.0.15:443, fe80::1ff:fe23:4567:890a e mari@exemplo.com.",
            "marianas": "Marianas",
            "driver": "32.0.15.81",
            "volumes": [{"letter": "C:", "fs": "NTFS", "label": "OS"}, {"letter": "D:", "fs": "NTFS", "label": "Fotos da família"}],
            "action": {"label": "Ver bateria"},
        });
        apply(&mut v, &id());
        let t = v.to_string();
        for leak in ["S4EV1234", "AA:BB", "192.168", "fe80", "mari@", "DESKTOP-ABC", "\\\\Mariana"] {
            assert!(!t.contains(leak), "vazou {leak}: {t}");
        }
        assert_eq!(v["disks"][0]["model"], "Samsung 980");
        assert_eq!(v["os"]["build"], "10.0.0.1");
        assert_eq!(v["driver"], "32.0.15.81");
        assert_eq!(v["marianas"], "Marianas");
        assert_eq!((v["volumes"][0]["label"].as_str(), v["volumes"][1]["label"].as_str()), (Some("OS"), Some(MASK)));
        assert_eq!(v["action"]["label"], "Ver bateria");
        assert!(v["nota"].as_str().unwrap().contains(r"C:\Users\usuário\jogo.exe"));
    }

    #[test]
    fn nao_mascara_valores_comuns() {
        for s in ["12:30:45", "PCIe 4.0 x16", "1.2.3", "00-11", "Núcleo 3: 95 °C", "127.0.0.1"] {
            assert_eq!(text(s, &id(), false), s);
        }
    }
}
