use laravel::db::Json;
use laravel::model::model;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{IssueId, ProjectId};

/// A commit that can be the cause of a new issue. The job `FindSuspectCommits` writes up to 3 rows
/// for each issue. The message, the author name and the login come from GitHub, so the pages show
/// them as text only. No email of the author is stored.
#[model]
pub struct IssueSuspectCommit {
    pub id: i64,
    pub issue_id: IssueId,
    pub project_id: ProjectId,
    /// 1 to 3.
    pub rank: i16,
    /// 40 lowercase hex characters.
    pub sha: String,
    /// `owner/name`.
    pub repository: String,
    /// `{web_url}/{owner}/{name}/commit/{sha}`, built from the repository link.
    pub url: String,
    /// The first line of the message, at most 200 characters.
    pub message: String,
    pub author_name: String,
    pub author_login: Option<String>,
    pub committed_at: Option<Timestamp>,
    /// The path in the repository of the frame that found the commit.
    pub file_path: String,
    pub line: Option<i32>,
    #[default]
    pub reasons: Json<Vec<SuspectReason>>,
    pub points: i16,
    pub created_at: Option<Timestamp>,
}

/// Why a commit is a suspect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuspectReason {
    /// `release_diff`: the commit changed the file in the release. `blame`: the commit changed the
    /// line of the frame last.
    pub kind: String,
    pub path: String,
    pub line: Option<u32>,
    /// The release of the event, for `release_diff`.
    pub release: Option<String>,
}
