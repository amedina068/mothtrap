//! Jira issues as the tickets of Mothtrap issues.
//!
//! - [`parse_site`] reads the address of a site. Only `<name>.atlassian.net` is a site, so an admin
//!   cannot send a call to another host.
//! - [`parse_url`] reads the URL of an issue for "Link a ticket".
//! - [`error_text`] gives the text of a failed call.

use reqwest::Url;

use crate::integrations::jira::client::JiraError;
use crate::integrations::ticket_url;

/// The end of the host of each Jira Cloud site.
const SITE_SUFFIX: &str = ".atlassian.net";

/// A Jira issue: `https://{site}/browse/{project}-{number}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueRef {
    /// The host of the site, in lowercase.
    pub site: String,
    /// The key of the project, in uppercase.
    pub project: String,
    pub number: u64,
}

impl IssueRef {
    /// The canonical lowercase reference, for example `acme.atlassian.net/browse/shop-42`.
    pub fn external_id(&self) -> String {
        format!("{}/browse/{}", self.site, self.external_key()).to_lowercase()
    }

    /// The reference that the page shows, for example `SHOP-42`.
    pub fn external_key(&self) -> String {
        format!("{}-{}", self.project, self.number)
    }

    /// The `https` URL of the issue.
    pub fn url(&self) -> String {
        format!("https://{}/browse/{}", self.site, self.external_key())
    }

    /// The issue of a key like `SHOP-42` on the site, or `None`.
    pub fn from_key(site: &str, key: &str) -> Option<Self> {
        let (project, number) = key.rsplit_once('-')?;
        let project_ok = (2..=64).contains(&project.len())
            && project.bytes().next().is_some_and(|byte| byte.is_ascii_alphabetic())
            && project.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');

        project_ok.then_some(())?;

        Some(Self {
            site: site.to_owned(),
            project: project.to_ascii_uppercase(),
            number: ticket_url::number(number)?,
        })
    }
}

/// The host of a Jira Cloud site in lowercase, or `None`. The text is the host, the name before
/// `.atlassian.net`, or the URL of any page of the site.
pub fn parse_site(text: &str) -> Option<String> {
    let text = text.trim();
    let url = if text.contains("://") {
        Url::parse(text).ok()?
    } else {
        Url::parse(&format!("https://{text}")).ok()?
    };

    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return None;
    }

    let host = url.host_str()?.to_ascii_lowercase();
    let host = if host.contains('.') {
        host
    } else {
        format!("{host}{SITE_SUFFIX}")
    };

    is_site(&host).then_some(host)
}

fn is_site(host: &str) -> bool {
    host.strip_suffix(SITE_SUFFIX).is_some_and(|name| {
        (1..=63).contains(&name.len())
            && !name.starts_with('-')
            && !name.ends_with('-')
            && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    })
}

/// The issue of a Jira URL, or `None`. A board and a list of Jira show an issue at another URL than its
/// own page, so these forms are good too:
///
/// - `https://acme.atlassian.net/browse/SHOP-42`
/// - `https://acme.atlassian.net/jira/software/projects/SHOP/boards/1?selectedIssue=SHOP-42`
/// - `https://acme.atlassian.net/jira/software/c/projects/SHOP/issues/SHOP-42`
pub fn parse_url(text: &str) -> Option<IssueRef> {
    let url = Url::parse(text.trim()).ok()?;
    let site = url.host_str()?.to_ascii_lowercase();

    if !is_site(&site) {
        return None;
    }

    let segments = ticket_url::segments(text, &site)?;
    let segments: Vec<&str> = segments.iter().map(String::as_str).collect();

    match segments.as_slice() {
        ["browse", key] | ["jira", .., "issues", key] => IssueRef::from_key(&site, key),
        ["jira", ..] => url
            .query_pairs()
            .find(|(name, _)| name == "selectedIssue")
            .and_then(|(_, key)| IssueRef::from_key(&site, &key)),
        _ => None,
    }
}

/// The text of a failed create.
pub fn error_text(error: &JiraError) -> String {
    match error {
        JiraError::Unauthorized => {
            "Jira refused the token (401). Ask an admin to reconnect Jira on the Integrations page.".to_owned()
        }
        JiraError::RateLimited => "Jira limits the requests of this token (429). Try again later.".to_owned(),
        JiraError::Connection => "Jira did not answer in 10 seconds.".to_owned(),
        JiraError::Rejected(reason) => format!("Jira did not accept the issue: {reason}"),
        JiraError::Status(status) => format!("Jira refused the request ({status})."),
        JiraError::BadAnswer => "Jira sent an answer that Mothtrap cannot read.".to_owned(),
    }
}

/// The text of a failed check of a token on the Integrations page.
pub fn token_error_text(error: &JiraError) -> String {
    match error {
        JiraError::Unauthorized => {
            "Jira refused the email or the token. Use the email of the account that made the token, and a token with no \
             scopes."
                .to_owned()
        }
        error => error_text(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_is_only_on_atlassian_net() {
        for text in [
            "acme",
            "acme.atlassian.net",
            " https://Acme.atlassian.net/jira/software/projects/SHOP/boards/1 ",
            "acme.atlassian.net/",
        ] {
            assert_eq!(parse_site(text).as_deref(), Some("acme.atlassian.net"), "{text}");
        }

        for text in [
            "",
            "http://acme.atlassian.net",
            "https://acme.atlassian.net:8443",
            "https://a:b@acme.atlassian.net",
            "https://evil.example/acme.atlassian.net",
            "acme.atlassian.net.evil.example",
            "a.b.atlassian.net",
            "-acme",
            "127.0.0.1",
            "[::1]",
            "jira.example.com",
        ] {
            assert_eq!(parse_site(text), None, "{text}");
        }
    }

    #[test]
    fn an_issue_url_gives_its_parts() {
        for url in [
            "https://acme.atlassian.net/browse/SHOP-42",
            "https://Acme.atlassian.net/browse/shop-42/?focusedCommentId=1#comment-1",
            "https://acme.atlassian.net/jira/software/projects/SHOP/boards/1?selectedIssue=SHOP-42",
            "https://acme.atlassian.net/jira/software/c/projects/SHOP/issues/SHOP-42?jql=x",
        ] {
            let issue = parse_url(url).expect(url);

            assert_eq!(issue.external_key(), "SHOP-42", "{url}");
            assert_eq!(issue.external_id(), "acme.atlassian.net/browse/shop-42", "{url}");
            assert_eq!(issue.url(), "https://acme.atlassian.net/browse/SHOP-42", "{url}");
        }
    }

    #[test]
    fn other_urls_give_nothing() {
        for url in [
            "http://acme.atlassian.net/browse/SHOP-42",
            "https://acme.atlassian.net.evil.example/browse/SHOP-42",
            "https://acme.atlassian.net:8443/browse/SHOP-42",
            "https://a:b@acme.atlassian.net/browse/SHOP-42",
            "https://acme.atlassian.net/browse/SHOP",
            "https://acme.atlassian.net/browse/SHOP-0",
            "https://acme.atlassian.net/browse/42-42",
            "https://acme.atlassian.net/wiki/spaces/SHOP/pages/42",
            "https://acme.atlassian.net/jira/software/projects/SHOP/boards/1",
            "https://jira.example.com/browse/SHOP-42",
            "acme.atlassian.net/browse/SHOP-42",
        ] {
            assert_eq!(parse_url(url), None, "{url}");
        }
    }
}
