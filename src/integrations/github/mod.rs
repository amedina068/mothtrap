//! GitHub. `paths` turns a stack frame into a path in the repository.

pub mod paths;

/// The GitHub host that each instance can link to with no GitHub App.
pub const DEFAULT_WEB_URL: &str = "https://github.com";

/// The hosts that a repository link can use.
///
/// G1 knows only github.com. The GitHub App slice (G3) adds the `web_url` of each row of
/// `github_apps`, so a GitHub Enterprise Server host is allowed only after the instance owner set
/// it. A member can never type a free host.
pub fn allowed_web_urls() -> Vec<String> {
    vec![DEFAULT_WEB_URL.to_owned()]
}
