//! What a person or an agent asks about one project: does it get events, who is in it, and where do
//! its alerts go. The REST API and the MCP tool `get-project` use these reads.
//!
//! No answer has the config of a channel or the email of a member.

use serde::Serialize;

use crate::alerts::senders::ChannelType;
use crate::models::{NotificationChannel, OrganizationId, ProjectId, Role, UserId};
use crate::queries::event_losses::{self, Loss};
use crate::queries::{channels, discarded_groups, members as organization_members};
use crate::services::{mail_health, projects};
use crate::support::utc;

/// Why a project has no new events, or why its alerts did not arrive.
#[derive(Debug, Clone, Serialize)]
pub struct Health {
    /// The time of the newest event, also when the server stored no details of it.
    pub last_event_at: Option<String>,
    pub unresolved_issues: i64,
    /// The events that the server refused in the last 24 hours.
    pub lost_events: Vec<Loss>,
    /// The discarded groups, and the events that the server only counted. No title: it is text from
    /// outside.
    pub discarded: discarded_groups::Totals,
    /// Why the server sends no email, or `None` when it sends email.
    pub mail_problem: Option<String>,
}

pub async fn health(project_id: ProjectId) -> laravel::Result<Health> {
    let totals = projects::issue_totals(&[project_id]).await?.remove(&project_id);

    Ok(Health {
        last_event_at: utc::iso_opt(totals.as_ref().and_then(|totals| totals.last_seen)),
        unresolved_issues: totals.map_or(0, |totals| totals.unresolved),
        lost_events: event_losses::lately(project_id).await?,
        discarded: discarded_groups::totals(project_id).await?.unwrap_or_default(),
        mail_problem: mail_health::message(),
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct Member {
    pub id: UserId,
    pub name: String,
    pub role: Role,
}

/// The members of the organization, in name order.
pub async fn members(organization_id: OrganizationId) -> laravel::Result<Vec<Member>> {
    Ok(organization_members::members(organization_id, false)
        .await?
        .into_iter()
        .map(|member| Member {
            id: member.id,
            name: member.name,
            role: member.role,
        })
        .collect())
}

/// A channel with no secret part (`ChannelType::target`).
#[derive(Debug, Clone, Serialize)]
pub struct Channel {
    pub id: i64,
    pub name: String,
    #[serde(rename = "type")]
    pub channel_type: String,
    pub target: String,
    pub is_active: bool,
    pub last_error: Option<String>,
    pub last_error_at: Option<String>,
}

impl From<NotificationChannel> for Channel {
    fn from(channel: NotificationChannel) -> Self {
        Self {
            id: channel.id,
            target: ChannelType::parse(&channel.channel_type)
                .map(|kind| kind.target(&channel.config))
                .unwrap_or_default(),
            name: channel.name,
            channel_type: channel.channel_type,
            is_active: channel.is_active,
            last_error: channel.last_error,
            last_error_at: utc::iso_opt(channel.last_error_at),
        }
    }
}

/// The channels of the organization, by name.
pub async fn organization_channels(organization_id: OrganizationId) -> laravel::Result<Vec<Channel>> {
    Ok(channels::for_organization(organization_id)
        .await?
        .into_iter()
        .map(Channel::from)
        .collect())
}
