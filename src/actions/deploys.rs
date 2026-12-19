//! The deploy of the REST API: `POST /api/v1/projects/{project}/releases/{version}/deploys`.
//!
//! The route takes the path of the ingest `deploy` item (`docs/ingest-v1.md`, section 12). The
//! rules come from `ingest_core::deploy`, the rows come from `ingest::store::write_deploy`, and the
//! log line for another repository comes from the ingest worker. The schedule then finds the
//! deploy for resolve by commit, as it finds an ingest deploy.

use chrono::DateTime;
use ingest_core::{deploy, normalize};
use laravel::str::Uuid;
use laravel::validation::InvalidInput;
use serde_json::Value;

use crate::ingest::pipeline::worker;
use crate::ingest::store::{self, NewDeploy};
use crate::models::{Deploy, Project, Release};

/// The text of the error for an `id` that is not a UUID.
pub const BAD_ID: &str = "Give the id as a UUID, or leave it out.";

/// A deploy that the route wrote, or found.
#[derive(Debug, Clone)]
pub struct Recorded {
    pub deploy: Deploy,
    pub release: Release,
    /// False for a replay: the project already had a deploy with the same id.
    pub created: bool,
}

/// Records a deploy in the project. `data` is the `data` object of an ingest deploy item, with the
/// release version in `release`. With no `id`, the deploy gets a new UUID. A second request with
/// the same `id` writes nothing and returns the deploy of the first request.
///
/// # Errors
///
/// A validation error (422) with one entry for each field that breaks a rule. Nothing is written
/// then.
pub async fn record(project: &Project, id: Option<&str>, data: &Value) -> laravel::Result<Recorded> {
    let mut errors = InvalidInput::new();
    let client_id = match id {
        None => Some(crate::ingest::http::random_event_id()),
        Some(id) => normalize::uuid(id),
    };
    if client_id.is_none() {
        errors.add("id", BAD_ID);
    }
    let parsed = match deploy::parse_strict(data) {
        Ok(parsed) => Some(parsed),
        Err(invalid) => {
            for deploy::Invalid(field) in invalid {
                errors.add(error_key(field), message(field));
            }
            None
        }
    };
    let (Some(client_id), Some(parsed)) = (client_id, parsed) else {
        return Err(errors.into());
    };

    let received_at = DateTime::from_timestamp(laravel::now().timestamp().as_second(), 0)
        .ok_or_else(|| laravel::Error::msg("the clock is out of range"))?;
    let row = NewDeploy::new(project.id.get(), client_id, parsed, &received_at);
    let created = store::write_deploy(&row, &received_at).await?;
    if created {
        worker::warn_on_other_repository(&row).await;
    }

    let deploy = find(project, &row.client_id).await?;
    let release = Release::find(deploy.release_id)
        .await?
        .ok_or_else(|| laravel::Error::msg("the release of the deploy has no row"))?;

    Ok(Recorded {
        deploy,
        release,
        created,
    })
}

async fn find(project: &Project, client_id: &str) -> laravel::Result<Deploy> {
    let client_id: Uuid = client_id.parse()?;

    Deploy::query()
        .filter(Deploy::project_id.eq(project.id) & Deploy::client_id.eq(client_id))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("the deploy has no row"))
}

/// The key of the field in the body. The release version comes from the path.
fn error_key(field: &str) -> String {
    match field {
        "release" => "version".to_owned(),
        "commit" => "commit.sha".to_owned(),
        field => field.replace('/', "."),
    }
}

fn message(field: &str) -> &'static str {
    match field {
        "release" => "Give the release version that the SDK sends: 1 to 200 characters.",
        "environment" => "Give the environment: 1 to 64 characters.",
        "commit" | "commit/sha" => "Give the commit SHA: 7 to 40 hex characters.",
        "commit/repository" => "Give the repository as owner/name, with at most 200 characters, or leave it out.",
        "name" => "Give a name of 1 to 200 characters, or leave it out.",
        "url" => "Give an http:// or https:// URL of at most 2048 characters, or leave it out.",
        _ => "Give an RFC 3339 time, for example 2026-12-19T10:00:00Z, or leave it out.",
    }
}
