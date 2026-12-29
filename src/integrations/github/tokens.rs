//! The installation tokens of the GitHub App.
//!
//! - Each token asks for the smallest set: the repositories and the permissions of one task.
//! - The cache is in the memory of the process: a container service, so each process (and each
//!   test app) has its own. The key is the installation, the repositories and the permissions.
//! - A token leaves the cache 5 minutes before it expires. GitHub gives a life of 1 hour, so a
//!   token stays at most 55 minutes.
//! - A token never goes into the database, the cache store or a log.
//! - A `401` drops the cached token and tries one more time with a new token.
//! - A `404` on the token call marks the installation as removed.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use laravel::container::singleton;
use laravel::model::update;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::integrations::github::client::{self, Auth, GithubError};
use crate::models::{GithubApp, GithubInstallation};

/// A token leaves the cache this many seconds before it expires.
pub const EARLY_EXPIRY: i64 = 5 * 60;

/// The repositories and the permissions of one token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub repository_ids: Vec<i64>,
    pub permissions: Vec<(&'static str, &'static str)>,
}

impl Scope {
    /// `contents: read` for one repository: the commits of a release.
    pub fn contents_read(repository_id: i64) -> Self {
        Self {
            repository_ids: vec![repository_id],
            permissions: vec![("contents", "read")],
        }
    }

    /// `issues: write` for one repository: a ticket of a Mothtrap issue.
    pub fn issues_write(repository_id: i64) -> Self {
        Self {
            repository_ids: vec![repository_id],
            permissions: vec![("issues", "write")],
        }
    }

    /// `metadata: read` for one repository: the name and the owner after a rename.
    pub fn metadata_read(repository_id: i64) -> Self {
        Self {
            repository_ids: vec![repository_id],
            permissions: vec![("metadata", "read")],
        }
    }

    /// `metadata: read` for each repository of the installation: the repository picker.
    pub fn all_repositories_metadata() -> Self {
        Self {
            repository_ids: Vec::new(),
            permissions: vec![("metadata", "read")],
        }
    }

    fn key(&self, installation: &GithubInstallation) -> String {
        let repositories: Vec<String> = self.repository_ids.iter().map(i64::to_string).collect();
        let permissions: Vec<String> = self
            .permissions
            .iter()
            .map(|(name, level)| format!("{name}:{level}"))
            .collect();

        format!(
            "{}:{}|{}|{}",
            installation.github_app_id,
            installation.installation_id,
            repositories.join(","),
            permissions.join(",")
        )
    }

    fn body(&self) -> Value {
        let permissions: Map<String, Value> = self
            .permissions
            .iter()
            .map(|(name, level)| ((*name).to_owned(), Value::String((*level).to_owned())))
            .collect();
        let mut body = json!({ "permissions": permissions });

        if !self.repository_ids.is_empty() {
            body["repository_ids"] = json!(self.repository_ids);
        }

        body
    }
}

/// The token cache of the process.
#[derive(Default)]
pub struct InstallationTokens {
    cache: Mutex<HashMap<String, Cached>>,
}

struct Cached {
    token: String,
    /// The Unix time when the token leaves the cache.
    drop_at: i64,
}

#[singleton]
async fn installation_tokens() -> laravel::Result<InstallationTokens> {
    Ok(InstallationTokens::default())
}

impl InstallationTokens {
    /// The number of tokens in the cache.
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn cached(&self, key: &str, now: i64) -> Option<String> {
        let mut cache = self.lock();

        match cache.get(key) {
            Some(cached) if cached.drop_at > now => Some(cached.token.clone()),
            Some(_) => {
                cache.remove(key);
                None
            }
            None => None,
        }
    }

    fn put(&self, key: String, token: String, drop_at: i64) {
        self.lock().insert(key, Cached { token, drop_at });
    }

    fn forget(&self, key: &str) {
        self.lock().remove(key);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Cached>> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Runs `call` with an installation token of the scope. A `401` drops the token and runs `call`
/// one more time with a new token.
pub async fn with_token<T, F, Fut>(
    app: &GithubApp,
    installation: &GithubInstallation,
    scope: &Scope,
    call: F,
) -> Result<T, GithubError>
where
    F: Fn(String) -> Fut,
    Fut: Future<Output = Result<T, GithubError>>,
{
    let tokens = laravel::resolve::<InstallationTokens>()
        .await
        .map_err(|_| GithubError::Connection)?;
    let key = scope.key(installation);
    let now = laravel::now().timestamp().as_second();

    let token = match tokens.cached(&key, now) {
        Some(token) => token,
        None => fresh(&tokens, &key, app, installation, scope).await?,
    };

    match call(token).await {
        Err(GithubError::Unauthorized) => {
            tokens.forget(&key);
            let token = fresh(&tokens, &key, app, installation, scope).await?;

            call(token).await
        }
        result => result,
    }
}

async fn fresh(
    tokens: &InstallationTokens,
    key: &str,
    app: &GithubApp,
    installation: &GithubInstallation,
    scope: &Scope,
) -> Result<String, GithubError> {
    #[derive(Deserialize)]
    struct AccessToken {
        token: String,
        expires_at: String,
    }

    let jwt = client::app_jwt(app)?;
    let url = format!(
        "{}/app/installations/{}/access_tokens",
        app.api_url, installation.installation_id
    );
    let answer: Result<AccessToken, GithubError> =
        client::call(&app.web_url, Method::POST, &url, &Auth::App(jwt), Some(&scope.body())).await;

    let answer = match answer {
        Err(GithubError::NotFound) => {
            mark_removed(installation).await;

            return Err(GithubError::NotFound);
        }
        other => other?,
    };

    let expires_at = chrono::DateTime::parse_from_rfc3339(&answer.expires_at)
        .map_err(|_| GithubError::BadAnswer)?
        .timestamp();
    tokens.put(key.to_owned(), answer.token.clone(), expires_at - EARLY_EXPIRY);

    Ok(answer.token)
}

/// GitHub does not know the installation any more: the owner of the account removed the app.
async fn mark_removed(installation: &GithubInstallation) {
    let mut row = match GithubInstallation::find(installation.id).await {
        Ok(Some(row)) => row,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!(installation = installation.id, error = %error, "The removed GitHub installation was not read.");

            return;
        }
    };

    if row.removed_at.is_none()
        && let Err(error) = update!(row {
            removed_at: Some(laravel::now().timestamp())
        })
        .await
    {
        tracing::warn!(installation = installation.id, error = %error, "The removed GitHub installation was not saved.");
    }
}
