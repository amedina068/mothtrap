//! GitHub.
//!
//! - `paths` turns a stack frame into a path in the repository (the code links).
//! - `app` has the manifest flow and the calls of the install step.
//! - `jwt` signs the JSON Web Token of the GitHub App with `ring`.
//! - `http` is the only network path of the GitHub calls, and `guard` is its SSRF guard.
//! - `client` has the REST calls, and `tokens` the cache of the installation tokens.
//! - `webhook` checks the signature of a webhook delivery and handles its event.
//! - `refs` reads the fix references of a commit message, for resolve by commit.
//! - `suspects` finds the suspect commits of a new issue.
//! - `tickets` creates and links GitHub issues as the tickets of Mothtrap issues.

pub mod app;
pub mod client;
pub mod guard;
pub mod http;
pub mod jwt;
pub mod linked;
pub mod paths;
pub mod refs;
pub mod suspects;
pub mod tickets;
pub mod tokens;
pub mod webhook;

use crate::models::GithubApp;

/// The GitHub host that each instance can link to with no GitHub App.
pub const DEFAULT_WEB_URL: &str = "https://github.com";

/// The REST address of github.com.
pub const DEFAULT_API_URL: &str = "https://api.github.com";

/// The hosts that a repository link can use: `https://github.com` and the `web_url` of each
/// GitHub App of the instance. Only the instance owner creates a GitHub App, so a GitHub
/// Enterprise Server host is allowed only after the owner set it. A member can never type a free
/// host.
pub async fn allowed_web_urls() -> laravel::Result<Vec<String>> {
    let mut urls = vec![DEFAULT_WEB_URL.to_owned()];

    for app in GithubApp::query().order_by(GithubApp::id.asc()).get().await? {
        if !urls.contains(&app.web_url) {
            urls.push(app.web_url);
        }
    }

    Ok(urls)
}
