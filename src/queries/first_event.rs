//! The data of the first-run page of a project: the Mothtrap URL, the browser key, the SDK
//! snippets, the channels of the alerts and the first event. The page never holds the Mothtrap server key, not even masked. The server snippets show a
//! placeholder, and the Keys page shows a new server key one time.

use std::collections::BTreeMap;

use laravel::db;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::alerts::senders::ChannelType;
use crate::models::{Issue, IssueId, KeyKind, KeyScope, ProjectId, ProjectKey};
use crate::queries::channels;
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

/// Where the alerts of the project go. The target of a channel has no secret part.
#[derive(Debug, Clone, Serialize)]
pub struct Alerts {
    pub has_active_rule: bool,
    pub channels: Vec<AlertChannel>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AlertChannel {
    pub id: i64,
    pub name: String,
    #[serde(rename = "type")]
    pub channel_type: String,
    pub target: String,
    pub is_active: bool,
    pub last_error: Option<String>,
}

pub async fn alerts(project_id: ProjectId) -> laravel::Result<Alerts> {
    let alerts = channels::of_project(project_id).await?;

    Ok(Alerts {
        has_active_rule: alerts.has_active_rule,
        channels: alerts
            .channels
            .into_iter()
            .map(|channel| AlertChannel {
                id: channel.id,
                target: ChannelType::parse(&channel.channel_type)
                    .map(|kind| kind.target(&channel.config))
                    .unwrap_or_default(),
                name: channel.name,
                channel_type: channel.channel_type,
                is_active: channel.is_active,
                last_error: channel.last_error,
            })
            .collect(),
    })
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
