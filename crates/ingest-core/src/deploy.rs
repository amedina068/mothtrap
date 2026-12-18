//! The `data` object of a `deploy` item of protocol 1.2 (`docs/ingest-v1.md`, section 12).
//!
//! The HTTP handler calls [`parse`] before it accepts a deploy, so the SDK gets `invalid_item`
//! for a deploy that breaks a rule. The worker calls it again to read the spooled deploy.
//!
//! - `release` (1 to 200 characters) and `environment` (1 to 64 characters) are required.
//! - `commit` is optional. When it is there, `commit.sha` is 7 to 40 hex characters, and the
//!   optional `commit.repository` is `owner/name` with at most 200 characters. The parser reads
//!   an uppercase SHA as lowercase.
//! - A `started_at`, `finished_at`, `name` or `url` that breaks its rule does not refuse the
//!   deploy. The parser drops that field.

use serde_json::Value;

use crate::limits::{MAX_ENVIRONMENT_CHARS, MAX_RELEASE_CHARS, MAX_URL_CHARS, v1};
use crate::time::{self, Time};

/// A deploy after the checks of section 12.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deploy {
    /// The release name, 1 to 200 characters.
    pub release: String,
    /// The environment name, 1 to 64 characters.
    pub environment: String,
    /// The start of the deploy.
    pub started_at: Option<Time>,
    /// The end of the deploy.
    pub finished_at: Option<Time>,
    /// The commit of the release.
    pub commit: Option<Commit>,
    /// A label for people, 1 to 200 characters.
    pub name: Option<String>,
    /// An `http://` or `https://` URL of the deploy tool.
    pub url: Option<String>,
}

/// The commit of a deploy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    /// 7 to 40 lowercase hex characters.
    pub sha: String,
    /// `owner/name`, as the SDK sent it.
    pub repository: Option<String>,
}

/// The field of a deploy that breaks a rule, as a JSON pointer under `data`, for example
/// `commit/sha`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the deploy field {0} breaks a rule of the protocol")]
pub struct Invalid(pub &'static str);

impl Deploy {
    /// The time of the deploy: `finished_at`, else `started_at`, else the time when the server
    /// received the batch.
    pub fn deployed_at(&self, received_at: Time) -> Time {
        self.finished_at.or(self.started_at).unwrap_or(received_at)
    }
}

/// Reads the `data` object of a deploy item.
///
/// # Errors
///
/// [`Invalid`] names the first field that breaks a rule: `release`, `environment`, `commit`,
/// `commit/sha` or `commit/repository`.
pub fn parse(data: &Value) -> Result<Deploy, Invalid> {
    let release = required_text(data.get("release"), MAX_RELEASE_CHARS).ok_or(Invalid("release"))?;
    let environment = required_text(data.get("environment"), MAX_ENVIRONMENT_CHARS).ok_or(Invalid("environment"))?;
    let commit = match data.get("commit") {
        None | Some(Value::Null) => None,
        Some(Value::Object(commit)) => {
            let sha = commit
                .get("sha")
                .and_then(Value::as_str)
                .map(str::to_ascii_lowercase)
                .filter(|sha| is_sha(sha))
                .ok_or(Invalid("commit/sha"))?;
            let repository = match commit.get("repository") {
                None | Some(Value::Null) => None,
                Some(Value::String(repository)) if is_repository(repository) => Some(repository.clone()),
                Some(_) => return Err(Invalid("commit/repository")),
            };
            Some(Commit { sha, repository })
        }
        Some(_) => return Err(Invalid("commit")),
    };

    Ok(Deploy {
        release,
        environment,
        started_at: data
            .get("started_at")
            .and_then(Value::as_str)
            .and_then(time::parse_text),
        finished_at: data
            .get("finished_at")
            .and_then(Value::as_str)
            .and_then(time::parse_text),
        commit,
        name: required_text(data.get("name"), v1::MAX_DEPLOY_NAME_CHARS),
        url: data
            .get("url")
            .and_then(Value::as_str)
            .filter(|url| is_web_url(url) && url.chars().count() <= MAX_URL_CHARS)
            .map(str::to_owned),
    })
}

/// A string of 1 to `max` characters.
fn required_text(value: Option<&Value>, max: usize) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty() && text.chars().count() <= max)
        .map(str::to_owned)
}

/// 7 to 40 lowercase hex characters: `^[0-9a-f]{7,40}$`.
pub fn is_sha(text: &str) -> bool {
    (7..=40).contains(&text.len()) && text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// `owner/name` with at most 200 characters: `^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$`.
pub fn is_repository(text: &str) -> bool {
    let part = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
    };
    text.len() <= v1::MAX_REPOSITORY_CHARS
        && text
            .split_once('/')
            .is_some_and(|(owner, name)| part(owner) && part(name))
}

/// An `http://` or `https://` URL with a host.
fn is_web_url(text: &str) -> bool {
    ["http://", "https://"]
        .iter()
        .any(|scheme| text.strip_prefix(scheme).is_some_and(|rest| !rest.is_empty()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a test stops on the first failure")]

    use serde_json::json;

    use super::*;

    const FULL: &str = "0123456789abcdef0123456789abcdef01234567";

    fn data(extra: Value) -> Value {
        let mut data = json!({"release": "shop@1.0.0", "environment": "production"});
        if let (Some(data), Value::Object(extra)) = (data.as_object_mut(), extra) {
            data.extend(extra);
        }
        data
    }

    #[test]
    fn a_deploy_with_each_field() {
        let deploy = parse(&data(json!({
            "started_at": "2026-12-16T09:58:00Z",
            "finished_at": "2026-12-16T10:00:00Z",
            "commit": {"sha": FULL, "repository": "acme/shop"},
            "name": "forge #123",
            "url": "https://forge.example.com/deployments/123",
        })))
        .unwrap();

        assert_eq!(deploy.release, "shop@1.0.0");
        assert_eq!(deploy.environment, "production");
        assert_eq!(
            deploy.commit,
            Some(Commit {
                sha: FULL.into(),
                repository: Some("acme/shop".into())
            })
        );
        assert_eq!(deploy.name.as_deref(), Some("forge #123"));
        assert_eq!(deploy.url.as_deref(), Some("https://forge.example.com/deployments/123"));
        let received = time::parse_text("2026-12-16T10:05:00Z").unwrap();
        assert_eq!(
            deploy.deployed_at(received),
            time::parse_text("2026-12-16T10:00:00Z").unwrap()
        );
    }

    #[test]
    fn the_deploy_time_falls_back_to_the_start_and_then_to_the_receive_time() {
        let received = time::parse_text("2026-12-16T10:05:00Z").unwrap();
        let started = parse(&data(json!({"started_at": "2026-12-16T09:58:00Z"}))).unwrap();
        assert_eq!(
            started.deployed_at(received),
            time::parse_text("2026-12-16T09:58:00Z").unwrap()
        );
        assert_eq!(parse(&data(json!({}))).unwrap().deployed_at(received), received);
    }

    #[test]
    fn a_7_and_a_40_character_sha_are_valid_and_an_uppercase_sha_reads_as_lowercase() {
        for sha in ["a1b2c3d", FULL] {
            assert_eq!(
                parse(&data(json!({"commit": {"sha": sha}})))
                    .unwrap()
                    .commit
                    .unwrap()
                    .sha,
                sha
            );
        }
        let upper = parse(&data(json!({"commit": {"sha": "A1B2C3D"}}))).unwrap();
        assert_eq!(upper.commit.unwrap().sha, "a1b2c3d");
    }

    #[test]
    fn a_commit_that_breaks_a_rule_refuses_the_deploy() {
        for (commit, field) in [
            (json!({"sha": "HEAD"}), "commit/sha"),
            (json!({"sha": "a1b2c3"}), "commit/sha"),
            (json!({"sha": format!("{FULL}0")}), "commit/sha"),
            (json!({"repository": "acme/shop"}), "commit/sha"),
            (
                json!({"sha": FULL, "repository": "https://github.com/a/b"}),
                "commit/repository",
            ),
            (json!({"sha": FULL, "repository": "acme"}), "commit/repository"),
            (
                json!({"sha": FULL, "repository": format!("acme/{}", "a".repeat(196))}),
                "commit/repository",
            ),
            (json!({"sha": FULL, "repository": 5}), "commit/repository"),
            (json!("a1b2c3d"), "commit"),
        ] {
            assert_eq!(parse(&data(json!({"commit": commit}))), Err(Invalid(field)), "{commit}");
        }
    }

    #[test]
    fn a_deploy_needs_a_release_and_an_environment() {
        assert_eq!(parse(&json!({"environment": "production"})), Err(Invalid("release")));
        assert_eq!(
            parse(&json!({"release": "", "environment": "production"})),
            Err(Invalid("release"))
        );
        assert_eq!(
            parse(&json!({"release": "x".repeat(201), "environment": "production"})),
            Err(Invalid("release"))
        );
        assert_eq!(
            parse(&json!({"release": "1", "environment": 5})),
            Err(Invalid("environment"))
        );
        assert_eq!(
            parse(&json!({"release": "1", "environment": "e".repeat(65)})),
            Err(Invalid("environment"))
        );
    }

    #[test]
    fn an_optional_field_that_breaks_a_rule_is_dropped() {
        let deploy = parse(&data(json!({
            "started_at": "yesterday",
            "finished_at": 5,
            "name": "",
            "url": "javascript:alert(1)",
        })))
        .unwrap();
        assert_eq!(deploy.started_at, None);
        assert_eq!(deploy.finished_at, None);
        assert_eq!(deploy.name, None);
        assert_eq!(deploy.url, None);
        assert_eq!(parse(&data(json!({"url": "https://"}))).unwrap().url, None);
        assert_eq!(parse(&data(json!({"name": "n".repeat(201)}))).unwrap().name, None);
    }
}
