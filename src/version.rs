//! Versions of plugins: parsing, ordering and bumping.

use std::cmp::Ordering;

use semver::{BuildMetadata, Op, Prerelease, Version, VersionReq};

use crate::lang::tf;

/// Parses a SemVer version.
pub fn parse(text: &str) -> Result<Version, String> {
    Version::parse(text).map_err(|error| {
        tf!(
            "\"{text}\" is not a SemVer version: {error}",
            "\"{text}\" 不是 SemVer 版本：{error}"
        )
    })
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
            return Err(tf!(
                "--bump takes patch, minor or major, not \"{other}\"",
                "--bump 只接受 patch、minor 或 major，不接受 \"{other}\""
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

/// Whether `range` admits a version older than `first`.
pub fn admits_older(range: &str, first: &str) -> bool {
    let Ok(first) = parse(first) else {
        return false;
    };
    let before = if first.patch > 0 {
        Version::new(first.major, first.minor, first.patch - 1)
    } else if first.minor > 0 {
        Version::new(first.major, first.minor - 1, u64::MAX)
    } else if first.major > 0 {
        Version::new(first.major - 1, u64::MAX, u64::MAX)
    } else {
        return false;
    };
    VersionReq::parse(range).is_ok_and(|req| req.matches(&before))
}

/// `range` with `first` as its lowest version, or `None` when it admits no older version. The
/// upper bounds of the range stay.
pub fn raised(range: &str, first: &str) -> Option<String> {
    if !admits_older(range, first) {
        return None;
    }
    let parts = VersionReq::parse(range).ok()?.comparators;
    let bounds = (parts.iter())
        .filter(|part| !matches!(part.op, Op::Greater | Op::GreaterEq))
        .map(ToString::to_string);
    let all: Vec<String> = std::iter::once(format!(">={first}"))
        .chain(bounds)
        .collect();
    Some(all.join(", "))
}
