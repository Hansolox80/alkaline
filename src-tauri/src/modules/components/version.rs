//! Versions, written by each project in its own way, made comparable.

use std::cmp::Ordering;

#[derive(PartialEq)]
struct Version {
    numbers: Vec<u64>,
    /// How finished a test version is, and its number: "rc2" is (3, 2). `None` = a final version.
    stage: Option<(u8, u64)>,
}

/// The name in front ("release_", "v", "b") says nothing about the order, and neither does what comes after the numbers,
/// except for a test version. `None` when there is no version at all, such as "0.0.0.0".
fn parse(raw: &str) -> Option<Version> {
    let digit = |c: char| c.is_ascii_digit();
    let mut rest = &raw[raw.find(digit)?..];
    let mut numbers = vec![];
    loop {
        let end = rest.find(|c| !digit(c)).unwrap_or(rest.len());
        numbers.push(rest[..end].parse().ok()?);
        rest = &rest[end..];
        // Old programs write it with commas: "1, 1, 0, 0".
        let next = rest.strip_prefix('.').or_else(|| rest.strip_prefix(',').map(str::trim_start));
        match next.filter(|n| n.starts_with(digit)) {
            Some(n) => rest = n,
            None => break,
        }
    }
    while numbers.last() == Some(&0) {
        numbers.pop();
    }
    (!numbers.is_empty()).then(|| Version { numbers, stage: stage(rest) })
}

fn stage(rest: &str) -> Option<(u8, u64)> {
    const NAMES: [(&str, u8); 6] = [("alpha", 0), ("beta", 1), ("pre", 2), ("rc", 3), ("a", 0), ("b", 1)];
    let gap = |c: char| matches!(c, '-' | '_' | '.' | ' ');
    let rest = rest.trim_start_matches(gap).to_ascii_lowercase();
    let after = |name: &str| rest.strip_prefix(name).filter(|r| !r.starts_with(|c: char| c.is_ascii_alphabetic()));
    let (order, left) = NAMES.iter().find_map(|(name, order)| Some((*order, after(name)?)))?;
    let left = left.trim_start_matches(gap);
    let end = left.find(|c: char| !c.is_ascii_digit()).unwrap_or(left.len());
    Some((order, left[..end].parse().unwrap_or(0)))
}

/// "release_0.9", "v0.9.0" and "0.9.0.0" are the same version: "0.9". `None` when the text doesn't say one.
pub fn normalize_component_version(raw: &str) -> Option<String> {
    let v = parse(raw)?;
    let numbers = v.numbers.iter().map(u64::to_string).collect::<Vec<_>>().join(".");
    Some(match v.stage {
        Some((stage, n)) => format!("{numbers}-{}{n}", ["alpha", "beta", "pre", "rc"][stage as usize]),
        None => numbers,
    })
}

fn compare(a: &str, b: &str) -> Option<Ordering> {
    let (a, b) = (parse(a)?, parse(b)?);
    // Of two versions with the same numbers, the one that isn't a test comes later.
    let done = |v: &Version| v.stage.unwrap_or((u8::MAX, 0));
    Some(a.numbers.cmp(&b.numbers).then(done(&a).cmp(&done(&b))))
}

/// Is `a` newer than `b`? Without knowing both, nobody can tell, and the answer is no.
pub fn newer(a: &str, b: &str) -> bool {
    compare(a, b) == Some(Ordering::Greater)
}

pub fn same(a: &str, b: &str) -> bool {
    compare(a, b) == Some(Ordering::Equal)
}

/// As a person writes it: without the name in front and without what comes after the numbers.
pub fn plain(raw: &str) -> String {
    let from = raw.find(|c: char| c.is_ascii_digit()).unwrap_or(raw.len());
    let rest = &raw[from..];
    let end = rest.find([' ', '+', '-', '_']).unwrap_or(rest.len());
    rest[..end].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::shake;

    fn of(raw: &str) -> Option<String> {
        normalize_component_version(raw)
    }

    #[test]
    fn the_same_version_written_in_many_ways_is_one() {
        for raw in ["0.9", "v0.9", "V0.9.0", "release_0.9", "release-0.9.0", "r0.9", "0.9.0.0", "0, 9, 0, 0", " 0.9 "] {
            assert_eq!(of(raw).as_deref(), Some("0.9"), "{raw}");
        }
        assert_eq!(of("b13368").as_deref(), Some("13368"));
        assert_eq!(of("v14.44.35211.00").as_deref(), Some("14.44.35211"));
        // What a build adds after the numbers doesn't make another version.
        for raw in ["0.9+ (git 1a2b3c4)", "0.9-5-g1a2b3c4", "0.9 (Release)", "release_0.9_8e16de2"] {
            assert_eq!(of(raw).as_deref(), Some("0.9"), "{raw}");
        }
    }

    #[test]
    fn a_program_that_does_not_say_its_version_is_unknown() {
        for raw in ["", " ", "0", "0.0.0.0", "0, 0, 0, 0", "unknown", "99999999999999999999999999"] {
            assert_eq!(of(raw), None, "{raw:?}");
        }
        assert!(!newer("1.1", "0.0.0.0") && !newer("0.0.0.0", "1.1") && !same("0.0.0.0", "0.0.0.0"));
    }

    #[test]
    fn a_test_version_comes_before_the_final_one() {
        assert_eq!(of("release_candidate_1.1rc2").as_deref(), Some("1.1-rc2"));
        assert!(newer("release_1.0", "release_candidate_1.0rc2") && !newer("1.0rc2", "1.0"));
        assert!(newer("1.0rc2", "1.0rc1") && newer("1.0-rc1", "1.0-beta.3") && newer("1.0b2", "1.0a9"));
        assert!(newer("1.1", "1.0") && newer("0.10", "0.9") && newer("1.0.1", "1.0") && !newer("1.0", "1.0.0"));
        assert!(same("release_1.1", "1.1.0") && !same("1.1", "1.2"));
    }

    #[test]
    fn what_a_person_reads_keeps_the_zeros() {
        assert_eq!(plain("release_1.1"), "1.1");
        assert_eq!(plain("v2.2.0"), "2.2.0");
        assert_eq!(plain("1.4.341.0 (abc)"), "1.4.341.0");
        assert_eq!(plain(""), "");
    }

    #[test]
    fn a_strange_version_stops_nothing() {
        for good in ["release_candidate_1.0rc3", "v1.2.3-beta.4", "b10103", "14.44.35211.0"] {
            shake::text(good, |v| drop((normalize_component_version(v), plain(v), newer(v, good), same(good, v))));
        }
    }
}
