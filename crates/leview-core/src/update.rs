//! New versions of Leview: how they are called, when to ask for them and which ones are of use (FR-43, decision 0013).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The public half of the key with which the maintainer signs each installer: the second line of its `.pub` file.
///
/// PENDING: the maintainer has not made it yet (see `docs/releasing.md`). Without it, Leview accepts no update and
/// `cargo xtask release` refuses to publish. The other half never comes near this repository.
pub const PUBLIC_KEY: Option<&str> = None;

/// Where the releases are, in GitHub.
pub const REPOSITORY: &str = "CarboneSoftware/leview";

/// Leview asks by itself once in this time at most.
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// A version such as `1.2.3`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u16; 3]);

impl Version {
    /// Only three numbers with a point between them, without anything else.
    pub fn parse(text: &str) -> Option<Self> {
        let mut numbers = [0; 3];
        let mut parts = text.split('.');
        for number in &mut numbers {
            let part = parts.next()?;
            let is_plain = part.bytes().all(|digit| digit.is_ascii_digit());
            if !is_plain || part.len() > 1 && part.starts_with('0') {
                return None;
            }
            *number = part.parse().ok()?;
        }
        parts.next().is_none().then_some(Self(numbers))
    }

    /// The one of the newest release, in what GitHub answers about it.
    pub fn of_release(answer: &[u8]) -> Option<Self> {
        #[derive(Deserialize)]
        struct Release {
            tag_name: String,
        }
        let release: Release = serde_json::from_slice(answer).ok()?;
        Self::parse(release.tag_name.strip_prefix('v')?)
    }

    /// As it is said to the user: `1.1`, or `1.1.2`.
    pub fn short(self) -> String {
        match self.0 {
            [major, minor, 0] => format!("{major}.{minor}"),
            _ => self.to_string(),
        }
    }

    /// The name of its release.
    pub fn tag(self) -> String {
        format!("v{self}")
    }

    pub fn installer(self) -> String {
        format!("Leview-{self}-setup.exe")
    }

    pub fn signature(self) -> String {
        format!("{}.minisig", self.installer())
    }

    /// What the signature of its installer says, and is signed too. It keeps the installer of a version from passing for
    /// that of another one.
    pub fn trusted_comment(self) -> String {
        format!("leview {self} x64")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

impl FromStr for Version {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text).ok_or("it is not a version")
    }
}

impl Serialize for Version {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// Whether it is time to ask again. Both times are in milliseconds since 1970.
pub fn is_due(last: Option<u64>, now: u64) -> bool {
    // If the clock has gone back, the last time is not one to wait for.
    last.is_none_or(|last| last > now || now - last >= DAY_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn versions_are_compared_by_their_numbers() {
        let sorted = [
            "0.0.9", "0.1.0", "0.1.1", "0.2.0", "0.10.0", "1.0.0", "1.0.10",
        ];
        for pair in sorted.windows(2) {
            assert!(version(pair[0]) < version(pair[1]), "{pair:?}");
        }
        assert_eq!(version("65535.0.7").to_string(), "65535.0.7");
    }

    #[test]
    fn nothing_else_is_a_version() {
        for wrong in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.",
            ".1.2",
            "1..2",
            "v1.2.3",
            "1.2.3-beta",
            "1.2.3 ",
            " 1.2.3",
            "+1.2.3",
            "-1.2.3",
            "01.2.3",
            "1.2.03",
            "65536.0.0",
            "1.2.x",
            "1,2,3",
            "1.2.٣",
            "1.2.3/../..",
            "1.2.3\n",
        ] {
            assert_eq!(Version::parse(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn the_names_are_those_of_the_releases() {
        let version = version("1.2.3");
        assert_eq!(version.tag(), "v1.2.3");
        assert_eq!(version.installer(), "Leview-1.2.3-setup.exe");
        assert_eq!(version.signature(), "Leview-1.2.3-setup.exe.minisig");
        assert_eq!(version.trusted_comment(), "leview 1.2.3 x64");
        assert_eq!(version.short(), "1.2.3");
        assert_eq!(super::tests::version("1.1.0").short(), "1.1");
    }

    #[test]
    fn only_the_name_of_the_release_is_read_from_the_answer() {
        let read = |answer: &str| Version::of_release(answer.as_bytes());
        assert_eq!(
            read(r#"{"tag_name":"v1.1.0","body":"notes","assets":[{"name":"../x"}]}"#),
            Some(version("1.1.0"))
        );
        for wrong in [
            "",
            "[]",
            "{}",
            r#"{"tag_name":7}"#,
            r#"{"tag_name":"1.1.0"}"#,
            r#"{"tag_name":"vv1.1.0"}"#,
            r#"{"tag_name":"v1.1.0/../../other"}"#,
            // The other releases of the repository, if one were ever the latest.
            r#"{"tag_name":"libmpv-0.42.0-leview.1"}"#,
            r#"{"message":"API rate limit exceeded"}"#,
        ] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn it_asks_once_a_day() {
        let now = 1_798_000_000_000;
        assert!(is_due(None, now));
        assert!(!is_due(Some(now), now));
        assert!(!is_due(Some(now - DAY_MS + 1), now));
        assert!(is_due(Some(now - DAY_MS), now));
        assert!(is_due(Some(now + 1), now), "the clock has gone back");
        assert!(is_due(Some(u64::MAX), 0));
    }
}
