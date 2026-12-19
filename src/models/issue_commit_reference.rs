use laravel::model::model;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::models::{IssueId, ProjectId};
use crate::support::utc;

/// A commit whose message names the issue in a fix reference. One row for each issue and commit.
/// The message and the login come from GitHub, so the pages show them as text only. No email of
/// the author is stored.
#[model]
pub struct IssueCommitReference {
    pub id: i64,
    pub issue_id: IssueId,
    pub project_id: ProjectId,
    /// `owner/name`.
    pub repository: String,
    /// 40 lowercase hex characters.
    pub sha: String,
    /// `push`, `pull_request` or `deploy_scan`.
    pub source: String,
    pub pull_request_number: Option<i64>,
    /// `{web_url}/{owner}/{name}/commit/{sha}`, built from the repository link.
    pub url: String,
    /// The first line of the message, at most 200 characters.
    pub message: String,
    pub author_login: Option<String>,
    /// The release that holds the commit, when a deploy scan found it.
    pub release: Option<String>,
    pub created_at: Option<Timestamp>,
}

/// The most rows of the `fixedBy` prop.
pub const FIXED_BY_LIMIT: u64 = 20;

impl IssueCommitReference {
    /// The `fixedBy` prop of the issue page: the fields of the newest 20 references.
    pub async fn fixed_by(issue_id: IssueId) -> laravel::Result<Vec<Value>> {
        Ok(Self::query()
            .filter(Self::issue_id.eq(issue_id))
            .order_by(Self::id.desc())
            .limit(FIXED_BY_LIMIT)
            .get()
            .await?
            .iter()
            .map(Self::fields)
            .collect())
    }

    /// The fields of the issue page.
    pub fn fields(&self) -> Value {
        json!({
            "sha": self.sha,
            "short_sha": short_sha(&self.sha),
            "repository": self.repository,
            "url": self.url,
            "message": self.message,
            "author_login": self.author_login,
            "source": self.source,
            "pull_request_number": self.pull_request_number,
            "release": self.release,
            "created_at": utc::iso_opt(self.created_at),
        })
    }
}

/// Where a commit reference came from. A queued job holds it as its `as_str` text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceSource {
    /// A `push` webhook to the default branch.
    Push,
    /// A merged pull request into the default branch.
    PullRequest,
    /// The commits between two deploys.
    DeployScan,
}

impl ReferenceSource {
    /// The text in `issue_commit_references.source`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Push => "push",
            Self::PullRequest => "pull_request",
            Self::DeployScan => "deploy_scan",
        }
    }
}

/// A commit that acts on an issue (`actions::issues::change_state::Actor::Commit`). The caller has
/// checked that the commit belongs to the repository link of the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitRef {
    /// `owner/name` of the repository link.
    pub repository: String,
    /// 40 lowercase hex characters.
    pub sha: String,
    /// Built from the repository link, never from an answer of GitHub.
    pub url: String,
    /// The first line of the message, at most 200 characters, with no control character.
    pub message: String,
    pub author_login: Option<String>,
    pub pull_request_number: Option<i64>,
    pub source: ReferenceSource,
}

impl CommitRef {
    /// The `data` of an activity row of the commit. `release` is the release of a resolve.
    pub fn activity_data(&self, release: Option<&str>) -> Value {
        json!({
            "release": release,
            "sha": self.sha,
            "short_sha": short_sha(&self.sha),
            "repository": self.repository,
            "url": self.url,
            "message": self.message,
            "author_login": self.author_login,
            "pull_request_number": self.pull_request_number,
            "source": self.source.as_str(),
        })
    }
}

/// The first 7 characters of a SHA.
pub fn short_sha(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}
