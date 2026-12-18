//! The suspect commits of a new issue. `.council/github-integration/PLAN.md`, section 6.2, gives
//! the algorithm:
//!
//! 1. Take the in-app frames of the newest exception, newest first. Keep the first 5 frames that
//!    have a repository path.
//! 2. When the previous release P has a commit, read the commits that changed the file of each
//!    frame between P and the commit C of the event. A commit gets 5 points for the first frame,
//!    4 for the second, down to 1. The reason is `release_diff`.
//! 3. For the first frame with a line, read the GraphQL blame of the file at C. The commit of the
//!    line gets 3 points. The reason is `blame`.
//! 4. Sort by points, then by the newest commit. Keep 3.
//!
//! One issue makes at most 5 REST calls and 1 GraphQL call. The cache store keeps each answer for
//! 24 hours, so the new issues of one release share the answers. The cache holds only the fields
//! that the card shows: never a token, an email or a whole answer.

use std::time::Duration;

use laravel::cache;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::integrations::github::client::{self, BlameRange, GithubError, ListedCommit};
use crate::integrations::github::linked::LinkedRepository;
use crate::integrations::github::paths::{self, PathRules};
use crate::integrations::github::tokens::{self, Scope};
use crate::models::{ProjectRepository, SuspectReason};
use crate::services::code_links;

/// The most frames that the lookup reads.
pub const MAX_FRAMES: usize = 5;

/// The most suspect commits of one issue.
pub const MAX_SUSPECTS: usize = 3;

/// The points of a blame commit.
pub const BLAME_POINTS: i16 = 3;

/// The life of a cached GitHub answer.
pub const CACHE_TTL: Duration = Duration::from_hours(24);

/// The most characters of a commit message (its first line).
pub const MAX_MESSAGE_CHARS: usize = 200;

/// The most characters of an author name and of a login.
pub const MAX_NAME_CHARS: usize = 100;

/// One in-app frame with its path in the repository (not encoded).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub path: String,
    pub line: Option<u32>,
}

/// The commit P of the previous release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Previous {
    pub sha: String,
    /// The first time of the release P, in the format `YYYY-MM-DDTHH:MM:SSZ`.
    pub since: String,
}

/// One suspect commit, before it is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suspect {
    pub commit: CachedCommit,
    pub file_path: String,
    pub line: Option<u32>,
    pub reasons: Vec<SuspectReason>,
    pub points: i16,
}

/// The fields of a commit that the card shows. Each text is cut to its limit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedCommit {
    /// 40 lowercase hex characters.
    pub sha: String,
    pub message: String,
    pub author_name: String,
    pub author_login: Option<String>,
    pub committed_at: Option<Timestamp>,
}

impl CachedCommit {
    fn from_listed(listed: ListedCommit) -> Option<Self> {
        let author = listed
            .commit
            .author
            .unwrap_or(client::GitAuthor { name: None, date: None });

        Some(Self {
            sha: full_sha(&listed.sha)?,
            message: first_line(&listed.commit.message),
            author_name: cut(author.name.as_deref().unwrap_or_default(), MAX_NAME_CHARS),
            author_login: listed.author.map(|account| cut(&account.login, MAX_NAME_CHARS)),
            committed_at: author.date.as_deref().and_then(parse_time),
        })
    }

    fn from_blame(commit: client::BlameCommit) -> Option<Self> {
        let (name, login) = match commit.author {
            Some(author) => (author.name, author.user.map(|user| user.login)),
            None => (None, None),
        };

        Some(Self {
            sha: full_sha(&commit.oid)?,
            message: first_line(&commit.message_headline),
            author_name: cut(name.as_deref().unwrap_or_default(), MAX_NAME_CHARS),
            author_login: login.map(|login| cut(&login, MAX_NAME_CHARS)),
            committed_at: commit.committed_date.as_deref().and_then(parse_time),
        })
    }
}

/// The blame of one file, in the cache form: each commit one time, and the ranges by index.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct CachedBlame {
    commits: Vec<CachedCommit>,
    /// `(starting_line, ending_line, index in commits)`.
    ranges: Vec<(u32, u32, usize)>,
}

impl CachedBlame {
    fn from_ranges(ranges: Vec<BlameRange>) -> Self {
        let mut blame = Self::default();

        for range in ranges {
            let Some(commit) = CachedCommit::from_blame(range.commit) else {
                continue;
            };
            let index = match blame.commits.iter().position(|known| known.sha == commit.sha) {
                Some(index) => index,
                None => {
                    blame.commits.push(commit);
                    blame.commits.len() - 1
                }
            };
            blame.ranges.push((range.starting_line, range.ending_line, index));
        }

        blame
    }

    fn commit_of_line(&self, line: u32) -> Option<&CachedCommit> {
        self.ranges
            .iter()
            .find(|(start, end, _)| (*start..=*end).contains(&line))
            .and_then(|(_, _, index)| self.commits.get(*index))
    }
}

/// The first 5 in-app frames of the newest exception that have a path in the repository, newest
/// first. A message with a stack trace and no exception uses its stack trace.
pub fn frames(payload: &Map<String, Value>, link: &ProjectRepository) -> Vec<Frame> {
    let folder = paths::project_folder(
        code_links::payload_frames(payload)
            .into_iter()
            .map(|frame| code_links::frame_file(frame, true)),
    );
    let rules = PathRules::new(link.source_root.as_deref(), &link.strip_prefixes, folder);
    let newest = payload
        .get("exception")
        .and_then(|exception| exception.get("values"))
        .and_then(Value::as_array)
        .and_then(|values| values.iter().rev().find(|value| value.is_object()))
        .and_then(|value| value.get("stacktrace"))
        .or_else(|| payload.get("stacktrace"));
    let Some(frames) = newest
        .and_then(|stacktrace| stacktrace.get("frames"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut found: Vec<Frame> = Vec::new();

    for frame in frames.iter().rev().filter(|frame| frame.is_object()) {
        let in_app = matches!(frame.get("in_app"), Some(Value::Bool(true)));
        let Some(path) = paths::plain_path(code_links::frame_file(frame, in_app), &rules) else {
            continue;
        };
        let line = frame
            .get("lineno")
            .and_then(Value::as_u64)
            .and_then(|line| u32::try_from(line).ok())
            .filter(|line| *line > 0);

        if !found.iter().any(|known| known.path == path) {
            found.push(Frame { path, line });
        }

        if found.len() == MAX_FRAMES {
            break;
        }
    }

    found
}

/// The suspect commits of the frames at the commit `commit`, best first.
pub async fn find(
    linked: &LinkedRepository,
    frames: &[Frame],
    commit: &str,
    previous: Option<&Previous>,
    release: &str,
) -> Result<Vec<Suspect>, GithubError> {
    let mut suspects: Vec<Suspect> = Vec::new();

    if let Some(previous) = previous {
        for (index, frame) in frames.iter().take(MAX_FRAMES).enumerate() {
            let points = i16::try_from(MAX_FRAMES - index).unwrap_or(1);

            for listed in changed_file(linked, &frame.path, commit, previous).await? {
                let reason = SuspectReason {
                    kind: "release_diff".to_owned(),
                    path: frame.path.clone(),
                    line: None,
                    release: Some(release.to_owned()),
                };
                add(&mut suspects, listed, frame, points, reason);
            }
        }
    }

    if let Some(frame) = frames.iter().find(|frame| frame.line.is_some()) {
        let line = frame.line.unwrap_or_default();
        let blame = blame(linked, &frame.path, commit).await?;

        if let Some(blamed) = blame.commit_of_line(line) {
            let reason = SuspectReason {
                kind: "blame".to_owned(),
                path: frame.path.clone(),
                line: Some(line),
                release: None,
            };
            add(&mut suspects, blamed.clone(), frame, BLAME_POINTS, reason);
        }
    }

    suspects.sort_by(|a, b| {
        b.points
            .cmp(&a.points)
            .then_with(|| b.commit.committed_at.cmp(&a.commit.committed_at))
    });
    suspects.truncate(MAX_SUSPECTS);

    Ok(suspects)
}

/// Adds the points and the reason to the commit. A commit keeps the path and the line of the first
/// frame that found it, and each kind of reason one time.
fn add(suspects: &mut Vec<Suspect>, commit: CachedCommit, frame: &Frame, points: i16, reason: SuspectReason) {
    match suspects.iter_mut().find(|suspect| suspect.commit.sha == commit.sha) {
        Some(suspect) => {
            suspect.points = suspect.points.saturating_add(points);

            if !suspect.reasons.iter().any(|known| known.kind == reason.kind) {
                suspect.reasons.push(reason);
            }
        }
        None => suspects.push(Suspect {
            commit,
            file_path: frame.path.clone(),
            line: frame.line,
            reasons: vec![reason],
            points,
        }),
    }
}

/// The commits that changed the file between P and C, from the cache or from GitHub.
async fn changed_file(
    linked: &LinkedRepository,
    path: &str,
    commit: &str,
    previous: &Previous,
) -> Result<Vec<CachedCommit>, GithubError> {
    let key = cache_key(
        "commits",
        &[&linked.repository_id.to_string(), path, commit, &previous.sha],
    );

    if let Some(cached) = cached::<Vec<CachedCommit>>(&key).await {
        return Ok(cached);
    }

    let (app, link) = (&linked.app, &linked.link);
    let listed = tokens::with_token(
        app,
        &linked.installation,
        &Scope::contents_read(linked.repository_id),
        |token| async move {
            client::commits_for_path(app, &token, &link.owner, &link.name, commit, path, &previous.since).await
        },
    )
    .await?;
    let commits: Vec<CachedCommit> = listed.into_iter().filter_map(CachedCommit::from_listed).collect();
    store(&key, &commits).await;

    Ok(commits)
}

/// The blame of the file at C, from the cache or from GitHub.
async fn blame(linked: &LinkedRepository, path: &str, commit: &str) -> Result<CachedBlame, GithubError> {
    let key = cache_key("blame", &[&linked.repository_id.to_string(), path, commit]);

    if let Some(cached) = cached::<CachedBlame>(&key).await {
        return Ok(cached);
    }

    let (app, link) = (&linked.app, &linked.link);
    let ranges = tokens::with_token(
        app,
        &linked.installation,
        &Scope::contents_read(linked.repository_id),
        |token| async move { client::blame(app, &token, &link.owner, &link.name, commit, path).await },
    )
    .await?;
    let blame = CachedBlame::from_ranges(ranges);
    store(&key, &blame).await;

    Ok(blame)
}

/// `mothtrap:github:suspects:<kind>:<SHA-256 of the parts>`. A path can be 1,024 bytes, so the key
/// holds its digest.
fn cache_key(kind: &str, parts: &[&str]) -> String {
    let mut digest = Sha256::new();

    for part in parts {
        digest.update(part.as_bytes());
        digest.update([0]);
    }

    format!("mothtrap:github:suspects:{kind}:{}", hex::encode(digest.finalize()))
}

/// A cached answer. A cache store that fails gives no answer, so the lookup calls GitHub.
async fn cached<T: serde::de::DeserializeOwned>(key: &str) -> Option<T> {
    match cache::get::<T>(key).await {
        Ok(value) => value,
        Err(error) => {
            tracing::warn!(error = %error, "The cache store did not give a GitHub answer.");
            None
        }
    }
}

async fn store(key: &str, value: &impl Serialize) {
    if let Err(error) = cache::put(key, value, CACHE_TTL).await {
        tracing::warn!(error = %error, "The cache store did not keep a GitHub answer.");
    }
}

/// The SHA in lowercase when it has 40 hex characters.
pub(crate) fn full_sha(sha: &str) -> Option<String> {
    (sha.len() == 40 && sha.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| sha.to_ascii_lowercase())
}

/// The first line of a commit message, at most 200 characters.
pub(crate) fn first_line(message: &str) -> String {
    cut(message.lines().next().unwrap_or_default().trim(), MAX_MESSAGE_CHARS)
}

/// The text with no control character and at most `max` characters.
pub(crate) fn cut(text: &str, max: usize) -> String {
    text.chars().filter(|char| !char.is_control()).take(max).collect()
}

fn parse_time(text: &str) -> Option<Timestamp> {
    text.parse::<Timestamp>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_keeps_its_first_line_and_200_characters() {
        assert_eq!(first_line("Fix the cart\n\nThe body"), "Fix the cart");
        assert_eq!(first_line(&"é".repeat(300)).chars().count(), 200);
        assert_eq!(first_line(""), "");
    }

    #[test]
    fn a_sha_must_have_40_hex_characters() {
        assert_eq!(full_sha(&"A".repeat(40)), Some("a".repeat(40)));
        assert_eq!(full_sha("a1b2c3d"), None);
        assert_eq!(full_sha(&"g".repeat(40)), None);
    }

    #[test]
    fn the_blame_finds_the_range_of_a_line() {
        let commit = |sha: &str| CachedCommit {
            sha: sha.to_owned(),
            message: String::new(),
            author_name: String::new(),
            author_login: None,
            committed_at: None,
        };
        let blame = CachedBlame {
            commits: vec![commit("a"), commit("b")],
            ranges: vec![(1, 10, 0), (11, 20, 1)],
        };

        assert_eq!(blame.commit_of_line(10).map(|commit| commit.sha.as_str()), Some("a"));
        assert_eq!(blame.commit_of_line(11).map(|commit| commit.sha.as_str()), Some("b"));
        assert_eq!(blame.commit_of_line(21), None);
    }

    #[test]
    fn the_cache_key_holds_a_digest_of_the_parts() {
        let key = cache_key("commits", &["1", "a/b.php", "c", "p"]);

        assert!(key.starts_with("mothtrap:github:suspects:commits:"));
        assert_eq!(key.len(), "mothtrap:github:suspects:commits:".len() + 64);
        assert_ne!(key, cache_key("commits", &["1", "a/b.ph", "pc", "p"]));
    }
}
