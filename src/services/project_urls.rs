//! The addresses that an SDK needs to send events to a project: the URL of the rustybar SDKs, the
//! Sentry DSN of a key and the two Rollbar URLs of the instance. All of them start at `APP_URL`.

use serde::Serialize;

use crate::models::{IssueId, ProjectId};
use crate::services::app_url;

/// The two forms of the Rollbar URL. rollbar-php, rollbar-laravel and pyrollbar take `endpoint`
/// (`/api/1/`) and add `item/` themselves. rollbar.js takes `item_url` (`/api/1/item/`).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RollbarUrls {
    pub endpoint: String,
    pub item_url: String,
}

/// The URL that a rustybar SDK takes (`RUSTYBAR_URL`): `APP_URL` with no slash at the end. The SDK
/// adds the path of the ingest protocol v1.
pub fn rustybar() -> String {
    app_url::root()
}

/// The Rollbar URLs of this instance.
pub fn rollbar() -> RollbarUrls {
    let endpoint = format!("{}/api/1/", app_url::root());

    RollbarUrls {
        item_url: format!("{endpoint}item/"),
        endpoint,
    }
}

/// The Sentry envelope URL of a project, for the test command of the first-run page.
pub fn envelope(project_id: ProjectId) -> String {
    format!("{}/api/{project_id}/envelope/", app_url::root())
}

/// The URL of an issue page, for the first-run page.
pub fn issue(project_id: ProjectId, issue_id: IssueId) -> String {
    format!("{}/projects/{project_id}/issues/{issue_id}", app_url::root())
}

/// The Sentry DSN of a key: `scheme://<key>@<host>[:port][/path]/<project id>`. The host is the
/// host of `APP_URL`.
pub fn dsn(public_key: &str, project_id: ProjectId) -> String {
    let url = laravel::config().app.url.clone();
    let parts = UrlParts::parse(&url);

    format!(
        "{}://{public_key}@{}{}/{project_id}",
        parts.scheme, parts.authority, parts.path
    )
}

/// The scheme, the host with its port, and the path of a URL, like `parse_url` in PHP. A missing
/// scheme is `http`, and a missing host is `localhost`.
struct UrlParts<'a> {
    scheme: &'a str,
    authority: &'a str,
    path: &'a str,
}

impl<'a> UrlParts<'a> {
    fn parse(url: &'a str) -> Self {
        let (scheme, rest) = url.split_once("://").unwrap_or(("http", url));
        let rest = rest.split(['?', '#']).next().unwrap_or_default();
        let (authority, path) = rest.find('/').map_or((rest, ""), |slash| rest.split_at(slash));
        let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);

        Self {
            scheme: if scheme.is_empty() { "http" } else { scheme },
            authority: if authority.is_empty() { "localhost" } else { authority },
            path: path.trim_end_matches('/'),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::UrlParts;

    #[test]
    fn it_reads_the_parts_of_a_url() {
        let parts = UrlParts::parse("https://user:pass@errors.example.com:8443/rustybar/?a=1");

        assert_eq!(parts.scheme, "https");
        assert_eq!(parts.authority, "errors.example.com:8443");
        assert_eq!(parts.path, "/rustybar");

        let parts = UrlParts::parse("http://localhost");

        assert_eq!((parts.scheme, parts.authority, parts.path), ("http", "localhost", ""));
    }
}
