//! The GitHub webhook of the GitHub App: the signature check and the events.
//!
//! - `X-Hub-Signature-256` is an HMAC-SHA256 of the raw body with the webhook secret of the app.
//!   The handler checks it in constant time (`ring::hmac::verify`) before it parses the JSON.
//! - `github_webhook_deliveries` keeps the `X-GitHub-Delivery` id of each delivery for 7 days. A
//!   second delivery with the same id does nothing.
//! - The events of v0.6 slice G3: `ping`, `installation`, `installation_repositories` and
//!   `repository`. A change touches only the rows of the installation that a Mothtrap
//!   organization claimed. An installation that no organization claimed gets `202` and no other
//!   action.
//! - The events of slice G6 (resolve by commit, path A): a `push` to a branch, and a
//!   `pull_request` that is `closed` with `merged = true`. The handler reads the fix references
//!   and queues `ApplyCommitReferences` only when a repository link has the installation, the
//!   repository id and the branch as its default branch. The job does the writes.

use laravel::db::{self, col, values};
use laravel::model::update;
use laravel::time::civil;
use ring::hmac;
use serde_json::Value;

use crate::jobs::apply_commit_references::{self, ApplyCommitReferences, FixCommit, MAX_REFERENCES};
use crate::models::{GithubApp, GithubInstallation, ReferenceSource};
use crate::support::utc;

/// The most bytes of a webhook body.
pub const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

/// The longest delivery id that the table keeps.
pub const MAX_DELIVERY_ID: usize = 64;

/// What the webhook did with a delivery. The text goes into `github_webhook_deliveries.result`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The event changed the rows of an installation, or was a `ping`.
    Handled,
    /// The event has fix references for a linked repository. The queue has the job.
    Queued,
    /// The event is for an installation that no Mothtrap organization claimed.
    Unclaimed,
    /// Mothtrap does not use this event or this action.
    Ignored,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Handled => "handled",
            Self::Queued => "queued",
            Self::Unclaimed => "unclaimed",
            Self::Ignored => "ignored",
        }
    }
}

/// Whether `signature` (`sha256=<hex>`) is the HMAC-SHA256 of the body with the secret. The
/// compare runs in constant time. An empty secret verifies nothing.
pub fn verify(secret: &str, body: &[u8], signature: &str) -> bool {
    if secret.is_empty() {
        return false;
    }

    let Some(hex_signature) = signature.trim().strip_prefix("sha256=") else {
        return false;
    };
    let Ok(expected) = hex::decode(hex_signature) else {
        return false;
    };
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());

    hmac::verify(&key, body, &expected).is_ok()
}

/// The `sha256=<hex>` signature of a body. The tests sign their deliveries with it.
pub fn sign(secret: &str, body: &[u8]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());

    format!("sha256={}", hex::encode(hmac::sign(&key, body).as_ref()))
}

/// Handles one verified event.
pub async fn handle(app: &GithubApp, event: &str, payload: &Value) -> laravel::Result<Outcome> {
    match event {
        "ping" => Ok(Outcome::Handled),
        "installation" => installation(app, payload).await,
        "installation_repositories" => installation_repositories(app, payload).await,
        "repository" => repository(app, payload).await,
        "push" => push(app, payload).await,
        "pull_request" => pull_request(app, payload).await,
        _ => Ok(Outcome::Ignored),
    }
}

/// A push to a branch. Each commit with a fix reference counts, oldest first.
async fn push(app: &GithubApp, payload: &Value) -> laravel::Result<Outcome> {
    let Some(installation) = claimed(app, payload).await? else {
        return Ok(Outcome::Unclaimed);
    };
    let Some(branch) = payload["ref"]
        .as_str()
        .and_then(|name| name.strip_prefix("refs/heads/"))
    else {
        return Ok(Outcome::Ignored);
    };
    let commits: Vec<FixCommit> = payload["commits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|commit| {
            let message = commit["message"].as_str()?;

            FixCommit::new(
                commit["id"].as_str()?,
                message,
                message,
                commit["author"]["username"].as_str(),
                None,
            )
        })
        .take(MAX_REFERENCES)
        .collect();

    queue(&installation, payload, branch, ReferenceSource::Push, commits).await
}

/// A pull request that is merged. The title and the body give the fix references, and the merge
/// commit gives the SHA. The base branch must be the default branch of the link.
async fn pull_request(app: &GithubApp, payload: &Value) -> laravel::Result<Outcome> {
    let Some(installation) = claimed(app, payload).await? else {
        return Ok(Outcome::Unclaimed);
    };
    let pull = &payload["pull_request"];

    if action(payload) != "closed" || pull["merged"].as_bool() != Some(true) {
        return Ok(Outcome::Ignored);
    }

    let (Some(branch), Some(sha), Some(title)) = (
        pull["base"]["ref"].as_str(),
        pull["merge_commit_sha"].as_str(),
        pull["title"].as_str(),
    ) else {
        return Ok(Outcome::Ignored);
    };
    let text = format!("{title}\n\n{}", pull["body"].as_str().unwrap_or_default());
    let commits: Vec<FixCommit> = FixCommit::new(
        sha,
        &text,
        title,
        pull["user"]["login"].as_str(),
        pull["number"].as_i64(),
    )
    .into_iter()
    .collect();

    queue(&installation, payload, branch, ReferenceSource::PullRequest, commits).await
}

/// Queues `ApplyCommitReferences` when the commits have fix references and a repository link has
/// the installation, the repository id and the branch as its default branch.
async fn queue(
    installation: &GithubInstallation,
    payload: &Value,
    branch: &str,
    source: ReferenceSource,
    commits: Vec<FixCommit>,
) -> laravel::Result<Outcome> {
    let Some(repository_id) = payload["repository"]["id"].as_i64() else {
        return Ok(Outcome::Ignored);
    };

    if commits.is_empty()
        || apply_commit_references::linked_projects(installation.id, repository_id, branch)
            .await?
            .is_empty()
    {
        return Ok(Outcome::Ignored);
    }

    ApplyCommitReferences {
        installation_id: installation.id,
        repository_id,
        branch: branch.to_owned(),
        source,
        commits,
    }
    .dispatch()
    .await?;

    Ok(Outcome::Queued)
}

async fn installation(app: &GithubApp, payload: &Value) -> laravel::Result<Outcome> {
    let Some(mut row) = claimed(app, payload).await? else {
        return Ok(Outcome::Unclaimed);
    };
    let now = laravel::now().timestamp();

    match action(payload) {
        "deleted" => {
            update!(row { removed_at: Some(now) }).await?;
        }
        "suspend" => {
            update!(row {
                suspended_at: Some(now)
            })
            .await?;
        }
        "unsuspend" => {
            update!(row {
                suspended_at: None::<laravel::time::Timestamp>
            })
            .await?;
        }
        _ => return Ok(Outcome::Ignored),
    }

    Ok(Outcome::Handled)
}

async fn installation_repositories(app: &GithubApp, payload: &Value) -> laravel::Result<Outcome> {
    let Some(mut row) = claimed(app, payload).await? else {
        return Ok(Outcome::Unclaimed);
    };
    let ids = |key: &str| -> Vec<i64> {
        payload[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|repository| repository["id"].as_i64())
            .collect()
    };

    if let Some(selection) = payload["repository_selection"].as_str()
        && matches!(selection, "all" | "selected")
        && selection != row.repository_selection
    {
        update!(row {
            repository_selection: selection.to_owned()
        })
        .await?;
    }

    match action(payload) {
        "removed" => {
            set_access_lost(row.id, &ids("repositories_removed"), Some(utc::now())).await?;
        }
        "added" => set_access_lost(row.id, &ids("repositories_added"), None).await?,
        _ => return Ok(Outcome::Ignored),
    }

    Ok(Outcome::Handled)
}

async fn repository(app: &GithubApp, payload: &Value) -> laravel::Result<Outcome> {
    let Some(row) = claimed(app, payload).await? else {
        return Ok(Outcome::Unclaimed);
    };
    let Some(repository_id) = payload["repository"]["id"].as_i64() else {
        return Ok(Outcome::Ignored);
    };

    match action(payload) {
        "renamed" | "transferred" => {
            let (Some(owner), Some(name)) = (
                payload["repository"]["owner"]["login"].as_str(),
                payload["repository"]["name"].as_str(),
            ) else {
                return Ok(Outcome::Ignored);
            };

            db::table("project_repositories")
                .filter(col("github_installation_id").eq(row.id))
                .filter(col("github_repository_id").eq(repository_id))
                .update(values! { owner: owner, name: name, updated_at: utc::now() })
                .await?;
        }
        "deleted" => set_access_lost(row.id, &[repository_id], Some(utc::now())).await?,
        _ => return Ok(Outcome::Ignored),
    }

    Ok(Outcome::Handled)
}

/// The installation row of the event, when a Mothtrap organization claimed it.
async fn claimed(app: &GithubApp, payload: &Value) -> laravel::Result<Option<GithubInstallation>> {
    let Some(installation_id) = payload["installation"]["id"].as_i64() else {
        return Ok(None);
    };

    GithubInstallation::query()
        .filter(GithubInstallation::github_app_id.eq(app.id) & GithubInstallation::installation_id.eq(installation_id))
        .first()
        .await
}

async fn set_access_lost(
    installation_row: i64,
    repository_ids: &[i64],
    at: Option<civil::DateTime>,
) -> laravel::Result<()> {
    if repository_ids.is_empty() {
        return Ok(());
    }

    db::table("project_repositories")
        .filter(col("github_installation_id").eq(installation_row))
        .filter(col("github_repository_id").is_in(repository_ids))
        .update(values! { access_lost_at: at, updated_at: utc::now() })
        .await?;

    Ok(())
}

fn action(payload: &Value) -> &str {
    payload["action"].as_str().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signature_verifies_only_with_the_secret_and_the_body() {
        let signature = sign("s3cret", b"{}");

        assert!(verify("s3cret", b"{}", &signature));
        assert!(!verify("other", b"{}", &signature));
        assert!(!verify("s3cret", b"{ }", &signature));
        assert!(!verify("s3cret", b"{}", signature.trim_start_matches("sha256=")));
        assert!(!verify("s3cret", b"{}", "sha256=zz"));
        assert!(!verify("", b"{}", &sign("", b"{}")));
    }
}
