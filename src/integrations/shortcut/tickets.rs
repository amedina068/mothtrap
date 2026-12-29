//! Shortcut stories as the tickets of Mothtrap issues.
//!
//! - [`parse_url`] reads the URL of a story for "Link a ticket":
//!   `https://app.shortcut.com/<workspace>/story/<number>`, with an optional slug after it.
//! - [`error_text`] gives the text of a failed call. It holds the provider and the status only.

use crate::integrations::shortcut::client::ShortcutError;
use crate::integrations::ticket_url;

/// The web host of Shortcut.
pub const HOST: &str = "app.shortcut.com";

/// A story: `https://app.shortcut.com/{workspace}/story/{number}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoryRef {
    /// The URL slug of the workspace, in lowercase.
    pub workspace: String,
    pub number: u64,
}

impl StoryRef {
    /// The canonical lowercase reference, for example `app.shortcut.com/acme/story/42`.
    pub fn external_id(&self) -> String {
        format!("{HOST}/{}/story/{}", self.workspace, self.number)
    }

    /// The reference that the page shows, for example `sc-42`. Shortcut uses it in branch names and
    /// in commit messages.
    pub fn external_key(&self) -> String {
        format!("sc-{}", self.number)
    }

    /// The `https` URL of the story, with no slug.
    pub fn url(&self) -> String {
        format!("https://{}", self.external_id())
    }

    /// The story of a number in the workspace, or `None`.
    pub fn from_number(workspace: &str, number: u64) -> Option<Self> {
        Some(Self {
            workspace: ticket_url::workspace(workspace)?,
            number: (number > 0).then_some(number)?,
        })
    }
}

/// The story of a Shortcut URL, or `None`. The query and the fragment do not count.
pub fn parse_url(text: &str) -> Option<StoryRef> {
    let segments = ticket_url::segments(text, HOST)?;
    let segments: Vec<&str> = segments.iter().map(String::as_str).collect();

    match segments.as_slice() {
        [workspace, "story", number] | [workspace, "story", number, _] => {
            StoryRef::from_number(workspace, ticket_url::number(number)?)
        }
        _ => None,
    }
}

/// The text of a failed create. It holds the provider and the status code only.
pub fn error_text(error: ShortcutError) -> String {
    match error {
        ShortcutError::Unauthorized => {
            "Shortcut refused the token (401). Ask an admin to reconnect Shortcut on the Integrations page.".to_owned()
        }
        ShortcutError::RateLimited => "Shortcut limits the requests of this token (429). Try again later.".to_owned(),
        ShortcutError::Connection => "Shortcut did not answer in 10 seconds.".to_owned(),
        // The team or the state of the settings is gone. A save reads them again.
        ShortcutError::Status(status @ (400 | 404 | 422)) => format!(
            "Shortcut did not accept the story ({status}). Ask an admin to save the Shortcut settings again on the \
             Integrations page."
        ),
        ShortcutError::Status(status) => format!("Shortcut refused the request ({status})."),
        ShortcutError::BadAnswer => "Shortcut sent an answer that Mothtrap cannot read.".to_owned(),
    }
}

/// The text of a failed check of a token on the Integrations page.
pub fn token_error_text(error: ShortcutError) -> String {
    match error {
        ShortcutError::Unauthorized | ShortcutError::Status(403) => "Shortcut refused the token.".to_owned(),
        ShortcutError::Status(status) => format!("Shortcut refused the request ({status})."),
        error => error_text(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_story_url_gives_its_parts() {
        for url in [
            "https://app.shortcut.com/acme/story/42",
            "https://app.shortcut.com/acme/story/42/card-declined",
            "https://App.Shortcut.com/ACME/story/42/?vc_group_by=day#activity-7",
        ] {
            let story = parse_url(url).expect(url);

            assert_eq!(story.external_key(), "sc-42", "{url}");
            assert_eq!(story.external_id(), "app.shortcut.com/acme/story/42", "{url}");
            assert_eq!(story.url(), "https://app.shortcut.com/acme/story/42", "{url}");
        }
    }

    #[test]
    fn other_urls_give_nothing() {
        for url in [
            "http://app.shortcut.com/acme/story/42",
            "https://app.shortcut.com.evil.example/acme/story/42",
            "https://app.shortcut.com:8443/acme/story/42",
            "https://a:b@app.shortcut.com/acme/story/42",
            "https://app.shortcut.com/acme/epic/42",
            "https://app.shortcut.com/acme/story/0",
            "https://app.shortcut.com/acme/story/sc-42",
            "https://app.shortcut.com/acme/story/42/slug/extra",
            "https://app.shortcut.com/story/42",
            "app.shortcut.com/acme/story/42",
        ] {
            assert_eq!(parse_url(url), None, "{url}");
        }
    }
}
