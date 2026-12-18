//! GitHub issues as the tickets of Mothtrap issues.
//!
//! - [`parse_url`] reads the URL of a GitHub issue for "Link a ticket". Only the hosts of
//!   `allowed_web_urls()` are valid, and the URL must be `https` with no user name.
//! - [`create`] creates the issue in the linked repository with a token that has `issues: write`
//!   for that repository only.
//! - [`error_text`] gives the text of a failed call. It holds the provider and the status only.

use reqwest::Url;

use crate::integrations::github::client::{self, GithubError};
use crate::integrations::github::linked::LinkedRepository;
use crate::integrations::github::tokens::{self, Scope};

/// A GitHub issue: `{web_url}/{owner}/{repo}/issues/{number}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueRef {
    /// The web address of the host, for example `https://github.com`.
    pub web_url: String,
    pub owner: String,
    pub repo: String,
    pub number: u64,
}

impl IssueRef {
    /// The canonical lowercase reference, for example `github.com/acme/shop#57`.
    pub fn external_id(&self) -> String {
        let host = self
            .web_url
            .split_once("://")
            .map_or(self.web_url.as_str(), |(_, host)| host);

        format!("{host}/{}/{}#{}", self.owner, self.repo, self.number).to_lowercase()
    }

    /// The reference that the page shows, for example `acme/shop#57`.
    pub fn external_key(&self) -> String {
        format!("{}/{}#{}", self.owner, self.repo, self.number)
    }

    /// The `https` URL of the issue.
    pub fn url(&self) -> String {
        format!("{}/{}/{}/issues/{}", self.web_url, self.owner, self.repo, self.number)
    }
}

/// The issue of a URL on one of the allowed hosts, or `None`. The query and the fragment do not
/// count, so the URL of a comment links its issue.
pub fn parse_url(text: &str, allowed_web_urls: &[String]) -> Option<IssueRef> {
    let url = Url::parse(text.trim()).ok()?;

    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return None;
    }

    let origin = url.origin().ascii_serialization();
    let web_url = allowed_web_urls
        .iter()
        .find(|allowed| allowed.trim_end_matches('/').eq_ignore_ascii_case(&origin))?;
    let mut segments: Vec<&str> = url.path_segments()?.collect();

    if segments.last() == Some(&"") {
        segments.pop();
    }

    let [owner, repo, "issues", number] = segments.as_slice() else {
        return None;
    };

    if !is_name(owner) || !is_name(repo) || number.len() > 12 || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    let number: u64 = number.parse().ok().filter(|number| *number > 0)?;

    Some(IssueRef {
        web_url: web_url.trim_end_matches('/').to_owned(),
        owner: (*owner).to_owned(),
        repo: (*repo).to_owned(),
        number,
    })
}

/// Creates the issue in the linked repository.
pub async fn create(linked: &LinkedRepository, title: &str, body: &str) -> Result<IssueRef, GithubError> {
    let (owner, name) = (linked.link.owner.as_str(), linked.link.name.as_str());
    let created = tokens::with_token(
        &linked.app,
        &linked.installation,
        &Scope::issues_write(linked.repository_id),
        |token| async move { client::create_issue(&linked.app, &token, owner, name, title, body).await },
    )
    .await?;
    let number = u64::try_from(created.number).map_err(|_| GithubError::BadAnswer)?;

    // GitHub gives the current name after a rename, so its URL wins when it is on the host...
    let from_answer = created
        .html_url
        .as_deref()
        .and_then(|url| parse_url(url, std::slice::from_ref(&linked.app.web_url)))
        .filter(|issue| issue.number == number);

    Ok(from_answer.unwrap_or_else(|| IssueRef {
        web_url: linked.link.web_url.clone(),
        owner: owner.to_owned(),
        repo: name.to_owned(),
        number,
    }))
}

/// The text of a failed create. It holds the provider and the status code only.
pub fn error_text(error: &GithubError, repository: &str) -> String {
    match error {
        GithubError::Forbidden => {
            "GitHub refused the request (403). Ask the instance owner to accept the Issues permission.".to_owned()
        }
        GithubError::Connection => "GitHub did not answer in 10 seconds.".to_owned(),
        GithubError::Unauthorized => "GitHub refused the request (401).".to_owned(),
        GithubError::NotFound => {
            format!("GitHub refused the request (404). The GitHub App cannot write issues in `{repository}`.")
        }
        GithubError::Unprocessable => "GitHub refused the request (422).".to_owned(),
        GithubError::Status(410) => {
            "GitHub refused the request (410). The issues of the repository are turned off.".to_owned()
        }
        GithubError::Status(status) => format!("GitHub refused the request ({status})."),
        GithubError::Moved | GithubError::TooLarge | GithubError::BadAnswer => {
            "GitHub sent an answer that Mothtrap cannot read.".to_owned()
        }
        GithubError::RateLimited { .. } | GithubError::KeyUnreadable | GithubError::Refused(_) => error.to_string(),
    }
}

/// An owner or a repository name of GitHub.
fn is_name(text: &str) -> bool {
    (1..=100).contains(&text.len())
        && !matches!(text, "." | "..")
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn github() -> Vec<String> {
        vec!["https://github.com".to_owned()]
    }

    #[test]
    fn an_issue_url_gives_its_parts() {
        let issue = parse_url("https://github.com/acme/shop/issues/57", &github()).expect("an issue");

        assert_eq!(issue.external_key(), "acme/shop#57");
        assert_eq!(issue.external_id(), "github.com/acme/shop#57");
        assert_eq!(issue.url(), "https://github.com/acme/shop/issues/57");
    }

    #[test]
    fn a_comment_url_and_a_trailing_slash_give_the_issue() {
        for url in [
            "https://github.com/acme/shop/issues/57/",
            "https://github.com/acme/shop/issues/57#issuecomment-1",
            "https://GitHub.com/acme/shop/issues/57?x=1",
        ] {
            assert_eq!(
                parse_url(url, &github()).map(|issue| issue.external_id()),
                Some("github.com/acme/shop#57".to_owned()),
                "{url}"
            );
        }
    }

    #[test]
    fn other_urls_give_nothing() {
        for url in [
            "https://gitlab.com/acme/shop/issues/57",
            "https://github.com:8443/acme/shop/issues/57",
            "http://github.com/acme/shop/issues/57",
            "https://github.com/acme/shop/pull/57",
            "https://github.com/acme/shop/issues/0",
            "https://github.com/acme/shop/issues/-1",
            "https://github.com/acme/shop/issues/1234567890123",
            "https://github.com/acme/../issues/1",
            "https://github.com/acme/shop/issues/1/extra",
            "https://a:b@github.com/acme/shop/issues/1",
            "github.com/acme/shop/issues/1",
            "javascript:alert(1)",
        ] {
            assert_eq!(parse_url(url, &github()), None, "{url}");
        }
    }
}
