//! Versions of plugins: parsing, ordering and bumping.

use std::cmp::Ordering;

use semver::{BuildMetadata, Prerelease, Version};

/// Parses a SemVer version.
pub fn parse(text: &str) -> Result<Version, String> {
    Version::parse(text).map_err(|error| format!("\"{text}\" is not a SemVer version: {error}"))
}

/// Orders by SemVer precedence, where build metadata does not count.
pub fn compare(a: &Version, b: &Version) -> Ordering {
    (a.major, a.minor, a.patch)
        .cmp(&(b.major, b.minor, b.patch))
        .then_with(|| a.pre.cmp(&b.pre))
}

/// The version after `version` for a `major`, `minor` or `patch` bump.
pub fn bump(version: &Version, part: &str) -> Result<Version, String> {
    let (major, minor, patch) = match part {
        "major" => (version.major + 1, 0, 0),
        "minor" => (version.major, version.minor + 1, 0),
        "patch" => (version.major, version.minor, version.patch + 1),
        other => {
            return Err(format!(
                "--bump takes patch, minor or major, not \"{other}\""
            ));
        }
    };
    Ok(Version {
        major,
        minor,
        patch,
        pre: Prerelease::EMPTY,
        build: BuildMetadata::EMPTY,
    })
}
