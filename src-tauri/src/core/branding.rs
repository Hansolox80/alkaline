//! Name, version and codename of the app. Every screen, report and window reads them from here.
//!
//! `VERSIONING.md` explains the rules: Semantic Versioning 2.0 in the manifests and Git tags, a shorter form with an
//! alkali metal for people.

use serde::Serialize;
use std::cmp::Ordering;
use std::sync::LazyLock;

/// Always lowercase, even at the start of a sentence.
pub const APP_NAME: &str = "alkaline";
/// The only source of the version: `Cargo.toml`. A test keeps the other two manifests equal to it.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
pub const LICENSE: &str = env!("CARGO_PKG_LICENSE");

/// One alkali metal for each line of versions.
const CODENAMES: [((u64, u64), &str); 6] = [
    ((1, 0), "Lithium"),
    ((1, 1), "Sodium"),
    ((1, 2), "Potassium"),
    ((1, 3), "Rubidium"),
    ((1, 4), "Cesium"),
    ((2, 0), "Francium"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Channel {
    /// Stable. The *Latest* release on GitHub.
    Base,
    /// Beta or release candidate. A pre-release on GitHub.
    Reagent,
}

impl Channel {
    pub fn name(self) -> &'static str {
        match self {
            Self::Base => "Base",
            Self::Reagent => "Reagent",
        }
    }

    pub fn is_prerelease(self) -> bool {
        self == Self::Reagent
    }
}

/// One of the parts between dots after the hyphen: `beta` and `10` in `1.0.0-beta.10`. Numbers come before words.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Number(u64),
    Word(String),
}

/// A version in Semantic Versioning 2.0. The order is the one of the specification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pre: Vec<Part>,
}

/// Zeros on the left are not allowed: "01" isn't a number of a version.
fn number(s: &str) -> Option<u64> {
    let plain = s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0'));
    s.parse().ok().filter(|_| plain)
}

fn is_word(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn part(s: &str) -> Option<Part> {
    if s.bytes().all(|b| b.is_ascii_digit()) {
        number(s).map(Part::Number)
    } else {
        is_word(s).then(|| Part::Word(s.into()))
    }
}

impl Version {
    /// `None` when the text doesn't follow the specification. Spaces, codenames and a leading `v` don't.
    pub fn parse(s: &str) -> Option<Self> {
        // What comes after the plus sign identifies a build. It has no part in the order.
        let (s, build) = s.split_once('+').map_or((s, None), |(s, b)| (s, Some(b)));
        if build.is_some_and(|b| !b.split('.').all(is_word)) {
            return None;
        }
        let (core, pre) = s.split_once('-').map_or((s, None), |(c, p)| (c, Some(p)));
        let mut n = core.split('.').map(number);
        let (major, minor, patch) = (n.next()??, n.next()??, n.next()??);
        let pre = pre.map_or(Some(vec![]), |p| p.split('.').map(part).collect())?;
        n.next().is_none().then_some(Self { major, minor, patch, pre })
    }

    pub fn channel(&self) -> Channel {
        if self.pre.is_empty() {
            Channel::Base
        } else {
            Channel::Reagent
        }
    }

    /// `None` for a line that hasn't received a metal yet.
    pub fn codename(&self) -> Option<&'static str> {
        CODENAMES.iter().find(|(line, _)| *line == (self.major, self.minor)).map(|(_, name)| *name)
    }

    /// The form shown to people: `1.0`, `1.0.1`, `1.0-b1`, `1.0-rc1`.
    pub fn short(&self) -> String {
        let mut s = format!("{}.{}", self.major, self.minor);
        if self.patch > 0 {
            s += &format!(".{}", self.patch);
        }
        match self.pre.as_slice() {
            [] => s,
            [Part::Word(kind), Part::Number(n)] if kind == "beta" => format!("{s}-b{n}"),
            [Part::Word(kind), Part::Number(n)] if kind == "rc" => format!("{s}-rc{n}"),
            other => {
                let text = |p: &Part| match p {
                    Part::Number(n) => n.to_string(),
                    Part::Word(w) => w.clone(),
                };
                format!("{s}-{}", other.iter().map(text).collect::<Vec<_>>().join("."))
            }
        }
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let core = |v: &Self| (v.major, v.minor, v.patch);
        core(self).cmp(&core(other)).then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
            // The finished version comes after all of its pre-releases.
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            _ => self.pre.cmp(&other.pre),
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// `1.0.0-beta.1` → `alkaline 1.0-b1 — Lithium`. A text that isn't a version is shown as it came.
pub fn format_display_version(semver: &str) -> String {
    let Some(v) = Version::parse(semver) else { return format!("{APP_NAME} {semver}") };
    match v.codename() {
        Some(metal) => format!("{APP_NAME} {} — {metal}", v.short()),
        None => format!("{APP_NAME} {}", v.short()),
    }
}

/// What the interface and the reports show about the app.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Brand {
    /// `1.0.0-beta.1`
    pub version: &'static str,
    /// `1.0-b1`
    pub short: String,
    /// `alkaline 1.0-b1 — Lithium`
    pub display: String,
    pub codename: Option<&'static str>,
    pub channel: Channel,
    pub repository: &'static str,
}

pub fn brand() -> &'static Brand {
    static BRAND: LazyLock<Brand> = LazyLock::new(|| {
        let v = Version::parse(APP_VERSION).expect("Cargo only accepts versions in SemVer");
        Brand {
            version: APP_VERSION,
            short: v.short(),
            display: format_display_version(APP_VERSION),
            codename: v.codename(),
            channel: v.channel(),
            repository: REPOSITORY,
        }
    });
    &BRAND
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap_or_else(|| panic!("{s} is a valid version"))
    }

    #[test]
    fn every_example_of_the_guide() {
        for (semver, display, channel) in [
            ("1.0.0-beta.1", "alkaline 1.0-b1 — Lithium", Channel::Reagent),
            ("1.0.0-rc.1", "alkaline 1.0-rc1 — Lithium", Channel::Reagent),
            ("1.0.0", "alkaline 1.0 — Lithium", Channel::Base),
            ("1.0.1", "alkaline 1.0.1 — Lithium", Channel::Base),
            ("1.1.0-beta.1", "alkaline 1.1-b1 — Sodium", Channel::Reagent),
            ("1.1.0", "alkaline 1.1 — Sodium", Channel::Base),
        ] {
            assert_eq!(format_display_version(semver), display);
            assert_eq!(v(semver).channel(), channel, "{semver}");
            // The guide itself has to show the same pair.
            let guide = include_str!("../../../VERSIONING.md");
            let row = guide.lines().find(|l| l.contains(&format!("`{semver}`"))).unwrap_or_else(|| panic!("{semver}"));
            assert!(row.contains(display) && row.contains(&format!("`v{semver}`")), "{row}");
            assert_eq!(row.contains("| Yes |"), channel.is_prerelease(), "{row}");
        }
    }

    #[test]
    fn display_of_less_common_versions() {
        for (semver, short) in [
            ("1.0.0-beta.10", "1.0-b10"),
            ("1.0.2-rc.3", "1.0.2-rc3"),
            ("10.20.30", "10.20.30"),
            ("1.0.0+build.5", "1.0"),
            // The planned nightly channel, or a mistake in a manifest: shown whole, never hidden.
            ("1.0.0-nightly.20261223", "1.0-nightly.20261223"),
            ("1.0.0-beta", "1.0-beta"),
            ("1.0.0-beta1", "1.0-beta1"),
        ] {
            assert_eq!(v(semver).short(), short, "{semver}");
        }
        assert_eq!(format_display_version("not a version"), "alkaline not a version");
    }

    #[test]
    fn a_metal_for_each_line() {
        let metal = |s: &str| v(s).codename();
        assert_eq!(metal("1.0.0"), Some("Lithium"));
        assert_eq!(metal("1.0.9"), Some("Lithium"));
        assert_eq!(metal("1.1.0-beta.1"), Some("Sodium"));
        assert_eq!(metal("1.2.0"), Some("Potassium"));
        assert_eq!(metal("1.3.0"), Some("Rubidium"));
        assert_eq!(metal("1.4.0"), Some("Cesium"));
        assert_eq!(metal("2.0.0"), Some("Francium"));
        assert_eq!((metal("1.5.0"), metal("2.1.0"), metal("0.1.0")), (None, None, None));
        assert_eq!(format_display_version("1.5.0"), "alkaline 1.5");
        // The table of the guide has the same names.
        let guide = include_str!("../../../VERSIONING.md");
        for ((major, minor), name) in CODENAMES {
            assert!(guide.contains(&format!("| `{major}.{minor}` | **{name}** |")), "{name}");
        }
    }

    #[test]
    fn channels() {
        assert_eq!((v("1.0.0").channel(), v("2.3.4+x").channel()), (Channel::Base, Channel::Base));
        for s in ["1.0.0-beta.1", "1.0.0-rc.1", "1.0.0-alpha", "1.0.0-0"] {
            assert_eq!(v(s).channel(), Channel::Reagent, "{s}");
        }
        assert!(Channel::Reagent.is_prerelease() && !Channel::Base.is_prerelease());
        assert_eq!((Channel::Base.name(), Channel::Reagent.name()), ("Base", "Reagent"));
        assert_eq!(serde_json::to_value(Channel::Reagent).unwrap(), "Reagent");
    }

    #[test]
    fn precedence_of_the_specification() {
        let ordered = |l: &[&str]| {
            for w in l.windows(2) {
                assert!(v(w[0]) < v(w[1]), "{} < {}", w[0], w[1]);
                assert!(v(w[1]) > v(w[0]), "{} > {}", w[1], w[0]);
            }
        };
        ordered(&[
            "1.0.0-beta.1",
            "1.0.0-beta.2",
            "1.0.0-beta.10",
            "1.0.0-rc.1",
            "1.0.0",
            "1.0.1",
            "1.1.0-beta.1",
            "1.1.0",
        ]);
        // The example of semver.org.
        ordered(&[
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
            "2.0.0",
            "2.1.0",
            "2.1.1",
        ]);
        ordered(&["1.9.0", "1.10.0", "1.11.0"]);
        assert_eq!(v("1.0.0+a").cmp(&v("1.0.0+b")), Ordering::Equal);
    }

    #[test]
    fn refuses_what_is_not_semver() {
        for s in [
            "",
            "1",
            "1.0",
            "1.0.0.0",
            "v1.0.0",
            "01.0.0",
            "1.0.0-",
            "1.0.0-beta..1",
            "1.0.0-beta.01",
            "1.0.0-beta 1",
            "1.0.0 Lithium",
            "1.0.0+",
            "1.+1.0",
            "1.0.-1",
        ] {
            assert_eq!(Version::parse(s), None, "{s:?}");
        }
    }

    #[test]
    fn the_three_manifests_have_the_same_version() {
        let version = |json: &str| {
            serde_json::from_str::<serde_json::Value>(json).unwrap()["version"].as_str().unwrap().to_string()
        };
        assert_eq!(version(include_str!("../../tauri.conf.json")), APP_VERSION);
        assert_eq!(version(include_str!("../../../package.json")), APP_VERSION);
        let b = brand();
        assert_eq!((b.version, b.display.as_str()), (APP_VERSION, format_display_version(APP_VERSION).as_str()));
        assert!(b.display.starts_with(APP_NAME) && b.repository.starts_with("https://github.com/"));
        assert_eq!(APP_NAME, APP_NAME.to_lowercase());
        assert_eq!(LICENSE, "MIT");
    }
}
