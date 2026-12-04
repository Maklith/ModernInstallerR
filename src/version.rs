use std::cmp::Ordering;
use std::fmt::{Display, Formatter};
use std::str::FromStr;

use semver::{BuildMetadata, Prerelease};

#[derive(Clone, Debug)]
pub struct LooseVersion {
    raw: String,
    parts: Vec<u32>,
    prerelease: Prerelease,
}

impl LooseVersion {
    pub fn parse(input: &str) -> Option<Self> {
        Self::from_str(input).ok()
    }
}

impl FromStr for LooseVersion {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let text = s.trim();
        if text.is_empty() {
            return Err("version is empty".to_owned());
        }
        let version = if let Some((version, metadata)) = text.split_once('+') {
            if metadata.is_empty() {
                return Err("build metadata is empty".to_owned());
            }
            BuildMetadata::new(metadata).map_err(|error| error.to_string())?;
            version
        } else {
            text
        };
        let (numeric, prerelease) = if let Some((numeric, label)) = version.split_once('-') {
            if label.is_empty() {
                return Err("prerelease label is empty".to_owned());
            }
            // NuGet compares prerelease labels case-insensitively.
            let prerelease =
                Prerelease::new(&label.to_ascii_lowercase()).map_err(|error| error.to_string())?;
            (numeric, prerelease)
        } else {
            (version, Prerelease::EMPTY)
        };
        let mut parts = Vec::new();
        for segment in numeric.split('.') {
            let parsed = segment
                .parse::<u32>()
                .map_err(|_| format!("invalid version segment: {segment}"))?;
            parts.push(parsed);
        }
        Ok(Self {
            raw: text.to_owned(),
            parts,
            prerelease,
        })
    }
}

impl Ord for LooseVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        let max_len = self.parts.len().max(other.parts.len());
        for idx in 0..max_len {
            let left = *self.parts.get(idx).unwrap_or(&0);
            let right = *other.parts.get(idx).unwrap_or(&0);
            match left.cmp(&right) {
                Ordering::Equal => continue,
                non_eq => return non_eq,
            }
        }
        self.prerelease.cmp(&other.prerelease)
    }
}

impl PartialEq for LooseVersion {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for LooseVersion {}

impl PartialOrd for LooseVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Display for LooseVersion {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.raw)
    }
}

#[cfg(test)]
mod tests {
    use super::LooseVersion;

    #[test]
    fn prerelease_upgrades_preserve_nuget_precedence() {
        for (older, newer) in [
            ("1.6.1", "1.7.0-rc.1"),
            ("1.7.0-beta.10", "1.7.0-rc.1"),
            ("1.7.0-rc.2", "1.7.0-rc.10"),
            ("1.7.0-rc.10", "1.7.0"),
            ("0.3.8.0", "0.3.8.1"),
        ] {
            let older = LooseVersion::parse(older).expect("older version must parse");
            let newer = LooseVersion::parse(newer).expect("newer version must parse");
            assert!(newer > older, "{newer} must be newer than {older}");
        }
    }

    #[test]
    fn equivalent_versions_ignore_metadata_casing_and_zero_revision() {
        for (left, right) in [
            ("1.7.0", "1.7.0.0"),
            ("1.7.0-rc.1+build.1", "1.7.0-RC.1+build.2"),
        ] {
            assert_eq!(
                LooseVersion::parse(left).expect("left version must parse"),
                LooseVersion::parse(right).expect("right version must parse")
            );
        }
    }

    #[test]
    fn parsing_preserves_display_and_rejects_invalid_versions() {
        let text = "1.7.0-rc.1+build.2";
        assert_eq!(LooseVersion::parse(text).unwrap().to_string(), text);
        for invalid in ["", "1..7", "1.7.bad", "1.7.0-", "1.7.0+", "1.7.0-rc..1"] {
            assert!(
                LooseVersion::parse(invalid).is_none(),
                "{invalid} must fail"
            );
        }
    }
}
