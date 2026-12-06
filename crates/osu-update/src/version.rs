//! Version numbers in the `YYYY.MMDD.N[-beta]` format of the release tags (`2026.1206.1-beta`).
//!
//! lazer: osu.Game/OsuGameBase.cs `Version` (lazer's own tags are `YYYY.MDD.N`; osu-rs keeps the shape and adds the `-beta` suffix of
//! its pre-1.0 releases).

use std::cmp::Ordering;
use std::fmt;

/// The version the exe was built as: `OSU_RS_VERSION` at build time (`tools/make-pack.py --version`). `None` for a local build.
pub const BUILD_VERSION: Option<&str> = option_env!("OSU_RS_VERSION");

/// A release version. Orders by year, then day, then build number; a release without a suffix is newer than the same number with one
/// (`2026.1206.1` > `2026.1206.1-beta`), as semver orders pre-releases.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub year: u32,
    /// `MMDD` as one number (1206 is 6 December)
    pub day: u32,
    pub build: u32,
    /// the text after the first `-` (`beta`)
    pub pre: Option<String>,
}

impl Version {
    /// `2026.1206.1-beta`, with an optional leading `v`. `None` for anything that is not three numbers and an optional suffix.
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim();
        let s = s.strip_prefix('v').unwrap_or(s);
        let (nums, pre) = match s.split_once('-') {
            Some((n, p)) if !p.is_empty() => (n, Some(p.to_string())),
            Some(_) => return None,
            None => (s, None),
        };
        let mut it = nums.split('.');
        let mut num = || -> Option<u32> {
            let p = it.next()?;
            if p.is_empty() || p.len() > 9 || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            p.parse().ok()
        };
        let (year, day, build) = (num()?, num()?, num()?);
        if it.next().is_some() {
            return None;
        }
        Some(Version { year, day, build, pre })
    }

    /// The running build's version, or `None` for a local (dev) build, which never offers updates.
    pub fn current() -> Option<Version> {
        BUILD_VERSION.and_then(Version::parse)
    }

    /// Whether this is a pre-release (`-beta`).
    pub fn is_pre(&self) -> bool {
        self.pre.is_some()
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Version) -> Ordering {
        (self.year, self.day, self.build).cmp(&(other.year, other.day, other.build)).then_with(|| match (&self.pre, &other.pre) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) => a.cmp(b),
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Version) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{:04}.{}", self.year, self.day, self.build)?;
        if let Some(p) = &self.pre {
            write!(f, "-{p}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap_or_else(|| panic!("{s}"))
    }

    #[test]
    fn parses_the_tag_format() {
        let a = v("2026.1206.1-beta");
        assert_eq!((a.year, a.day, a.build, a.pre.as_deref()), (2026, 1206, 1, Some("beta")));
        assert_eq!(a.to_string(), "2026.1206.1-beta");
        assert_eq!(v("v2026.0105.12").to_string(), "2026.0105.12");
        for bad in ["", "dev", "2026.1206", "2026.1206.1.4", "2026.1206.x", "2026.1206.1-", "1.2.-3", "2026..1"] {
            assert!(Version::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn orders_by_date_then_build_then_suffix() {
        assert!(v("2026.1206.1-beta") > v("2026.1206.0-beta"));
        assert!(v("2026.1207.0-beta") > v("2026.1206.9-beta"));
        assert!(v("2027.0101.0-beta") > v("2026.1231.9"));
        assert!(v("2026.1206.10") > v("2026.1206.9"), "numbers, not text");
        assert!(v("2026.1206.1") > v("2026.1206.1-beta"));
        assert_eq!(v("2026.1206.1-beta"), v("2026.1206.1-beta"));
    }

    #[test]
    fn a_local_build_has_no_version() {
        // the test build is not stamped (the stamp is only set by tools/make-pack.py)
        if BUILD_VERSION.is_none() {
            assert!(Version::current().is_none());
        }
    }
}
