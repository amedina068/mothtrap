//! The commit of a release. `.council/github-integration/PLAN.md`, section 4.6, gives the order:
//!
//! 1. `releases.commit_sha`. The deploy item writes it.
//! 2. A SHA in the release name:
//!    - The whole name is 40 hex characters.
//!    - A short SHA of 7 to 39 lowercase hex characters with at least one letter `a` to `f`. It is
//!      the whole name, or the part after the last `+` or the last `@`, for example
//!      `comicade@2026.12.16+a1b2c3d`.
//!    - A name of digits only, for example `20261216`, is not a SHA. A build number must not
//!      become a wrong link.
//! 3. Nothing.

use crate::models::{ProjectId, Release};

/// Where the commit of a release came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitSource {
    /// `releases.commit_sha`, from a deploy.
    Deploy,
    /// The release name, or `releases.commit_sha` that a GitHub job expanded from the name.
    ReleaseName,
}

impl CommitSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deploy => "deploy",
            Self::ReleaseName => "release_name",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseCommit {
    /// 7 to 40 lowercase hex characters.
    pub sha: String,
    pub source: CommitSource,
}

/// The commit of the release `version` of the project, or `None`.
pub async fn for_release(project_id: ProjectId, version: &str) -> laravel::Result<Option<ReleaseCommit>> {
    let release = Release::query()
        .filter(Release::project_id.eq(project_id) & Release::version.eq(version))
        .first()
        .await?;
    let stored = release.and_then(|release| {
        let sha = release.commit_sha.filter(|sha| is_sha(sha))?;
        let source = match release.commit_source.as_deref() {
            Some("release_name") => CommitSource::ReleaseName,
            _ => CommitSource::Deploy,
        };

        Some(ReleaseCommit { sha, source })
    });

    Ok(stored.or_else(|| {
        sha_in_name(version).map(|sha| ReleaseCommit {
            sha,
            source: CommitSource::ReleaseName,
        })
    }))
}

/// The SHA in a release name, in lowercase, or `None`.
pub fn sha_in_name(name: &str) -> Option<String> {
    if name.len() == 40 && name.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Some(name.to_ascii_lowercase());
    }

    let after = |separator: char| name.rsplit_once(separator).map(|(_, rest)| rest);

    [Some(name), after('+'), after('@')]
        .into_iter()
        .flatten()
        .find(|part| is_short_sha(part))
        .map(str::to_owned)
}

/// 7 to 40 lowercase hex characters: the form of a stored SHA.
pub fn is_sha(text: &str) -> bool {
    (7..=40).contains(&text.len()) && text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// 7 to 40 lowercase hex characters with at least one letter, so a number is never a SHA.
fn is_short_sha(text: &str) -> bool {
    is_sha(text) && text.bytes().any(|byte| byte.is_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn a_name_of_40_hex_characters_is_the_sha() {
        assert_eq!(sha_in_name(FULL).as_deref(), Some(FULL));
        assert_eq!(sha_in_name(&FULL.to_uppercase()).as_deref(), Some(FULL));
        // A full SHA has no letter rule.
        let digits = "0".repeat(40);
        assert_eq!(sha_in_name(&digits).as_deref(), Some(digits.as_str()));
    }

    #[test]
    fn a_short_sha_is_the_whole_name_or_after_the_last_plus_or_at() {
        assert_eq!(sha_in_name("a1b2c3d").as_deref(), Some("a1b2c3d"));
        assert_eq!(sha_in_name("shop@2026.12.16+a1b2c3d").as_deref(), Some("a1b2c3d"));
        assert_eq!(sha_in_name("comicade@a1b2c3d").as_deref(), Some("a1b2c3d"));
        assert_eq!(sha_in_name("a+b+0f3c9e2").as_deref(), Some("0f3c9e2"));
        assert_eq!(sha_in_name(&format!("shop@{FULL}")).as_deref(), Some(FULL));
    }

    #[test]
    fn a_name_with_no_sha_gives_nothing() {
        for name in [
            "20261216",
            "1234567",
            "2026.12.16",
            "shop@2026.12.16",
            "v1.2.3",
            "abc123",
            "A1B2C3D",
            "a1b2c3d-dirty",
            "a1b2c3d+",
            "",
            "0123456789abcdef0123456789abcdef012345678",
        ] {
            assert_eq!(sha_in_name(name), None, "{name}");
        }
    }

    #[test]
    fn a_stored_sha_is_7_to_40_lowercase_hex_characters() {
        assert!(is_sha("a1b2c3d"));
        assert!(is_sha("1234567"));
        assert!(is_sha(FULL));
        assert!(!is_sha("a1b2c3"));
        assert!(!is_sha("HEAD"));
        assert!(!is_sha("A1B2C3D"));
        assert!(!is_sha(&format!("{FULL}0")));
    }
}
