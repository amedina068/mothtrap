//! The REST calls to Jira Cloud (API v3). Each call goes to the site of the connection through the
//! [`TrackerHttp`] service, with HTTP basic authentication: the email and the API token.
//!
//! Jira answers some calls with a bad token as an anonymous call: a list of projects is empty with the
//! status `200`, and a create gives `400`. Only [`myself`] always tells that Jira refused the token.
//! So [`site`] calls it first, and [`create_issue`] calls it after a refused create.
//!
//! A log line holds the operation and the status only. Never the token, a body or an answer.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use reqwest::{Method, Url};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::integrations::jira::document;
use crate::integrations::tracker_http::{TrackerHttp, TrackerRequest, TrackerResponse, TransportError};
use crate::models::{JiraConfig, JiraIssueType, JiraProject};

/// The projects of one page, the most that Jira gives.
const PROJECTS_PER_PAGE: usize = 100;

/// The most pages of projects that Mothtrap reads.
const MAX_PROJECT_PAGES: usize = 10;

/// The most characters of an error text of Jira that a page shows.
const MAX_REASON_CHARS: usize = 300;

/// Why a Jira call failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JiraError {
    /// No answer in 10 seconds, or no connection.
    Connection,
    /// Jira refused the email or the token: `401`.
    Unauthorized,
    /// Jira limits the requests of the account: `429`.
    RateLimited,
    /// Jira did not accept the fields of the issue. The text is the reason of Jira, for example "Team
    /// is required."
    Rejected(String),
    /// Another status that is not `2xx`.
    Status(u16),
    /// The answer is not the JSON that Mothtrap expects, or it is too large.
    BadAnswer,
}

/// A connected account, and the projects where it can create an issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    pub member_name: String,
    /// The projects, sorted by key.
    pub projects: Vec<JiraProject>,
}

/// A new issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewIssue<'a> {
    pub project_id: &'a str,
    pub issue_type_id: &'a str,
    pub summary: &'a str,
    /// The body in Markdown.
    pub body: &'a str,
}

/// An issue that Jira created.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CreatedIssue {
    /// For example `SHOP-42`.
    pub key: String,
}

/// Reads the account and its projects. A failure means that Mothtrap must not save the token.
pub async fn site(config: &JiraConfig) -> Result<Site, JiraError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Page {
        values: Vec<JiraProject>,
        #[serde(default)]
        is_last: bool,
    }

    let member_name = myself(config).await?;
    let mut projects = Vec::new();

    for page in 0..MAX_PROJECT_PAGES {
        let path = format!(
            "project/search?action=create&orderBy=key&maxResults={PROJECTS_PER_PAGE}&startAt={}",
            page * PROJECTS_PER_PAGE
        );
        let page: Page = read(&call(config, "Projects", Method::GET, &path, None).await?)?;
        let last = page.is_last || page.values.is_empty();
        projects.extend(page.values);

        if last {
            break;
        }
    }

    projects.sort_by(|a, b| a.key.cmp(&b.key));

    Ok(Site { member_name, projects })
}

/// The name of the account of the token.
pub async fn myself(config: &JiraConfig) -> Result<String, JiraError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Myself {
        display_name: String,
    }

    let myself: Myself = read(&call(config, "Myself", Method::GET, "myself", None).await?)?;

    Ok(myself.display_name)
}

/// The issue types that a person can create in the project. An epic and a subtask are not in the list:
/// an epic holds other issues, and a subtask needs a parent.
pub async fn issue_types(config: &JiraConfig, project_id: &str) -> Result<Vec<JiraIssueType>, JiraError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Page {
        issue_types: Vec<Row>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Row {
        id: String,
        name: String,
        #[serde(default)]
        subtask: bool,
        #[serde(default)]
        hierarchy_level: i64,
    }

    let path = format!("issue/createmeta/{project_id}/issuetypes?maxResults=200");
    let page: Page = read(&call(config, "IssueTypes", Method::GET, &path, None).await?)?;

    Ok(page
        .issue_types
        .into_iter()
        .filter(|row| !row.subtask && row.hierarchy_level == 0)
        .map(|row| JiraIssueType {
            id: row.id,
            name: row.name,
        })
        .collect())
}

/// Creates an issue. The summary has one line, because Jira refuses a line break in it.
pub async fn create_issue(config: &JiraConfig, issue: NewIssue<'_>) -> Result<CreatedIssue, JiraError> {
    let body = json!({ "fields": {
        "project": { "id": issue.project_id },
        "issuetype": { "id": issue.issue_type_id },
        "summary": issue.summary.split_whitespace().collect::<Vec<_>>().join(" "),
        "description": document::from_markdown(issue.body),
    } });
    let response = send(config, "CreateIssue", Method::POST, "issue", Some(body)).await?;

    if !matches!(response.status, 400 | 403 | 404) {
        return read(&checked("CreateIssue", response)?);
    }

    // A revoked token also gives one of these statuses, with a text about the project.
    myself(config).await?;

    Err(reason(&response.body).map_or(JiraError::Status(response.status), JiraError::Rejected))
}

/// Adds the link back to the Mothtrap issue.
pub async fn link_url(config: &JiraConfig, issue_key: &str, url: &str, title: &str) -> Result<(), JiraError> {
    let body = json!({ "object": { "url": url, "title": title } });

    call(
        config,
        "RemoteLink",
        Method::POST,
        &format!("issue/{issue_key}/remotelink"),
        Some(body),
    )
    .await
    .map(|_| ())
}

/// The error texts of Jira in one line, or `None`. They name the fields that the project needs, so an
/// admin can repair the settings.
fn reason(body: &[u8]) -> Option<String> {
    let answer: Value = serde_json::from_slice(body).ok()?;
    let messages = answer
        .get("errorMessages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    let fields = answer
        .get("errors")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|errors| errors.values());
    let text: Vec<&str> = messages.chain(fields).filter_map(Value::as_str).collect();
    let text: String = text
        .join(" ")
        .chars()
        .map(|char| if char.is_control() { ' ' } else { char })
        .take(MAX_REASON_CHARS)
        .collect();
    let text = text.trim();

    (!text.is_empty()).then(|| text.to_owned())
}

fn read<T: DeserializeOwned>(response: &TrackerResponse) -> Result<T, JiraError> {
    serde_json::from_slice(&response.body).map_err(|_| JiraError::BadAnswer)
}

/// One REST call with a `2xx` answer.
async fn call(
    config: &JiraConfig,
    operation: &'static str,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Result<TrackerResponse, JiraError> {
    checked(operation, send(config, operation, method, path, body).await?)
}

/// The answer, or the error of its status.
fn checked(operation: &'static str, response: TrackerResponse) -> Result<TrackerResponse, JiraError> {
    let error = match response.status {
        200..=299 => return Ok(response),
        401 => JiraError::Unauthorized,
        429 => JiraError::RateLimited,
        status => JiraError::Status(status),
    };

    tracing::info!(operation, status = response.status, "A Jira request failed.");

    Err(error)
}

async fn send(
    config: &JiraConfig,
    operation: &'static str,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Result<TrackerResponse, JiraError> {
    let http = laravel::resolve::<TrackerHttp>()
        .await
        .map_err(|_| JiraError::Connection)?;
    let url = Url::parse(&format!("https://{}/rest/api/3/{path}", config.site)).map_err(|_| JiraError::Connection)?;
    let credentials = STANDARD.encode(format!("{}:{}", config.email, config.api_token));

    http.send(TrackerRequest {
        operation,
        method,
        url,
        headers: vec![
            ("authorization", format!("Basic {credentials}")),
            ("accept", "application/json".to_owned()),
            ("user-agent", crate::integrations::github::client::user_agent()),
        ],
        body,
    })
    .await
    .map_err(|error| {
        tracing::info!(operation, error = ?error, "A Jira request got no answer.");

        match error {
            TransportError::Connection => JiraError::Connection,
            TransportError::TooLarge => JiraError::BadAnswer,
        }
    })
}
