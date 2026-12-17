//! The data of the first-run page of a project: the DSN, the Rollbar browser token, the SDK
//! snippets and the first event. The page never holds the Rollbar server token, not even masked.
//! The server snippets show a placeholder, and the Keys page shows a new server token one time.

use std::collections::BTreeMap;

use laravel::db;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{Issue, IssueId, KeyKind, KeyScope, ProjectId, ProjectKey};
use crate::services::project_urls::{self, RollbarUrls};
use crate::services::sdk_snippets::{self, Rendered};
use crate::support::utc;

const SERVER_TOKEN_PLACEHOLDER: &str = "<post_server_item token>";

const CLIENT_TOKEN_PLACEHOLDER: &str = "<post_client_item token>";

/// The DSN and the Rollbar URLs. The server token is not in the list.
#[derive(Debug, Clone, Serialize)]
pub struct Connection {
    pub dsn: Option<String>,
    pub rollbar: RollbarUrls,
}

#[derive(Debug, Clone, Serialize)]
pub struct FirstEvent {
    pub issue_id: IssueId,
    pub issue_url: String,
    pub title: Option<String>,
    pub received_at: Option<String>,
}

#[derive(db::FromRow)]
struct OldestEvent {
    issue_id: IssueId,
    received_at: Timestamp,
}

pub async fn connection(project_id: ProjectId) -> laravel::Result<Connection> {
    let sentry = ProjectKey::query()
        .filter(
            ProjectKey::project_id.eq(project_id)
                & ProjectKey::kind.eq(KeyKind::Sentry)
                & ProjectKey::is_active.eq(true),
        )
        .order_by(ProjectKey::id.asc())
        .first()
        .await?;

    Ok(Connection {
        dsn: sentry.map(|key| project_urls::dsn(&key.public_key, project_id)),
        rollbar: project_urls::rollbar(),
    })
}

/// The oldest active `post_client_item` token of the project. A project without one gets `None`:
/// the server token is never the fallback.
pub async fn client_token(project_id: ProjectId) -> laravel::Result<Option<String>> {
    let token = ProjectKey::query()
        .filter(
            ProjectKey::project_id.eq(project_id)
                & ProjectKey::kind.eq(KeyKind::Rollbar)
                & ProjectKey::scope.eq(KeyScope::PostClientItem)
                & ProjectKey::is_active.eq(true),
        )
        .order_by(ProjectKey::id.asc())
        .first()
        .await?;

    Ok(token.map(|token| token.public_key.to_string()))
}

/// The snippets with the values of the project.
pub async fn snippets(project_id: ProjectId) -> laravel::Result<Rendered> {
    let dsn = connection(project_id).await?.dsn.unwrap_or_default();
    let sentry_key = dsn
        .split_once("://")
        .and_then(|(_, rest)| rest.split_once('@'))
        .map(|(key, _)| key.to_owned())
        .unwrap_or_default();
    let client_token = client_token(project_id)
        .await?
        .unwrap_or_else(|| CLIENT_TOKEN_PLACEHOLDER.to_owned());
    let rollbar = project_urls::rollbar();

    let values = BTreeMap::from([
        ("DSN", dsn),
        ("SENTRY_KEY", sentry_key),
        ("ENVELOPE_URL", project_urls::envelope(project_id)),
        ("ROLLBAR_TOKEN", SERVER_TOKEN_PLACEHOLDER.to_owned()),
        ("ROLLBAR_CLIENT_TOKEN", client_token),
        ("ROLLBAR_ENDPOINT", rollbar.endpoint),
        ("ROLLBAR_ITEM_URL", rollbar.item_url),
    ]);

    sdk_snippets::render(&values)
}

/// The oldest event of the project, or `None`. The `(project_id, received_at)` index of the events
/// table serves the query.
pub async fn first_event(project_id: ProjectId) -> laravel::Result<Option<FirstEvent>> {
    let Some(event) = db::query!(
        "SELECT issue_id, received_at FROM events WHERE project_id = {project_id} \
         ORDER BY received_at, id LIMIT 1"
    )
    .select_as::<OldestEvent>()
    .await?
    .into_iter()
    .next() else {
        return Ok(None);
    };

    let title = Issue::find(event.issue_id).await?.map(|issue| issue.title);

    Ok(Some(FirstEvent {
        issue_id: event.issue_id,
        issue_url: project_urls::issue(project_id, event.issue_id),
        title,
        received_at: utc::iso_opt(Some(event.received_at)),
    }))
}
