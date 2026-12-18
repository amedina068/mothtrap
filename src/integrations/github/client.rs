//! The REST calls to GitHub. Each call goes through the SSRF guard and the [`GithubHttp`] service.
//!
//! - A `3xx` answer is never followed. It is [`GithubError::Moved`].
//! - A `403` or `429` with `x-ratelimit-remaining: 0` or `retry-after` is
//!   [`GithubError::RateLimited`], with the time of the reset.
//! - A log line or an error text holds the status and the ids only. Never a token, a key, a body
//!   or an answer.

use reqwest::{Method, Url};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::integrations::github::guard::{self, HostRules};
use crate::integrations::github::http::{GithubHttp, GithubRequest, GithubResponse, TransportError};
use crate::integrations::github::jwt;
use crate::models::GithubApp;

/// The version of the GitHub REST API that Mothtrap uses.
pub const API_VERSION: &str = "2022-11-28";

/// Why a GitHub call failed. The text is safe to show and to log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GithubError {
    /// The SSRF guard refused the address.
    Refused(String),
    /// No answer in time, or no connection.
    Connection,
    /// The answer is bigger than 2 MiB.
    TooLarge,
    /// `APP_KEY` cannot read the credentials, or the private key is not valid.
    KeyUnreadable,
    /// `401`: GitHub refused the token.
    Unauthorized,
    /// `403` with no rate limit.
    Forbidden,
    /// `404`.
    NotFound,
    /// `422`.
    Unprocessable,
    /// A `3xx` answer. The client does not follow it.
    Moved,
    /// GitHub limits the requests. `reset_at` is the Unix time of the reset, when GitHub sent it.
    RateLimited { reset_at: Option<i64> },
    /// Another status.
    Status(u16),
    /// The answer is not the JSON that Mothtrap expects.
    BadAnswer,
}

impl std::fmt::Display for GithubError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(message) => f.write_str(message),
            Self::Connection => f.write_str("GitHub did not answer in time."),
            Self::TooLarge => f.write_str("The answer of GitHub is too large."),
            Self::KeyUnreadable => {
                f.write_str("Mothtrap cannot read the private key of the GitHub App. Create the GitHub App again.")
            }
            Self::Unauthorized => f.write_str("GitHub refused the credentials of the GitHub App."),
            Self::Forbidden => f.write_str("The GitHub App has no permission for this request."),
            Self::NotFound => f.write_str("GitHub did not find the item. The GitHub App can have no access to it."),
            Self::Unprocessable => f.write_str("GitHub refused the request."),
            Self::Moved => f.write_str("GitHub moved the item."),
            Self::RateLimited {
                reset_at: Some(reset_at),
            } => write!(
                f,
                "GitHub limits the requests of this installation. Try again after {} UTC.",
                clock_time(*reset_at)
            ),
            Self::RateLimited { reset_at: None } => {
                f.write_str("GitHub limits the requests of this installation. Try again later.")
            }
            Self::Status(status) => write!(f, "GitHub answered with the status {status}."),
            Self::BadAnswer => f.write_str("The answer of GitHub is not valid."),
        }
    }
}

impl std::error::Error for GithubError {}

/// How a request proves who it is.
#[derive(Clone)]
pub enum Auth {
    None,
    /// The JWT of the app.
    App(String),
    /// An installation token or a user token.
    Token(String),
}

/// One call to GitHub for an app. `base` is the `api_url` or the `web_url` of the app.
pub async fn call<T: DeserializeOwned>(
    app_web_url: &str,
    method: Method,
    url: &str,
    auth: &Auth,
    body: Option<&Value>,
) -> Result<T, GithubError> {
    let response = send(app_web_url, method, url, auth, body).await?;

    serde_json::from_slice(&response.body).map_err(|_| GithubError::BadAnswer)
}

/// One call to GitHub, with the answer. A status that is not `2xx` is an error.
pub async fn send(
    app_web_url: &str,
    method: Method,
    url: &str,
    auth: &Auth,
    body: Option<&Value>,
) -> Result<GithubResponse, GithubError> {
    send_accepting(app_web_url, method, url, auth, body, "application/vnd.github+json").await
}

/// One call to the OAuth routes of the web host. They answer JSON only for `application/json`.
pub async fn call_oauth<T: DeserializeOwned>(app_web_url: &str, url: &str, body: &Value) -> Result<T, GithubError> {
    let response = send_accepting(
        app_web_url,
        Method::POST,
        url,
        &Auth::None,
        Some(body),
        "application/json",
    )
    .await?;

    serde_json::from_slice(&response.body).map_err(|_| GithubError::BadAnswer)
}

async fn send_accepting(
    app_web_url: &str,
    method: Method,
    url: &str,
    auth: &Auth,
    body: Option<&Value>,
    accept: &str,
) -> Result<GithubResponse, GithubError> {
    let http = laravel::resolve::<GithubHttp>()
        .await
        .map_err(|_| GithubError::Connection)?;
    let url = Url::parse(url).map_err(|_| GithubError::Refused("The GitHub address is not valid.".to_owned()))?;
    let pin = guard::check(&http, &HostRules::for_web_url(app_web_url), &url)
        .await
        .map_err(|refused| GithubError::Refused(refused.0))?;
    let mut headers = vec![
        ("accept".to_owned(), accept.to_owned()),
        ("user-agent".to_owned(), user_agent()),
        ("x-github-api-version".to_owned(), API_VERSION.to_owned()),
    ];

    match auth {
        Auth::None => {}
        Auth::App(token) | Auth::Token(token) => headers.push(("authorization".to_owned(), format!("Bearer {token}"))),
    }

    if body.is_some() {
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
    }

    let path = url.path().to_owned();
    let response = http
        .send(GithubRequest {
            method: method.clone(),
            url,
            pin,
            headers,
            body: body.map(Value::to_string),
        })
        .await
        .map_err(|error| match error {
            TransportError::Connection => GithubError::Connection,
            TransportError::TooLarge => GithubError::TooLarge,
        })?;

    if (200..300).contains(&response.status) {
        return Ok(response);
    }

    tracing::info!(method = %method, path = %path, status = response.status, "A GitHub request failed.");

    Err(error_for(&response))
}

/// The error of an answer that is not `2xx`.
pub fn error_for(response: &GithubResponse) -> GithubError {
    let limited = response.header("x-ratelimit-remaining") == Some("0") || response.header("retry-after").is_some();

    match response.status {
        300..=399 => GithubError::Moved,
        401 => GithubError::Unauthorized,
        403 | 429 if limited => GithubError::RateLimited {
            reset_at: reset_at(response),
        },
        429 => GithubError::RateLimited { reset_at: None },
        403 => GithubError::Forbidden,
        404 => GithubError::NotFound,
        422 => GithubError::Unprocessable,
        status => GithubError::Status(status),
    }
}

/// The Unix time when GitHub takes requests again: `retry-after` seconds from now, else
/// `x-ratelimit-reset`.
fn reset_at(response: &GithubResponse) -> Option<i64> {
    let now = laravel::now().timestamp().as_second();

    response
        .header("retry-after")
        .and_then(|seconds| seconds.trim().parse::<i64>().ok())
        .map(|seconds| now + seconds)
        .or_else(|| {
            response
                .header("x-ratelimit-reset")
                .and_then(|reset| reset.trim().parse::<i64>().ok())
        })
}

/// `mothtrap/<version>`.
pub fn user_agent() -> String {
    format!("mothtrap/{}", env!("CARGO_PKG_VERSION"))
}

/// The JWT of the app, signed now.
pub fn app_jwt(app: &GithubApp) -> Result<String, GithubError> {
    let credentials = app.read_credentials().map_err(|_| GithubError::KeyUnreadable)?;

    jwt::app_token(
        &app.client_id,
        &credentials.private_key,
        laravel::now().timestamp().as_second(),
    )
    .map_err(|_| GithubError::KeyUnreadable)
}

/// A repository as GitHub describes it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Repository {
    pub id: i64,
    pub name: String,
    pub full_name: String,
    pub owner: Account,
    #[serde(default)]
    pub private: bool,
    #[serde(default)]
    pub default_branch: Option<String>,
}

impl Repository {
    /// The `owner/name` parts.
    pub fn owner_login(&self) -> &str {
        &self.owner.login
    }
}

/// A user or an organization on GitHub.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Account {
    pub login: String,
    #[serde(rename = "type", default)]
    pub account_type: Option<String>,
}

/// `GET /app` with the JWT. The `date` header of the answer lets `doctor` find a clock skew.
pub async fn get_app(app: &GithubApp) -> Result<GithubResponse, GithubError> {
    let jwt = app_jwt(app)?;

    send(
        &app.web_url,
        Method::GET,
        &format!("{}/app", app.api_url),
        &Auth::App(jwt),
        None,
    )
    .await
}

/// `GET /repos/{owner}/{repo}/commits/{sha}`: the full SHA of a commit.
pub async fn commit_sha(
    app: &GithubApp,
    token: &str,
    owner: &str,
    name: &str,
    sha: &str,
) -> Result<String, GithubError> {
    #[derive(Deserialize)]
    struct Commit {
        sha: String,
    }

    let url = format!(
        "{}/repos/{}/{}/commits/{}",
        app.api_url,
        segment(owner),
        segment(name),
        segment(sha)
    );
    let commit: Commit = call(&app.web_url, Method::GET, &url, &Auth::Token(token.to_owned()), None).await?;

    Ok(commit.sha)
}

/// `GET /repositories/{id}`: the repository by its id, also after a rename.
pub async fn repository(app: &GithubApp, token: &str, repository_id: i64) -> Result<Repository, GithubError> {
    let url = format!("{}/repositories/{repository_id}", app.api_url);

    call(&app.web_url, Method::GET, &url, &Auth::Token(token.to_owned()), None).await
}

/// `GET /installation/repositories`: the repositories that the installation can read, at most
/// 1,000.
pub async fn installation_repositories(app: &GithubApp, token: &str) -> Result<Vec<Repository>, GithubError> {
    #[derive(Deserialize)]
    struct Page {
        repositories: Vec<Repository>,
    }

    let mut repositories = Vec::new();

    for page in 1..=10 {
        let url = format!("{}/installation/repositories?per_page=100&page={page}", app.api_url);
        let answer: Page = call(&app.web_url, Method::GET, &url, &Auth::Token(token.to_owned()), None).await?;
        let count = answer.repositories.len();
        repositories.extend(answer.repositories);

        if count < 100 {
            break;
        }
    }

    Ok(repositories)
}

/// An issue that GitHub created.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CreatedIssue {
    pub number: i64,
    #[serde(default)]
    pub html_url: Option<String>,
}

/// `POST /repos/{owner}/{repo}/issues`: a new issue with the title and the body.
pub async fn create_issue(
    app: &GithubApp,
    token: &str,
    owner: &str,
    name: &str,
    title: &str,
    body: &str,
) -> Result<CreatedIssue, GithubError> {
    let url = format!("{}/repos/{}/{}/issues", app.api_url, segment(owner), segment(name));
    let payload = serde_json::json!({ "title": title, "body": body });

    call(
        &app.web_url,
        Method::POST,
        &url,
        &Auth::Token(token.to_owned()),
        Some(&payload),
    )
    .await
}

/// One commit of the commit list of a file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ListedCommit {
    pub sha: String,
    pub commit: CommitDetail,
    /// The GitHub user of the author. `null` when the email matches no user.
    #[serde(default)]
    pub author: Option<Account>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CommitDetail {
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub author: Option<GitAuthor>,
}

/// The git author of a commit. Mothtrap reads the name and the date, never the email.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GitAuthor {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
}

/// `GET /repos/{owner}/{repo}/commits?sha=&path=&since=&per_page=10`: the newest 10 commits that
/// changed the file at `path`, up to the commit `sha` and after `since`.
pub async fn commits_for_path(
    app: &GithubApp,
    token: &str,
    owner: &str,
    name: &str,
    sha: &str,
    path: &str,
    since: &str,
) -> Result<Vec<ListedCommit>, GithubError> {
    let query: String = form_urlencoded::Serializer::new(String::new())
        .append_pair("sha", sha)
        .append_pair("path", path)
        .append_pair("since", since)
        .append_pair("per_page", "10")
        .finish();
    let url = format!(
        "{}/repos/{}/{}/commits?{query}",
        app.api_url,
        segment(owner),
        segment(name)
    );

    call(&app.web_url, Method::GET, &url, &Auth::Token(token.to_owned()), None).await
}

/// The most commits of one page of a compare. GitHub allows no more.
pub const COMPARE_PER_PAGE: usize = 100;

/// One page of a compare of two commits.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Comparison {
    /// `ahead`, `behind`, `diverged` or `identical`: the head compared to the base.
    pub status: String,
    #[serde(default)]
    pub total_commits: usize,
    /// The commits of the page, oldest first.
    #[serde(default)]
    pub commits: Vec<ListedCommit>,
}

/// `GET /repos/{owner}/{repo}/compare/{base}...{head}?per_page=100&page=`: one page of the commits
/// that `head` has and `base` does not have, oldest first. The first page also holds the changed
/// files. Mothtrap does not read them.
pub async fn compare(
    app: &GithubApp,
    token: &str,
    owner: &str,
    name: &str,
    base: &str,
    head: &str,
    page: usize,
) -> Result<Comparison, GithubError> {
    let url = format!(
        "{}/repos/{}/{}/compare/{}...{}?per_page={COMPARE_PER_PAGE}&page={page}",
        app.api_url,
        segment(owner),
        segment(name),
        segment(base),
        segment(head)
    );

    call(&app.web_url, Method::GET, &url, &Auth::Token(token.to_owned()), None).await
}

/// One range of a blame: the lines from `starting_line` to `ending_line` came from `commit`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlameRange {
    pub starting_line: u32,
    pub ending_line: u32,
    pub commit: BlameCommit,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlameCommit {
    pub oid: String,
    #[serde(default)]
    pub message_headline: String,
    #[serde(default)]
    pub committed_date: Option<String>,
    #[serde(default)]
    pub author: Option<BlameAuthor>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct BlameAuthor {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub user: Option<Account>,
}

/// The GraphQL query of a blame. Each value comes in as a variable, never in the query text.
const BLAME_QUERY: &str = "query($owner: String!, $name: String!, $expression: String!, $path: String!) { \
repository(owner: $owner, name: $name) { object(expression: $expression) { ... on Commit { \
blame(path: $path) { ranges { startingLine endingLine commit { oid messageHeadline committedDate \
author { name user { login } } } } } } } } }";

/// The GraphQL address of the app: `https://api.github.com/graphql` on github.com, and
/// `https://<host>/api/graphql` on GitHub Enterprise Server, where the REST address ends with
/// `/api/v3`.
pub fn graphql_url(api_url: &str) -> String {
    let api_url = api_url.trim_end_matches('/');

    match api_url.strip_suffix("/api/v3") {
        Some(host) => format!("{host}/api/graphql"),
        None => format!("{api_url}/graphql"),
    }
}

/// The GraphQL `blame` of the file `path` at the commit `expression`. A file or a commit that does
/// not exist gives no range.
pub async fn blame(
    app: &GithubApp,
    token: &str,
    owner: &str,
    name: &str,
    expression: &str,
    path: &str,
) -> Result<Vec<BlameRange>, GithubError> {
    let body = serde_json::json!({
        "query": BLAME_QUERY,
        "variables": { "owner": owner, "name": name, "expression": expression, "path": path },
    });
    let response = send(
        &app.web_url,
        Method::POST,
        &graphql_url(&app.api_url),
        &Auth::Token(token.to_owned()),
        Some(&body),
    )
    .await?;
    let answer: Value = serde_json::from_slice(&response.body).map_err(|_| GithubError::BadAnswer)?;

    // GitHub answers a GraphQL rate limit with `200` and an error of the type `RATE_LIMITED`.
    let errors = answer.get("errors").and_then(Value::as_array);

    if errors.is_some_and(|errors| errors.iter().any(|error| error["type"] == "RATE_LIMITED")) {
        return Err(GithubError::RateLimited {
            reset_at: response
                .header("x-ratelimit-reset")
                .and_then(|reset| reset.trim().parse::<i64>().ok()),
        });
    }

    let ranges = answer
        .pointer("/data/repository/object/blame/ranges")
        .filter(|ranges| !ranges.is_null());

    match ranges {
        Some(ranges) => serde_json::from_value(ranges.clone()).map_err(|_| GithubError::BadAnswer),
        None if errors.is_some_and(|errors| !errors.is_empty()) && answer.get("data").is_none_or(Value::is_null) => {
            Err(GithubError::BadAnswer)
        }
        None => Ok(Vec::new()),
    }
}

/// One path segment, encoded.
fn segment(text: &str) -> String {
    form_urlencoded::byte_serialize(text.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

/// `HH:MM` of a Unix time, in UTC.
fn clock_time(unix: i64) -> String {
    let seconds = unix.rem_euclid(86_400);

    format!("{:02}:{:02}", seconds / 3600, (seconds % 3600) / 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reset_time_is_in_hours_and_minutes() {
        assert_eq!(clock_time(0), "00:00");
        assert_eq!(clock_time(3600 * 13 + 60 * 7 + 59), "13:07");
    }

    #[test]
    fn the_graphql_address_of_github_enterprise_is_under_api() {
        assert_eq!(graphql_url("https://api.github.com"), "https://api.github.com/graphql");
        assert_eq!(
            graphql_url("https://github.acme.internal/api/v3"),
            "https://github.acme.internal/api/graphql"
        );
        assert_eq!(
            graphql_url("https://github.acme.internal/api/v3/"),
            "https://github.acme.internal/api/graphql"
        );
    }

    #[test]
    fn a_segment_is_encoded() {
        assert_eq!(segment("a b/c"), "a%20b%2Fc");
        assert_eq!(segment("acme"), "acme");
    }
}
