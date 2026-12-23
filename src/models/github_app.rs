use std::fmt;

use laravel::crypt;
use laravel::model::model;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::integrations::github::jwt;
use crate::models::UserId;

/// A GitHub App of the instance: one for each GitHub host. The instance owner creates it from a
/// manifest.
///
/// `credentials` holds the encrypted JSON of [`Credentials`] (`APP_KEY`, the format of
/// `laravel::crypt::encrypt`). The column stays a plain text field, so a lost `APP_KEY` does not stop
/// the load of the row: [`GithubApp::read_credentials`] then gives an error, and the Integrations page
/// shows "Reconnect". Never send the column or its plain text in a prop, a log or an MCP answer.
#[model]
pub struct GithubApp {
    pub id: i64,
    /// The web address of the host, for example `https://github.com`.
    #[default]
    pub web_url: String,
    /// The REST address of the host: `https://api.github.com`, or `https://<host>/api/v3`.
    #[default]
    pub api_url: String,
    pub app_id: i64,
    pub slug: String,
    pub client_id: String,
    pub owner_login: String,
    /// `User` or `Organization`.
    pub owner_type: String,
    #[serde(skip)]
    pub credentials: String,
    #[default]
    pub webhook_active: bool,
    pub last_webhook_at: Option<Timestamp>,
    pub last_error: Option<String>,
    pub created_by_user_id: Option<UserId>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

/// The secrets of a GitHub App. `Debug` shows no value.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credentials {
    /// The PEM text of the private key that GitHub made.
    pub private_key: String,
    pub client_secret: String,
    pub webhook_secret: String,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Credentials([redacted])")
    }
}

/// `APP_KEY` cannot read the stored credentials. The owner must create the GitHub App again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CredentialsUnreadable;

impl fmt::Display for CredentialsUnreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("APP_KEY cannot read the credentials of the GitHub App. Create the GitHub App again.")
    }
}

impl std::error::Error for CredentialsUnreadable {}

impl GithubApp {
    /// The encrypted text of the credentials, for the `credentials` column.
    pub fn encrypt_credentials(credentials: &Credentials) -> laravel::Result<String> {
        crypt::encrypt(credentials)
    }

    /// The decrypted credentials.
    pub fn read_credentials(&self) -> Result<Credentials, CredentialsUnreadable> {
        crypt::decrypt(&self.credentials).map_err(|_| CredentialsUnreadable)
    }

    /// Whether the app works: `APP_KEY` reads the credentials and the private key is valid.
    pub fn is_readable(&self) -> bool {
        self.read_credentials()
            .is_ok_and(|credentials| jwt::is_readable(&credentials.private_key))
    }

    /// The host of `web_url`, for example `github.com`.
    pub fn host(&self) -> &str {
        host_of(&self.web_url)
    }

    /// Whether the app is on github.com, not on a GitHub Enterprise Server.
    pub fn is_github_com(&self) -> bool {
        self.web_url == crate::integrations::github::DEFAULT_WEB_URL
    }
}

/// The host of a web URL with no scheme and no path.
pub fn host_of(web_url: &str) -> &str {
    let rest = web_url.split_once("://").map_or(web_url, |(_, rest)| rest);

    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}
