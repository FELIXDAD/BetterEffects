//! Release tags are always three numbers. A locally installed Linux preview
//! sorts before the release with those same numbers.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version(
    pub u32,
    pub u32,
    pub u32,
    #[cfg(target_os = "linux")] Channel,
);

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Channel {
    Try(u32),
    Stable,
}

impl Version {
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self(
            major,
            minor,
            patch,
            #[cfg(target_os = "linux")]
            Channel::Stable,
        )
    }

    /// The installed version can also be a preview. Never offer preview tags
    /// fetched from a release server to users on the stable channel.
    pub(crate) fn installed(text: &str) -> Option<Self> {
        #[cfg(target_os = "linux")]
        if let Some((release, trial)) = text.split_once("-try") {
            if trial.starts_with('0') || !trial.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let mut version = Self::parse(release)?;
            version.3 = Channel::Try(trial.parse().ok()?);
            return Some(version);
        }
        Self::parse(text)
    }

    /// `0.2.7`, nothing before or after: `0.2.7-beta` is no release.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|part| {
            let plain = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            plain.then(|| part.parse().ok()).flatten()
        });
        let version = Version::new(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }

    /// A release's tag: `v0.2.7`.
    pub fn of_tag(tag: &str) -> Option<Self> {
        Self::parse(tag.strip_prefix('v')?)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)?;
        #[cfg(target_os = "linux")]
        if let Channel::Try(n) = self.3 {
            write!(f, "-try{n}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn installed_preview_updates_to_the_stable_release() {
        let trial = crate::Product::bae("0.2.18-try1");
        let stable = Version::new(0, 2, 18);
        assert!(Version::new(0, 2, 17) < trial.version && trial.version < stable);
        assert_eq!(trial.version.to_string(), "0.2.18-try1");
        assert!(trial.version < Version::installed("0.2.18-try10").unwrap());
        assert!(Version::of_tag("v0.2.18-try1").is_none());
        for v in ["0.2.18-try", "0.2.18-try0", "0.2.18-try+1", "0.2.18-try1.0"] {
            assert!(Version::installed(v).is_none());
        }
    }

    #[test]
    fn only_releases_are_versions() {
        assert_eq!(Version::of_tag("v0.2.7"), Some(Version::new(0, 2, 7)));
        assert!(
            Version::new(0, 2, 10) > Version::new(0, 2, 9)
                && Version::new(1, 0, 0) > Version::new(0, 99, 99)
        );
        for other in [
            "0.2.7",
            "v0.2",
            "v0.2.7.1",
            "v0.2.7-rc1",
            "v0.2.x",
            "v",
            "v0..7",
            "v+0.2.7",
            "v0.2. 7",
        ] {
            assert_eq!(Version::of_tag(other), None, "{other}");
        }
        assert_eq!(Version::new(0, 2, 7).to_string(), "0.2.7");
    }
}
