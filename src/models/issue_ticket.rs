use laravel::model::model;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::models::{IssueId, ProjectId, UserId};
use crate::support::utc;

/// A ticket of an issue in an outside tracker. Mothtrap created it, or a member linked its URL
/// (`linked`). An unlink removes the row only: the ticket stays in the tracker.
#[model]
pub struct IssueTicket {
    pub id: i64,
    pub issue_id: IssueId,
    pub project_id: ProjectId,
    /// The tracker: [`TicketProvider::as_str`].
    pub provider: String,
    /// The canonical lowercase reference, for example `github.com/acme/shop#57`. It is unique for
    /// each issue and provider.
    pub external_id: String,
    /// The reference that the page shows, for example `acme/shop#57`.
    pub external_key: String,
    /// The `https` URL of the ticket.
    pub url: String,
    pub title: String,
    pub created_by_user_id: Option<UserId>,
    /// True for a ticket that a member linked by URL.
    #[default]
    pub linked: bool,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl IssueTicket {
    /// The tickets of the issue, oldest first.
    pub async fn for_issue(issue_id: IssueId) -> laravel::Result<Vec<Self>> {
        Self::query()
            .filter(Self::issue_id.eq(issue_id))
            .order_by(Self::id.asc())
            .get()
            .await
    }

    /// The fields of the issue page, the REST API and the MCP server.
    pub fn fields(&self) -> Value {
        json!({
            "id": self.id,
            "provider": self.provider,
            "external_key": self.external_key,
            "url": self.url,
            "title": self.title,
            "linked": self.linked,
            "created_at": utc::iso_opt(self.created_at),
        })
    }
}

/// The trackers of the tickets. A new tracker adds a variant and needs no schema change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TicketProvider {
    Github,
    Linear,
    Shortcut,
    Jira,
}

impl TicketProvider {
    pub const ALL: [Self; 4] = [Self::Github, Self::Linear, Self::Shortcut, Self::Jira];

    /// The text in `issue_tickets.provider` and in `organization_integrations.provider`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Linear => "linear",
            Self::Shortcut => "shortcut",
            Self::Jira => "jira",
        }
    }

    /// The provider of a form value, or `None`.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|provider| provider.as_str() == text)
    }

    /// The name of the tracker.
    pub fn name(self) -> &'static str {
        match self {
            Self::Github => "GitHub",
            Self::Linear => "Linear",
            Self::Shortcut => "Shortcut",
            Self::Jira => "Jira",
        }
    }

    /// The name of a ticket of the provider, for example "GitHub issue".
    pub fn label(self) -> &'static str {
        match self {
            Self::Github => "GitHub issue",
            Self::Linear => "Linear issue",
            Self::Shortcut => "Shortcut story",
            Self::Jira => "Jira issue",
        }
    }

    /// The word of the tracker for the secret of a connection. GitHub uses an app, so an
    /// organization pastes no secret of GitHub.
    pub fn secret_noun(self) -> &'static str {
        match self {
            Self::Github | Self::Linear => "key",
            Self::Shortcut | Self::Jira => "token",
        }
    }
}
