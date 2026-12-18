//! The GraphQL calls to Linear. Each call goes to the fixed endpoint [`ENDPOINT`] through the
//! [`LinearHttp`] service, with the header `Authorization: <api key>`.
//!
//! Linear can answer a refused key with `401`, or with `400` or `200` and an error of the type
//! `AUTHENTICATION_ERROR`. Both give [`LinearError::Unauthorized`]. A log line or an error text holds
//! the operation and the status only. Never the key, a body or an answer.

use reqwest::Url;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::integrations::linear::http::{LinearHttp, LinearRequest, TransportError};
use crate::models::LinearTeam;

/// The only Linear endpoint. It is fixed, so there is no SSRF path.
pub const ENDPOINT: &str = "https://api.linear.app/graphql";

/// The most teams that Mothtrap reads from a workspace.
pub const MAX_TEAMS: usize = 100;

/// Why a Linear call failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinearError {
    /// No answer in 10 seconds, or no connection.
    Connection,
    /// Linear refused the key: `401`, or an `AUTHENTICATION_ERROR`.
    Unauthorized,
    /// Linear limits the requests of the key: `429`, or a `RATELIMITED` error.
    RateLimited,
    /// The team of the create does not exist, or the key cannot see it.
    UnknownTeam,
    /// Another status that is not `2xx`.
    Status(u16),
    /// Linear answered with another GraphQL error. `names_team` is true when an error message
    /// names a team.
    Refused { names_team: bool },
    /// The answer is not the JSON that Mothtrap expects, or it is too large.
    BadAnswer,
}

/// The workspace of a key, from the `viewer`, `organization` and `teams` queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub name: String,
    pub url_key: String,
    pub viewer_name: String,
    /// The teams, sorted by name.
    pub teams: Vec<LinearTeam>,
}

/// A new Linear issue.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CreatedIssue {
    pub id: String,
    /// For example `ENG-42`.
    pub identifier: String,
    pub url: String,
}

const VIEWER: &str = "query Viewer($first: Int!) { viewer { id name } organization { name urlKey } \
                      teams(first: $first) { nodes { id key name } } }";

const ISSUE_CREATE: &str = "mutation IssueCreate($input: IssueCreateInput!) { issueCreate(input: $input) \
                            { success issue { id identifier url } } }";

const ATTACHMENT_LINK_URL: &str = "mutation AttachmentLinkURL($issueId: String!, $url: String!, $title: String) \
                                   { attachmentLinkURL(issueId: $issueId, url: $url, title: $title) { success } }";

/// Reads the workspace of the key. A failure means that Mothtrap must not save the key.
pub async fn workspace(api_key: &str) -> Result<Workspace, LinearError> {
    #[derive(Deserialize)]
    struct Named {
        name: String,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Organization {
        name: String,
        url_key: String,
    }
    #[derive(Deserialize)]
    struct Teams {
        nodes: Vec<LinearTeam>,
    }
    #[derive(Deserialize)]
    struct Data {
        viewer: Named,
        organization: Organization,
        teams: Teams,
    }

    let data: Data = graphql(api_key, "Viewer", VIEWER, json!({ "first": MAX_TEAMS })).await?;
    let mut teams = data.teams.nodes;
    teams.sort_by_key(|team| team.name.to_lowercase());

    Ok(Workspace {
        name: data.organization.name,
        url_key: data.organization.url_key,
        viewer_name: data.viewer.name,
        teams,
    })
}

/// Creates an issue in the team.
pub async fn create_issue(
    api_key: &str,
    team_id: &str,
    title: &str,
    description: &str,
) -> Result<CreatedIssue, LinearError> {
    #[derive(Deserialize)]
    struct Payload {
        success: bool,
        issue: Option<CreatedIssue>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Data {
        issue_create: Payload,
    }

    let variables = json!({ "input": { "teamId": team_id, "title": title, "description": description } });
    let data: Data = graphql(api_key, "IssueCreate", ISSUE_CREATE, variables)
        .await
        .map_err(|error| match error {
            LinearError::Refused { names_team: true } => LinearError::UnknownTeam,
            error => error,
        })?;

    match data.issue_create {
        Payload {
            success: true,
            issue: Some(issue),
        } => Ok(issue),
        _ => Err(LinearError::Refused { names_team: false }),
    }
}

/// Adds the link back to the Mothtrap issue.
pub async fn link_url(api_key: &str, issue_id: &str, url: &str, title: &str) -> Result<(), LinearError> {
    let variables = json!({ "issueId": issue_id, "url": url, "title": title });
    let _: Value = graphql(api_key, "AttachmentLinkURL", ATTACHMENT_LINK_URL, variables).await?;

    Ok(())
}

/// One GraphQL call. It reads `data`, or maps `errors` and the status to a [`LinearError`].
async fn graphql<T: DeserializeOwned>(
    api_key: &str,
    operation: &str,
    query: &str,
    variables: Value,
) -> Result<T, LinearError> {
    let http = laravel::resolve::<LinearHttp>()
        .await
        .map_err(|_| LinearError::Connection)?;
    let url = Url::parse(ENDPOINT).map_err(|_| LinearError::Connection)?;
    let response = http
        .send(LinearRequest {
            url,
            headers: vec![
                ("authorization".to_owned(), api_key.to_owned()),
                ("content-type".to_owned(), "application/json".to_owned()),
                (
                    "user-agent".to_owned(),
                    crate::integrations::github::client::user_agent(),
                ),
            ],
            body: json!({ "operationName": operation, "query": query, "variables": variables }),
        })
        .await
        .map_err(|error| match error {
            TransportError::Connection => LinearError::Connection,
            TransportError::TooLarge => LinearError::BadAnswer,
        })?;
    let answer: Option<Value> = serde_json::from_slice(&response.body).ok();
    let failure = answer
        .as_ref()
        .and_then(|answer| answer.get("errors"))
        .and_then(Value::as_array)
        .filter(|errors| !errors.is_empty())
        .map(|errors| classify(errors));

    let result = match (response.status, failure) {
        (401, _) | (_, Some(Failure::Unauthorized)) => Err(LinearError::Unauthorized),
        (429, _) | (_, Some(Failure::RateLimited)) => Err(LinearError::RateLimited),
        (_, Some(Failure::Other { team })) => Err(LinearError::Refused { names_team: team }),
        (200..=299, None) => answer
            .and_then(|mut answer| answer.get_mut("data").map(Value::take))
            .and_then(|data| serde_json::from_value(data).ok())
            .ok_or(LinearError::BadAnswer),
        (status, None) => Err(LinearError::Status(status)),
    };

    if let Err(error) = &result {
        tracing::info!(operation, status = response.status, error = ?error, "A Linear request failed.");
    }

    result
}

enum Failure {
    Unauthorized,
    RateLimited,
    Other { team: bool },
}

/// The kind of the GraphQL errors. Only the codes and the messages count, never the values.
fn classify(errors: &[Value]) -> Failure {
    let text = |error: &Value, path: &[&str]| {
        path.iter()
            .try_fold(error, |value, key| value.get(*key))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    let mut team = false;

    for error in errors {
        let code = text(error, &["extensions", "code"]);
        let kind = text(error, &["extensions", "type"]);

        if code == "authentication_error" || kind == "authentication error" {
            return Failure::Unauthorized;
        }

        if code == "ratelimited" || kind == "ratelimited" {
            return Failure::RateLimited;
        }

        let message = format!(
            "{} {}",
            text(error, &["message"]),
            text(error, &["extensions", "userPresentableMessage"])
        );
        team |= message.contains("team");
    }

    Failure::Other { team }
}
