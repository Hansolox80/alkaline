//! Números em português para textos montados no backend.

/// `1234.5` com 1 casa vira `1.234,5`.
pub fn num(v: f64, digits: usize) -> String {
    let s = format!("{:.digits$}", v.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut out = String::with_capacity(s.len() + 4);
    // Evita "-0".
    if v < 0.0 && s.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
        out.push('-');
    }
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    if !frac.is_empty() {
        out.push(',');
        out.push_str(frac);
    }
    out
}

/// Tamanho em base 1024, como o Explorer mostra.
pub fn size(bytes: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (bytes as f64, 0);
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    format!("{} {}", num(v, if i == 0 || v >= 100.0 { 0 } else { 1 }), U[i])
}

/// Taxa em base 1000, como `rate` na interface: ("1,2", "MB/s").
pub fn rate(bytes_per_s: f64) -> (String, &'static str) {
    if bytes_per_s >= 1e9 {
        (num(bytes_per_s / 1e9, 2), "GB/s")
    } else if bytes_per_s >= 1e6 {
        (num(bytes_per_s / 1e6, 1), "MB/s")
    } else {
        (num(bytes_per_s / 1e3, 0), "KB/s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeros_em_portugues() {
        assert_eq!(num(1234.56, 1), "1.234,6");
        assert_eq!(num(1234567.0, 0), "1.234.567");
        assert_eq!(num(-0.04, 1), "0,0");
        assert_eq!(num(-3.24, 1), "-3,2");
        assert_eq!(num(999.0, 0), "999");
        assert_eq!(rate(1_260_000.0), ("1,3".into(), "MB/s"));
        assert_eq!(rate(900.0), ("1".into(), "KB/s"));
        assert_eq!(size(512), "512 B");
        assert_eq!(size(1536), "1,5 KB");
        assert_eq!(size(250 * 1024 * 1024), "250 MB");
    }
}
