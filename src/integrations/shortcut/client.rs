//! The REST calls to Shortcut (API v3). Each call goes to the fixed host [`ENDPOINT`] through the
//! [`TrackerHttp`] service, with the header `Shortcut-Token: <token>`.
//!
//! A log line or an error text holds the operation and the status only. Never the token, a body or
//! an answer.

use reqwest::{Method, Url};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::integrations::tracker_http::{TrackerHttp, TrackerRequest, TransportError};
use crate::models::ShortcutTeam;

/// The only Shortcut endpoint. It is fixed, so there is no SSRF path.
pub const ENDPOINT: &str = "https://api.app.shortcut.com/api/v3/";

/// Why a Shortcut call failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutError {
    /// No answer in 10 seconds, or no connection.
    Connection,
    /// Shortcut refused the token: `401`.
    Unauthorized,
    /// Shortcut limits the requests of the token: `429`.
    RateLimited,
    /// Another status that is not `2xx`.
    Status(u16),
    /// The answer is not the JSON that Mothtrap expects, or it is too large.
    BadAnswer,
}

/// The workspace of a token, from the member, the teams and the workflows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub name: String,
    pub url_slug: String,
    pub member_name: String,
    /// The default state of the default workflow, for a story with no team.
    pub workflow_state_id: i64,
    /// The teams that are not archived, sorted by name.
    pub teams: Vec<ShortcutTeam>,
}

/// A new story.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewStory<'a> {
    pub name: &'a str,
    pub description: &'a str,
    pub team_id: Option<&'a str>,
    pub workflow_state_id: i64,
    /// The URL of the Mothtrap issue. The story shows it as an external link.
    pub back_url: &'a str,
}

/// A story that Shortcut created.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CreatedStory {
    pub id: u64,
    pub app_url: String,
}

/// Reads the workspace of the token. A failure means that Mothtrap must not save the token.
pub async fn workspace(api_token: &str) -> Result<Workspace, ShortcutError> {
    #[derive(Deserialize)]
    struct Member {
        name: String,
        workspace2: MemberWorkspace,
    }
    #[derive(Deserialize)]
    struct MemberWorkspace {
        name: String,
        url_slug: String,
        default_workflow_id: i64,
    }
    #[derive(Deserialize)]
    struct Group {
        id: String,
        name: String,
        #[serde(default)]
        archived: bool,
        #[serde(default)]
        workflow_ids: Vec<i64>,
        default_workflow_id: Option<i64>,
    }
    #[derive(Deserialize)]
    struct Workflow {
        id: i64,
        default_state_id: i64,
    }

    let member: Member = get(api_token, "Member", "member").await?;
    let (groups, workflows): (Vec<Group>, Vec<Workflow>) = tokio::try_join!(
        get(api_token, "Groups", "groups"),
        get(api_token, "Workflows", "workflows"),
    )?;
    let state_of = |workflow_id: i64| {
        workflows
            .iter()
            .find(|workflow| workflow.id == workflow_id)
            .map(|workflow| workflow.default_state_id)
    };
    let workspace_state = state_of(member.workspace2.default_workflow_id)
        .or_else(|| workflows.first().map(|workflow| workflow.default_state_id))
        .ok_or(ShortcutError::BadAnswer)?;
    let mut teams: Vec<ShortcutTeam> = groups
        .into_iter()
        .filter(|group| !group.archived)
        .map(|group| ShortcutTeam {
            // A team with no workflow of its own uses the default workflow of the workspace.
            workflow_state_id: group
                .default_workflow_id
                .into_iter()
                .chain(group.workflow_ids)
                .find_map(state_of)
                .unwrap_or(workspace_state),
            id: group.id,
            name: group.name,
        })
        .collect();
    teams.sort_by_key(|team| team.name.to_lowercase());

    Ok(Workspace {
        name: member.workspace2.name,
        url_slug: member.workspace2.url_slug,
        member_name: member.name,
        workflow_state_id: workspace_state,
        teams,
    })
}

/// Creates a story of the type "bug".
pub async fn create_story(api_token: &str, story: NewStory<'_>) -> Result<CreatedStory, ShortcutError> {
    let mut body = json!({
        "name": story.name,
        "description": story.description,
        "story_type": "bug",
        "workflow_state_id": story.workflow_state_id,
        "external_links": [story.back_url],
    });

    if let Some(team_id) = story.team_id {
        body["group_id"] = json!(team_id);
    }

    call(api_token, "CreateStory", Method::POST, "stories", Some(body)).await
}

async fn get<T: DeserializeOwned>(api_token: &str, operation: &'static str, path: &str) -> Result<T, ShortcutError> {
    call(api_token, operation, Method::GET, path, None).await
}

/// One REST call. It reads the JSON answer, or maps the status to a [`ShortcutError`].
async fn call<T: DeserializeOwned>(
    api_token: &str,
    operation: &'static str,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Result<T, ShortcutError> {
    let http = laravel::resolve::<TrackerHttp>()
        .await
        .map_err(|_| ShortcutError::Connection)?;
    let url = Url::parse(ENDPOINT)
        .and_then(|endpoint| endpoint.join(path))
        .map_err(|_| ShortcutError::Connection)?;
    let response = http
        .send(TrackerRequest {
            operation,
            method,
            url,
            headers: vec![
                ("shortcut-token", api_token.to_owned()),
                ("user-agent", crate::integrations::github::client::user_agent()),
            ],
            body,
        })
        .await
        .map_err(|error| match error {
            TransportError::Connection => ShortcutError::Connection,
            TransportError::TooLarge => ShortcutError::BadAnswer,
        })?;

    let result = match response.status {
        200..=299 => serde_json::from_slice(&response.body).map_err(|_| ShortcutError::BadAnswer),
        401 => Err(ShortcutError::Unauthorized),
        429 => Err(ShortcutError::RateLimited),
        status => Err(ShortcutError::Status(status)),
    };

    if let Err(error) = &result {
        tracing::info!(operation, status = response.status, error = ?error, "A Shortcut request failed.");
    }

    result
}
