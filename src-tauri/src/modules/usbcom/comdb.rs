//! Map of reserved COM numbers: one bit per port, starting at COM1.

pub const KEY: &str = r"SYSTEM\CurrentControlSet\Control\COM Name Arbiter";
pub const VALUE: &str = "ComDB";

pub fn numbers(b: &[u8]) -> Vec<u32> {
    (0..b.len() * 8).filter(|i| b[i / 8] & (1 << (i % 8)) != 0).map(|i| i as u32 + 1).collect()
}

pub fn without(b: &[u8], ports: &[u32]) -> Vec<u8> {
    let mut out = b.to_vec();
    for i in ports.iter().filter(|p| **p > 0).map(|p| (*p - 1) as usize) {
        if let Some(x) = out.get_mut(i / 8) {
            *x &= !(1 << (i % 8));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_frees_numbers() {
        let b = [0b0000_0101u8, 0b1000_0000, 0];
        assert_eq!(numbers(&b), [1, 3, 16]);
        assert_eq!(without(&b, &[3, 16, 0, 999]), [1, 0, 0]);
        assert!(numbers(&[]).is_empty());
    }
}
