//! The manifest flow of the GitHub App and the calls of the install step
//! (`.council/github-integration/PLAN.md`, sections 4.3 and 4.4).
//!
//! 1. The instance owner posts the manifest to GitHub. GitHub creates the app and sends the
//!    browser back with a `code`.
//! 2. [`convert_manifest`] changes the `code` into the app id, the slug, the client id, the client
//!    secret, the webhook secret and the private key.
//! 3. An admin installs the app. GitHub sends the browser back with the installation id and an
//!    OAuth `code`. [`user_installations`] lists the installations that the GitHub user of the
//!    admin can see, so a forged installation id is refused. The user token is then discarded.

use std::net::IpAddr;

use reqwest::{Method, Url};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::alerts::webhook_url::is_blocked;
use crate::integrations::github::client::{self, Account, Auth, GithubError};
use crate::models::GithubApp;
use crate::services::app_url;

/// One permission of the GitHub App.
pub struct Permission {
    /// The key in the manifest.
    pub key: &'static str,
    /// `read` or `write`.
    pub access: &'static str,
    /// The name that GitHub shows.
    pub name: &'static str,
    /// Why Mothtrap needs it. The page before GitHub shows it.
    pub reason: &'static str,
}

/// The permissions of the GitHub App. The manifest asks for each permission of v0.6 at the start,
/// because a later change needs each installation to accept it again.
pub const PERMISSIONS: [Permission; 4] = [
    Permission {
        key: "metadata",
        access: "read",
        name: "Metadata",
        reason: "Lists the repositories that you can pick. GitHub gives it to each app.",
    },
    Permission {
        key: "contents",
        access: "read",
        name: "Contents",
        reason: "Reads the commits and the blame to find suspect commits. Mothtrap never changes your code.",
    },
    Permission {
        key: "issues",
        access: "write",
        name: "Issues",
        reason: "Creates a GitHub issue when a member selects Create ticket.",
    },
    Permission {
        key: "pull_requests",
        access: "read",
        name: "Pull requests",
        reason: "Resolves an issue when a merged pull request names it.",
    },
];

/// The webhook events of the GitHub App. GitHub always sends `installation` and
/// `installation_repositories` to an app.
pub const EVENTS: [&str; 3] = ["push", "pull_request", "repository"];

/// The path of the webhook.
pub const WEBHOOK_PATH: &str = "/api/integrations/github/webhook";

/// The path of the manifest callback.
pub const CALLBACK_PATH: &str = "/integrations/github/app/callback";

/// The path of the install step.
pub const SETUP_PATH: &str = "/integrations/github/setup";

/// The manifest of a new GitHub App for this instance.
pub fn manifest(name: &str, public: bool) -> Value {
    let root = app_url::root();
    let setup = format!("{root}{SETUP_PATH}");
    let permissions: serde_json::Map<String, Value> = PERMISSIONS
        .iter()
        .map(|permission| (permission.key.to_owned(), json!(permission.access)))
        .collect();

    json!({
        "name": name,
        "url": root,
        "hook_attributes": { "url": format!("{root}{WEBHOOK_PATH}"), "active": github_can_reach_instance() },
        "redirect_url": format!("{root}{CALLBACK_PATH}"),
        "setup_url": setup,
        "callback_urls": [setup],
        "setup_on_update": true,
        "request_oauth_on_install": true,
        "public": public,
        "default_permissions": permissions,
        "default_events": EVENTS,
    })
}

/// The default name of the app: `Mothtrap <host of APP_URL>`, at most 34 characters (the limit of
/// GitHub).
pub fn default_name() -> String {
    let root = app_url::root();
    let host = crate::models::host_of(&root);
    let host = host.split(':').next().unwrap_or(host);
    let name = format!("Mothtrap {host}");

    name.chars().take(34).collect()
}

/// Whether GitHub can send webhooks to `APP_URL`. A `localhost` host, a local name and an address
/// that is not public cannot get them.
pub fn github_can_reach_instance() -> bool {
    let root = app_url::root();
    let Ok(url) = Url::parse(&root) else {
        return false;
    };

    match url.host() {
        Some(url::Host::Domain(domain)) => {
            let domain = domain.to_ascii_lowercase();
            let local = [
                "localhost",
                ".localhost",
                ".local",
                ".test",
                ".internal",
                ".lan",
                ".home.arpa",
            ];

            !local
                .iter()
                .any(|suffix| domain == suffix.trim_start_matches('.') || domain.ends_with(suffix))
                && domain.contains('.')
        }
        Some(url::Host::Ipv4(v4)) => !is_blocked(IpAddr::V4(v4), false),
        Some(url::Host::Ipv6(v6)) => !is_blocked(IpAddr::V6(v6), false),
        None => false,
    }
}

/// The URL of the GitHub form that creates the app: for a user account, or for an organization.
pub fn new_app_url(web_url: &str, organization: Option<&str>, state: &str) -> String {
    let state: String = form_urlencoded::byte_serialize(state.as_bytes()).collect();

    match organization {
        Some(organization) => format!("{web_url}/organizations/{organization}/settings/apps/new?state={state}"),
        None => format!("{web_url}/settings/apps/new?state={state}"),
    }
}

/// The URL of the GitHub page that installs the app.
pub fn install_url(app: &GithubApp, state: &str) -> String {
    let state: String = form_urlencoded::byte_serialize(state.as_bytes()).collect();

    format!("{}/apps/{}/installations/new?state={state}", app.web_url, app.slug)
}

/// The answer of `POST /app-manifests/{code}/conversions`. `Debug` shows no secret.
#[derive(Clone, Deserialize)]
pub struct Conversion {
    pub id: i64,
    pub slug: String,
    pub client_id: String,
    pub client_secret: String,
    #[serde(default)]
    pub webhook_secret: Option<String>,
    pub pem: String,
    pub owner: Account,
}

impl std::fmt::Debug for Conversion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Conversion")
            .field("id", &self.id)
            .field("slug", &self.slug)
            .field("client_id", &self.client_id)
            .field("owner", &self.owner)
            .finish_non_exhaustive()
    }
}

/// Changes the `code` of the manifest flow into the app and its secrets.
pub async fn convert_manifest(web_url: &str, api_url: &str, code: &str) -> Result<Conversion, GithubError> {
    let url = format!("{api_url}/app-manifests/{code}/conversions");

    client::call(web_url, Method::POST, &url, &Auth::None, Some(&json!({}))).await
}

/// One installation that the GitHub user can see.
#[derive(Debug, Clone, Deserialize)]
pub struct UserInstallation {
    pub id: i64,
    pub app_id: i64,
    pub account: Account,
    #[serde(default)]
    pub repository_selection: Option<String>,
}

/// Changes the OAuth `code` of the install step into a user token, lists the installations of
/// that user, and discards the token. GitHub lists at most 100 installations on a page, and the
/// call reads at most 10 pages.
pub async fn user_installations(app: &GithubApp, code: &str) -> Result<Vec<UserInstallation>, GithubError> {
    #[derive(Deserialize)]
    struct UserToken {
        #[serde(default)]
        access_token: Option<String>,
    }

    #[derive(Deserialize)]
    struct Page {
        installations: Vec<UserInstallation>,
    }

    let credentials = app.read_credentials().map_err(|_| GithubError::KeyUnreadable)?;
    let token: UserToken = client::call_oauth(
        &app.web_url,
        &format!("{}/login/oauth/access_token", app.web_url),
        &json!({
            "client_id": app.client_id,
            "client_secret": credentials.client_secret,
            "code": code,
        }),
    )
    .await?;
    let token = token
        .access_token
        .filter(|token| !token.is_empty())
        .ok_or(GithubError::Unauthorized)?;
    let mut installations = Vec::new();

    for page in 1..=10 {
        let url = format!("{}/user/installations?per_page=100&page={page}", app.api_url);
        let answer: Page = client::call(&app.web_url, Method::GET, &url, &Auth::Token(token.clone()), None).await?;
        let count = answer.installations.len();
        installations.extend(answer.installations);

        if count < 100 {
            break;
        }
    }

    Ok(installations)
}
