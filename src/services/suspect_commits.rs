//! The suspect commits of an issue: the state of the lookup, the queue of the job, the limit of
//! lookups and the value that the issue page, the REST API and the MCP server show.
//!
//! `issue_suspect_lookups` holds one row for each issue that Mothtrap looked at. The status is
//! `queued` while the job waits or runs, then `found`, `none`, `no_commit`, `no_frames`,
//! `no_repository`, `no_access`, `skipped` or `failed`. `detail` holds the text of the card: a text
//! of Mothtrap with names from the link and the release, never the body of a GitHub answer.

use std::time::Duration;

use laravel::cache;
use laravel::db::{self, Json, col, values};
use laravel::model::create;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::integrations::github::linked;
use crate::integrations::github::paths;
use crate::integrations::github::suspects::Suspect;
use crate::jobs::find_suspect_commits::FindSuspectCommits;
use crate::models::{GithubInstallation, Issue, IssueId, IssueSuspectCommit, ProjectId, ProjectRepository};
use crate::services::code_links;
use crate::support::{transaction, utc};

/// The most lookups of one project in one hour. After that, a lookup gets `skipped`.
pub const LOOKUPS_PER_HOUR: i64 = 100;

pub const QUEUED: &str = "Mothtrap looks for suspect commits.";
pub const UNCHECKED: &str = "Mothtrap did not look for the suspect commits of this issue.";
pub const NO_INSTALLATION: &str = "Connect GitHub on the Integrations page to see suspect commits.";
pub const NONE: &str = "Mothtrap found no commit that changed the files of the stack trace.";
pub const NO_FRAMES: &str =
    "No app frame of this issue maps to a file in the repository. Check the path prefixes in the project settings.";
pub const NO_EVENT: &str = "The issue has no stored event, so Mothtrap cannot read its stack trace.";
pub const NO_RELEASE: &str =
    "The event has no release. Send deploys with a commit, or use the commit SHA as the release name.";
pub const SKIPPED: &str =
    "Mothtrap skipped this lookup, because the project had 100 lookups in the last hour. Try again later.";

/// The text of `no_commit`.
pub fn no_commit(release: &str) -> String {
    format!(
        "Mothtrap cannot find the commit of release {release}. Send deploys with a commit, or use the commit SHA as the release name."
    )
}

/// The text of `no_access`.
pub fn no_access(link: &ProjectRepository) -> String {
    format!(
        "The GitHub App cannot read {}/{}. Add the repository to the installation on GitHub.",
        link.owner, link.name
    )
}

/// The text of `failed`. `reason` is the safe text of a `GithubError`, or `None`.
pub fn failed(reason: Option<&str>) -> String {
    match reason {
        Some(reason) => format!("The lookup failed. {reason}"),
        None => "The lookup failed. Try again later.".to_owned(),
    }
}

/// Who reads the suspect commits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Viewer {
    /// An owner or an admin of the organization, on the issue page.
    Manager,
    /// A member, on the issue page.
    Member,
    /// An API token or an MCP client.
    Token,
}

/// Takes one lookup of the hour for the project. `false` when the project already had
/// [`LOOKUPS_PER_HOUR`] lookups in this clock hour.
pub async fn take_lookup(project_id: ProjectId) -> laravel::Result<bool> {
    let hour = laravel::now().timestamp().as_second().div_euclid(3600);
    let key = format!("mothtrap:github:suspect-lookups:{project_id}:{hour}");
    let count = cache::increment_or_add(&key, 1, Duration::from_hours(2)).await?;

    Ok(count <= LOOKUPS_PER_HOUR)
}

/// Whether a new issue of the project gets a lookup: the project has a repository link that an
/// active installation can read.
pub async fn finds_suspects(project_id: ProjectId) -> laravel::Result<bool> {
    Ok(linked::for_project(project_id).await?.is_some())
}

/// Sets the lookup of the issue to `queued`. In a transaction, the row commits with it.
pub async fn mark_queued(issue_id: IssueId) -> laravel::Result<()> {
    write_state(issue_id, "queued", None).await
}

/// Sets the lookup to `queued` and queues the job. In a transaction, the queue gets the job after
/// the commit.
pub async fn queue(issue_id: IssueId, event_id: Option<Uuid>) -> laravel::Result<()> {
    mark_queued(issue_id).await?;
    FindSuspectCommits {
        issue_id: issue_id.get(),
        event_id,
    }
    .dispatch()
    .await?;

    Ok(())
}

/// Saves a state with no commit, and removes the old commits of the issue.
pub async fn save_state(issue_id: IssueId, status: &str, detail: Option<&str>) -> laravel::Result<()> {
    let (status, detail) = (status.to_owned(), detail.map(str::to_owned));

    transaction::write(async move |_| {
        db::table("issue_suspect_commits")
            .filter(col("issue_id").eq(issue_id))
            .delete()
            .await?;
        write_state(issue_id, &status, detail.as_deref()).await
    })
    .await
}

/// Saves the suspect commits of the issue in place of the old ones. With no commit, the state is
/// `none`.
pub async fn save_found(issue: &Issue, link: &ProjectRepository, suspects: Vec<Suspect>) -> laravel::Result<()> {
    let (issue_id, project_id) = (issue.id, issue.project_id);
    let repository = format!("{}/{}", link.owner, link.name);
    let urls: Vec<String> = suspects
        .iter()
        .map(|suspect| commit_url(link, &suspect.commit.sha))
        .collect();

    transaction::write(async move |_| {
        db::table("issue_suspect_commits")
            .filter(col("issue_id").eq(issue_id))
            .delete()
            .await?;

        for (index, (suspect, url)) in suspects.iter().zip(&urls).enumerate() {
            create!(IssueSuspectCommit {
                issue_id,
                project_id,
                rank: i16::try_from(index + 1).unwrap_or(i16::MAX),
                sha: suspect.commit.sha.clone(),
                repository: repository.clone(),
                url: url.clone(),
                message: suspect.commit.message.clone(),
                author_name: suspect.commit.author_name.clone(),
                author_login: suspect.commit.author_login.clone(),
                committed_at: suspect.commit.committed_at,
                file_path: suspect.file_path.clone(),
                line: suspect.line.and_then(|line| i32::try_from(line).ok()),
                reasons: Json(suspect.reasons.clone()),
                points: suspect.points,
                created_at: Some(laravel::now().timestamp()),
            })
            .await?;
        }

        let (status, detail) = if suspects.is_empty() {
            ("none", Some(NONE))
        } else {
            ("found", None)
        };

        write_state(issue_id, status, detail).await
    })
    .await
}

async fn write_state(issue_id: IssueId, status: &str, detail: Option<&str>) -> laravel::Result<()> {
    db::table("issue_suspect_lookups")
        .upsert(
            values! { issue_id: issue_id, status: status, checked_at: utc::now(), detail: detail },
            ["issue_id"],
            ["status", "checked_at", "detail"],
        )
        .await?;

    Ok(())
}

/// `{web_url}/{owner}/{name}/commit/{sha}`. The URL comes from the saved link and a hex SHA, never
/// from a GitHub answer.
pub fn commit_url(link: &ProjectRepository, sha: &str) -> String {
    format!(
        "{}/{}/{}/commit/{sha}",
        link.web_url.trim_end_matches('/'),
        paths::encode_path(&link.owner),
        paths::encode_path(&link.name)
    )
}

#[derive(Debug, Clone, db::FromRow)]
struct LookupRow {
    status: String,
    checked_at: Timestamp,
    detail: Option<String>,
}

/// The suspect commits of the issue, or `None` when the viewer sees no card: the project has no
/// repository link, or a member reads a link with no installation.
///
/// The value has `status`, `message` (the text of the card, or `null`), `checked_at`, `commits`
/// and `can_refresh`.
pub async fn for_issue(issue: &Issue, viewer: Viewer) -> laravel::Result<Option<Value>> {
    let Some(link) = code_links::link_for(issue.project_id).await? else {
        return Ok(None);
    };

    if linked::for_project(issue.project_id).await?.is_none() {
        let lost = link.access_lost_at.is_some() || installation_is_inactive(&link).await?;

        return Ok(if lost {
            Some(card("no_access", Some(no_access(&link).as_str()), None, &[], false))
        } else if viewer == Viewer::Member {
            None
        } else {
            Some(card("no_installation", Some(NO_INSTALLATION), None, &[], false))
        });
    }

    let issue_id = issue.id;
    let lookup =
        db::query!("SELECT status, checked_at, detail FROM issue_suspect_lookups WHERE issue_id = {issue_id} LIMIT 1")
            .select_as::<LookupRow>()
            .await?
            .into_iter()
            .next();
    let Some(lookup) = lookup else {
        return Ok(Some(card("unchecked", Some(UNCHECKED), None, &[], true)));
    };

    let commits: Vec<Value> = if lookup.status == "found" {
        IssueSuspectCommit::query()
            .filter(IssueSuspectCommit::issue_id.eq(issue_id))
            .order_by(IssueSuspectCommit::rank.asc())
            .get()
            .await?
            .iter()
            .map(commit_fields)
            .collect()
    } else {
        Vec::new()
    };
    let message = match lookup.status.as_str() {
        "found" => None,
        "queued" => Some(QUEUED),
        _ => lookup.detail.as_deref(),
    };

    Ok(Some(card(
        &lookup.status,
        message,
        Some(lookup.checked_at),
        &commits,
        true,
    )))
}

/// Whether the installation of the link is suspended or removed.
async fn installation_is_inactive(link: &ProjectRepository) -> laravel::Result<bool> {
    let Some(installation_id) = link.github_installation_id else {
        return Ok(false);
    };

    Ok(GithubInstallation::find(installation_id)
        .await?
        .is_some_and(|installation| !installation.is_active()))
}

fn card(
    status: &str,
    message: Option<&str>,
    checked_at: Option<Timestamp>,
    commits: &[Value],
    can_refresh: bool,
) -> Value {
    json!({
        "status": status,
        "message": message,
        "checked_at": utc::iso_opt(checked_at),
        "commits": commits,
        "can_refresh": can_refresh,
    })
}

fn commit_fields(commit: &IssueSuspectCommit) -> Value {
    json!({
        "sha": commit.sha,
        "short_sha": commit.sha.get(..7).unwrap_or(&commit.sha),
        "url": commit.url,
        "repository": commit.repository,
        "message": commit.message,
        "author_name": commit.author_name,
        "author_login": commit.author_login,
        "committed_at": utc::iso_opt(commit.committed_at),
        "file_path": commit.file_path,
        "line": commit.line,
        "reasons": commit.reasons.0,
    })
}
