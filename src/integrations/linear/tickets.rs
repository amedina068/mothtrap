//! Linear issues as the tickets of Mothtrap issues.
//!
//! - [`parse_url`] reads the URL of a Linear issue for "Link a ticket":
//!   `https://linear.app/<workspace>/issue/<KEY-n>`, with an optional slug after it.
//! - [`error_text`] gives the text of a failed call. It holds the provider and the status only.

use reqwest::Url;

use crate::integrations::linear::client::LinearError;

/// The web host of Linear.
pub const HOST: &str = "linear.app";

/// A Linear issue: `https://linear.app/{workspace}/issue/{team}-{number}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueRef {
    /// The URL key of the workspace, in lowercase.
    pub workspace: String,
    /// The team key, in uppercase.
    pub team: String,
    pub number: u64,
}

impl IssueRef {
    /// The canonical lowercase reference, for example `linear.app/acme/eng-42`.
    pub fn external_id(&self) -> String {
        format!("{HOST}/{}/{}", self.workspace, self.external_key()).to_lowercase()
    }

    /// The reference that the page shows, for example `ENG-42`.
    pub fn external_key(&self) -> String {
        format!("{}-{}", self.team, self.number)
    }

    /// The `https` URL of the issue, with no slug.
    pub fn url(&self) -> String {
        format!("https://{HOST}/{}/issue/{}", self.workspace, self.external_key())
    }

    /// The issue of an identifier like `ENG-42` in the workspace, or `None`.
    pub fn from_identifier(workspace: &str, identifier: &str) -> Option<Self> {
        let (team, number) = identifier.rsplit_once('-')?;

        build(workspace, team, number)
    }
}

/// The issue of a Linear URL, or `None`. The query and the fragment do not count.
pub fn parse_url(text: &str) -> Option<IssueRef> {
    let url = Url::parse(text.trim()).ok()?;

    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || !url.host_str()?.eq_ignore_ascii_case(HOST)
    {
        return None;
    }

    let mut segments: Vec<&str> = url.path_segments()?.collect();

    if segments.last() == Some(&"") {
        segments.pop();
    }

    let (workspace, identifier) = match segments.as_slice() {
        [workspace, "issue", identifier] | [workspace, "issue", identifier, _] => (*workspace, *identifier),
        _ => return None,
    };

    IssueRef::from_identifier(workspace, identifier)
}

fn build(workspace: &str, team: &str, number: &str) -> Option<IssueRef> {
    let workspace_ok = (1..=64).contains(&workspace.len())
        && workspace
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    let team_ok = (1..=16).contains(&team.len())
        && team.bytes().next().is_some_and(|byte| byte.is_ascii_alphabetic())
        && team.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');

    if !workspace_ok || !team_ok || number.len() > 12 || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    let number: u64 = number.parse().ok().filter(|number| *number > 0)?;

    Some(IssueRef {
        workspace: workspace.to_ascii_lowercase(),
        team: team.to_ascii_uppercase(),
        number,
    })
}

/// The text of a failed create. It holds the provider and the status code only. `team` is the key
/// of the team, for example `ENG`.
pub fn error_text(error: &LinearError, team: &str) -> String {
    match error {
        LinearError::Unauthorized => {
            "Linear refused the key (401). Ask an admin to reconnect Linear on the Integrations page.".to_owned()
        }
        LinearError::RateLimited => "Linear limits the requests of this key (429). Try again later.".to_owned(),
        LinearError::Connection => "Linear did not answer in 10 seconds.".to_owned(),
        LinearError::UnknownTeam => {
            format!("Linear has no team `{team}` for this key. Pick another team on the Integrations page.")
        }
        LinearError::Status(status) => format!("Linear refused the request ({status})."),
        LinearError::Refused { .. } => "Linear refused the request.".to_owned(),
        LinearError::BadAnswer => "Linear sent an answer that Mothtrap cannot read.".to_owned(),
    }
}

/// The text of a failed check of a key on the Integrations page.
pub fn key_error_text(error: &LinearError) -> String {
    match error {
        LinearError::Unauthorized | LinearError::Status(403) => "Linear refused the key.".to_owned(),
        error => error_text(error, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_issue_url_gives_its_parts() {
        let issue = parse_url("https://linear.app/acme/issue/ENG-42").expect("an issue");

        assert_eq!(issue.external_key(), "ENG-42");
        assert_eq!(issue.external_id(), "linear.app/acme/eng-42");
        assert_eq!(issue.url(), "https://linear.app/acme/issue/ENG-42");
    }

    #[test]
    fn a_slug_a_case_change_and_a_fragment_give_the_same_issue() {
        for url in [
            "https://linear.app/acme/issue/ENG-42/card-declined",
            "https://linear.app/acme/issue/eng-42/",
            "https://Linear.app/ACME/issue/ENG-42#comment-1",
            "https://linear.app/acme/issue/ENG-42?x=1",
        ] {
            assert_eq!(
                parse_url(url).map(|issue| issue.external_id()),
                Some("linear.app/acme/eng-42".to_owned()),
                "{url}"
            );
        }
    }

    #[test]
    fn other_urls_give_nothing() {
        for url in [
            "http://linear.app/acme/issue/ENG-42",
            "https://linear.app.evil.example/acme/issue/ENG-42",
            "https://linear.app:8443/acme/issue/ENG-42",
            "https://a:b@linear.app/acme/issue/ENG-42",
            "https://linear.app/acme/project/ENG-42",
            "https://linear.app/acme/issue/ENG",
            "https://linear.app/acme/issue/ENG-0",
            "https://linear.app/acme/issue/42-42",
            "https://linear.app/acme/issue/ENG-42/slug/extra",
            "https://linear.app/issue/ENG-42",
            "linear.app/acme/issue/ENG-42",
        ] {
            assert_eq!(parse_url(url), None, "{url}");
        }
    }
}
