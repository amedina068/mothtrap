//! The data of the first-run page of a project: the Mothtrap URL, the browser key, the SDK
//! snippets and the first event. No prop of the page holds the Mothtrap server key, not even masked.
//! The server snippets have a placeholder. The `server_token` flash of a new key replaces it in the
//! browser.

use std::collections::BTreeMap;

use laravel::db;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{Issue, IssueId, KeyKind, KeyScope, ProjectId, ProjectKey};
use crate::services::project_urls;
use crate::services::sdk_snippets::{self, Rendered};
use crate::support::utc;

/// The database holds only the digest of a server key, so each snippet shows this placeholder.
const SERVER_KEY_PLACEHOLDER: &str = "mts_...";

const BROWSER_KEY_PLACEHOLDER: &str = "mtp_...";

/// The Mothtrap URL and browser key. The server key is not in the list.
#[derive(Debug, Clone, Serialize)]
pub struct Connection {
    pub mothtrap: MothtrapConnection,
}

/// The values of the Mothtrap SDKs that a page can show. `browser_key` is `None` when the project
/// has no active browser key.
#[derive(Debug, Clone, Serialize)]
pub struct MothtrapConnection {
    pub url: String,
    pub browser_key: Option<String>,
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
    let browser_key = browser_key(project_id).await?;

    Ok(Connection {
        mothtrap: MothtrapConnection {
            url: project_urls::mothtrap(),
            browser_key,
        },
    })
}

/// The oldest active Mothtrap browser key of the project, or `None`.
pub async fn browser_key(project_id: ProjectId) -> laravel::Result<Option<String>> {
    let key = ProjectKey::query()
        .filter(
            ProjectKey::project_id.eq(project_id)
                & ProjectKey::kind.eq(KeyKind::Rustybar)
                & ProjectKey::scope.eq(KeyScope::Browser)
                & ProjectKey::is_active.eq(true),
        )
        .order_by(ProjectKey::id.asc())
        .first()
        .await?;

    Ok(key.map(|key| key.public_key.to_string()))
}

/// The snippets with the values of the project.
pub async fn snippets(project_id: ProjectId) -> laravel::Result<Rendered> {
    let connection = connection(project_id).await?;

    let values = BTreeMap::from([
        ("MOTHTRAP_URL", connection.mothtrap.url),
        ("SERVER_KEY", SERVER_KEY_PLACEHOLDER.to_owned()),
        (
            "MOTHTRAP_BROWSER_KEY",
            connection
                .mothtrap
                .browser_key
                .unwrap_or_else(|| BROWSER_KEY_PLACEHOLDER.to_owned()),
        ),
    ]);

    sdk_snippets::render(&values)
}

/// The oldest event of the project, or `None`. The `(project_id, received_at)` index of the events
/// table serves the query. The retention deletes old events and keeps their issues, so a project
/// with no event gives its first issue.
pub async fn first_event(project_id: ProjectId) -> laravel::Result<Option<FirstEvent>> {
    let Some(event) = db::query!(
        "SELECT issue_id, received_at FROM events WHERE project_id = {project_id} AND issue_id NOT IN \
         (SELECT id FROM issues WHERE project_id = {project_id} AND deleted_at IS NOT NULL) \
         ORDER BY received_at, id LIMIT 1"
    )
    .select_as::<OldestEvent>()
    .await?
    .into_iter()
    .next() else {
        return first_issue(project_id).await;
    };

    let title = Issue::find_live(event.issue_id).await?.map(|issue| issue.title);

    Ok(Some(FirstEvent {
        issue_id: event.issue_id,
        issue_url: project_urls::issue(project_id, event.issue_id),
        title,
        received_at: utc::iso_opt(Some(event.received_at)),
    }))
}

/// The first issue of the project. The page polls this query while the project has no issue. The
/// ids go up with the time. The order of `first_seen` would read all issues of the project.
async fn first_issue(project_id: ProjectId) -> laravel::Result<Option<FirstEvent>> {
    let issue = Issue::query()
        .filter(Issue::project_id.eq(project_id) & Issue::is_live())
        .order_by(Issue::id.asc())
        .first()
        .await?;

    Ok(issue.map(|issue| FirstEvent {
        issue_id: issue.id,
        issue_url: project_urls::issue(project_id, issue.id),
        received_at: utc::iso_opt(Some(issue.first_seen)),
        title: Some(issue.title),
    }))
}
