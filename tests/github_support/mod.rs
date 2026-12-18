//! Shared setup of the GitHub tests: a GitHub App row with the test key pair, an installation,
//! the fake GitHub client and signed webhook deliveries. No test calls the real GitHub API.
//!
//! `tests/fixtures/github/test-app-key.pem` is a key pair made only for these tests. GitHub never
//! saw it.
#![allow(dead_code, reason = "each test binary uses only a part of these helpers")]

use std::sync::Arc;

use app::integrations::github::http::{FakeAnswer, GithubHttp};
use app::integrations::github::webhook;
use app::models::{Credentials, GithubApp, GithubInstallation, Organization, Project, ProjectRepository};
use laravel::db::Json;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;

/// The webhook secret of the test app.
pub const WEBHOOK_SECRET: &str = "whsec-test-0123456789";

/// The client secret of the test app.
pub const CLIENT_SECRET: &str = "client-secret-test-0123456789";

/// The GitHub id of the test app.
pub const APP_ID: i64 = 4242;

/// The GitHub id of the test installation.
pub const INSTALLATION_ID: i64 = 777;

/// The GitHub id of the test repository `acme/shop`.
pub const REPOSITORY_ID: i64 = 9_001;

pub fn private_key() -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/github/test-app-key.pem",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("the test key exists")
}

pub fn public_key() -> Vec<u8> {
    std::fs::read(format!(
        "{}/tests/fixtures/github/test-app-public-key.der",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("the test public key exists")
}

pub fn credentials() -> Credentials {
    Credentials {
        private_key: private_key(),
        client_secret: CLIENT_SECRET.to_owned(),
        webhook_secret: WEBHOOK_SECRET.to_owned(),
    }
}

/// The fake GitHub client.
pub fn fake_github(app: &Application) -> Arc<GithubHttp> {
    app.swap(GithubHttp::fake())
}

/// A GitHub App on github.com.
pub async fn github_app() -> laravel::Result<GithubApp> {
    github_app_on("https://github.com", "https://api.github.com").await
}

/// A GitHub App on a host.
pub async fn github_app_on(web_url: &str, api_url: &str) -> laravel::Result<GithubApp> {
    create!(GithubApp {
        web_url,
        api_url,
        app_id: APP_ID,
        slug: "mothtrap-localhost",
        client_id: "Iv23liTestClient",
        owner_login: "acme",
        owner_type: "Organization",
        credentials: GithubApp::encrypt_credentials(&credentials())?,
    })
    .await
}

/// An active installation of the app, claimed by the organization.
pub async fn installation(app: &GithubApp, organization: &Organization) -> laravel::Result<GithubInstallation> {
    installation_with_id(app, organization, INSTALLATION_ID).await
}

pub async fn installation_with_id(
    app: &GithubApp,
    organization: &Organization,
    installation_id: i64,
) -> laravel::Result<GithubInstallation> {
    create!(GithubInstallation {
        github_app_id: app.id,
        organization_id: organization.id,
        installation_id,
        account_login: "acme",
        account_type: "Organization",
        repository_selection: "selected",
    })
    .await
}

/// The link `acme/shop` of the project, with the repository id and the installation.
pub async fn linked_repository(
    project: &Project,
    installation: Option<&GithubInstallation>,
) -> laravel::Result<ProjectRepository> {
    create!(ProjectRepository {
        project_id: project.id,
        provider: "github",
        web_url: "https://github.com",
        owner: "acme",
        name: "shop",
        default_branch: "main",
        strip_prefixes: Json(Vec::<String>::new()),
        github_repository_id: Some(REPOSITORY_ID),
        github_installation_id: installation.map(|installation| installation.id),
    })
    .await
}

/// The answer of `POST /app/installations/{id}/access_tokens`, valid for one hour from now.
pub fn token_answer(token: &str) -> FakeAnswer {
    let expires = laravel::now().timestamp() + laravel::time::SignedDuration::from_hours(1);

    FakeAnswer::json(
        201,
        &json!({ "token": token, "expires_at": expires.strftime("%Y-%m-%dT%H:%M:%SZ").to_string() }),
    )
}

/// The path of the token call of the test installation.
pub fn token_path() -> String {
    format!("/app/installations/{INSTALLATION_ID}/access_tokens")
}

/// Posts a signed webhook delivery.
pub async fn deliver(
    app: &Application,
    event: &str,
    delivery: &str,
    payload: &Value,
) -> laravel::testing::TestResponse {
    let body = payload.to_string();

    app.post("/api/integrations/github/webhook")
        .header("x-github-event", event)
        .header("x-github-delivery", delivery)
        .header("x-github-hook-installation-target-id", APP_ID.to_string())
        .header("x-hub-signature-256", webhook::sign(WEBHOOK_SECRET, body.as_bytes()))
        .header("content-type", "application/json")
        .body(body)
        .await
}
