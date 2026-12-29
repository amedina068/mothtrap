//! The tickets of an issue: create a ticket in the tracker, link the URL of a ticket that exists,
//! and unlink a ticket. Each one writes its row and its activity row in one transaction. An unlink
//! removes the row in Mothtrap only: the ticket stays in the tracker.
//!
//! A create calls the tracker before the transaction, so a slow tracker does not hold the write
//! lock. A failed call saves nothing, and its text goes back as a validation error.

use laravel::db::{self, col, values};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use crate::actions::tracker_connection;
use crate::integrations::github::{self, tickets};
use crate::integrations::jira::{self, client::JiraError};
use crate::integrations::linear::{self, client::LinearError};
use crate::integrations::shortcut::{self, client::NewStory, client::ShortcutError};
use crate::models::{
    ActivityKind, IssueId, IssueTicket, LinearSettings, OrganizationIntegration, Project, ShortcutSettings,
    TicketProvider, User,
};
use crate::services::issue_tickets::{GithubTarget, NOT_CONNECTED};
use crate::services::tracker_targets::{self, JiraDestination, LinearDestination, ShortcutDestination, TrackerTarget};
use crate::services::{app_url, short_ids};
use crate::support::{transaction, utc};

use super::change_state::{self, ActivityRow};

pub const ALREADY_LINKED: &str = "This ticket is already linked to the issue.";
pub const BAD_URL: &str = "Paste the URL of a ticket in GitHub, Linear, Shortcut or Jira, for example https://github.com/acme/shop/issues/57.";

/// A ticket before it is saved.
struct NewTicket {
    provider: TicketProvider,
    external_id: String,
    external_key: String,
    url: String,
    title: String,
    linked: bool,
}

/// Creates the ticket in the tracker and saves its link. A failed call gives a validation error on
/// `provider` with a text that holds the provider and the status only.
pub async fn create(
    project: &Project,
    issue_id: IssueId,
    actor: &User,
    provider: TicketProvider,
    title: &str,
    body: &str,
) -> laravel::Result<IssueTicket> {
    change_state::authorize(project, actor).await?;

    let ticket = match provider {
        TicketProvider::Github => create_github(project, issue_id, title, body).await?,
        TicketProvider::Linear => create_linear(project, issue_id, title, body).await?,
        TicketProvider::Shortcut => create_shortcut(project, issue_id, title, body).await?,
        TicketProvider::Jira => create_jira(project, issue_id, title, body).await?,
    };

    save(project, issue_id, actor, ticket, ActivityKind::TicketCreated).await
}

/// Saves the URL of a ticket that exists. Mothtrap does not call the tracker for a link.
pub async fn link(project: &Project, issue_id: IssueId, actor: &User, url: &str) -> laravel::Result<IssueTicket> {
    change_state::authorize(project, actor).await?;

    let ticket = if let Some(issue) = linear::tickets::parse_url(url) {
        NewTicket {
            provider: TicketProvider::Linear,
            external_id: issue.external_id(),
            external_key: issue.external_key(),
            url: issue.url(),
            title: issue.external_key(),
            linked: true,
        }
    } else if let Some(story) = shortcut::tickets::parse_url(url) {
        NewTicket {
            provider: TicketProvider::Shortcut,
            external_id: story.external_id(),
            external_key: story.external_key(),
            url: story.url(),
            title: story.external_key(),
            linked: true,
        }
    } else if let Some(issue) = jira::tickets::parse_url(url) {
        NewTicket {
            provider: TicketProvider::Jira,
            external_id: issue.external_id(),
            external_key: issue.external_key(),
            url: issue.url(),
            title: issue.external_key(),
            linked: true,
        }
    } else if let Some(issue) = tickets::parse_url(url, &github::allowed_web_urls().await?) {
        NewTicket {
            provider: TicketProvider::Github,
            external_id: issue.external_id(),
            external_key: issue.external_key(),
            url: issue.url(),
            title: issue.external_key(),
            linked: true,
        }
    } else {
        invalid!(url => BAD_URL);
    };

    save(project, issue_id, actor, ticket, ActivityKind::TicketLinked).await
}

/// Removes the link of the ticket. A ticket of another issue answers 404.
pub async fn unlink(
    project: &Project,
    issue_id: IssueId,
    actor: &User,
    ticket_id: i64,
) -> laravel::Result<IssueTicket> {
    change_state::authorize(project, actor).await?;

    transaction::write(async |_| {
        let ticket = IssueTicket::query()
            .filter(
                IssueTicket::id.eq(ticket_id)
                    & IssueTicket::issue_id.eq(issue_id)
                    & IssueTicket::project_id.eq(project.id),
            )
            .first()
            .await?
            .or_abort(404)?;

        db::table("issue_tickets")
            .filter(col("id").eq(ticket.id))
            .delete()
            .await?;
        change_state::record(
            actor.into(),
            vec![activity(
                issue_id,
                ActivityKind::TicketUnlinked,
                &ticket.provider,
                &ticket.external_key,
                &ticket.url,
            )],
        )
        .await?;

        Ok(ticket)
    })
    .await
}

async fn create_github(project: &Project, issue_id: IssueId, title: &str, body: &str) -> laravel::Result<NewTicket> {
    let linked = match GithubTarget::for_project(project).await? {
        GithubTarget::Ready(linked) => linked,
        GithubTarget::Unavailable { reason, .. } => invalid!(provider => reason),
        GithubTarget::NotConnected => invalid!(provider => NOT_CONNECTED),
    };
    let repository = format!("{}/{}", linked.link.owner, linked.link.name);

    match tickets::create(&linked, title, body).await {
        Ok(issue) => Ok(NewTicket {
            provider: TicketProvider::Github,
            external_id: issue.external_id(),
            external_key: issue.external_key(),
            url: issue.url(),
            title: title.to_owned(),
            linked: false,
        }),
        Err(error) => {
            tracing::info!(provider = "github", project = %project.id, issue = %issue_id, error = %error, "The ticket was not created.");

            invalid!(provider => tickets::error_text(&error, &repository))
        }
    }
}

/// Creates the issue in the default team, then adds the link back to the Mothtrap issue. A failed
/// link back keeps the ticket, because the issue exists in Linear.
async fn create_linear(project: &Project, issue_id: IssueId, title: &str, body: &str) -> laravel::Result<NewTicket> {
    let target = tracker_targets::linear(project.organization_id).await?;
    let (mut integration, LinearDestination { api_key, team }) = ready(target, TicketProvider::Linear)?;

    let created = match linear::client::create_issue(&api_key, &team.id, title, body).await {
        Ok(created) => created,
        Err(error) => {
            tracing::info!(provider = "linear", project = %project.id, issue = %issue_id, error = ?error, "The ticket was not created.");

            if error == LinearError::Unauthorized {
                tracker_connection::mark_refused(&mut integration, TicketProvider::Linear).await?;
            }

            invalid!(provider => linear::tickets::error_text(&error, &team.key));
        }
    };

    let back_url = back_url(project, issue_id);

    if let Err(error) = linear::client::link_url(&api_key, &created.id, &back_url, &short_ids::format(issue_id)).await {
        tracing::info!(provider = "linear", project = %project.id, issue = %issue_id, error = ?error, "The link back to Mothtrap was not added.");
    }

    let url_key = integration.read_settings::<LinearSettings>().url_key;
    let Some(issue) = linear::tickets::parse_url(&created.url)
        .or_else(|| linear::tickets::IssueRef::from_identifier(&url_key, &created.identifier))
    else {
        invalid!(provider => linear::tickets::error_text(&LinearError::BadAnswer, &team.key));
    };

    Ok(NewTicket {
        provider: TicketProvider::Linear,
        external_id: issue.external_id(),
        external_key: issue.external_key(),
        url: issue.url(),
        title: title.to_owned(),
        linked: false,
    })
}

/// Creates a story of the type "bug" in the team of the settings. The story has the link back to the
/// Mothtrap issue as an external link.
async fn create_shortcut(project: &Project, issue_id: IssueId, title: &str, body: &str) -> laravel::Result<NewTicket> {
    let target = tracker_targets::shortcut(project.organization_id).await?;
    let (mut integration, destination) = ready(target, TicketProvider::Shortcut)?;
    let ShortcutDestination {
        api_token,
        team,
        workflow_state_id,
    } = destination;
    let story = NewStory {
        name: title,
        description: body,
        team_id: team.as_ref().map(|team| team.id.as_str()),
        workflow_state_id,
        back_url: &back_url(project, issue_id),
    };

    let created = match shortcut::client::create_story(&api_token, story).await {
        Ok(created) => created,
        Err(error) => {
            tracing::info!(provider = "shortcut", project = %project.id, issue = %issue_id, error = ?error, "The ticket was not created.");

            if error == ShortcutError::Unauthorized {
                tracker_connection::mark_refused(&mut integration, TicketProvider::Shortcut).await?;
            }

            invalid!(provider => shortcut::tickets::error_text(error));
        }
    };
    // The story exists now, so an unknown form of its URL must not lose it.
    let url_slug = integration.read_settings::<ShortcutSettings>().url_slug;
    let Some(story) = shortcut::tickets::parse_url(&created.app_url)
        .or_else(|| shortcut::tickets::StoryRef::from_number(&url_slug, created.id))
    else {
        invalid!(provider => shortcut::tickets::error_text(ShortcutError::BadAnswer));
    };

    Ok(NewTicket {
        provider: TicketProvider::Shortcut,
        external_id: story.external_id(),
        external_key: story.external_key(),
        url: story.url(),
        title: title.to_owned(),
        linked: false,
    })
}

/// Creates the issue in the project of the settings, then adds the link back to the Mothtrap issue. A
/// failed link back keeps the ticket, because the issue exists in Jira.
async fn create_jira(project: &Project, issue_id: IssueId, title: &str, body: &str) -> laravel::Result<NewTicket> {
    let target = tracker_targets::jira(project.organization_id).await?;
    let (mut integration, destination) = ready(target, TicketProvider::Jira)?;
    let config = &destination.config;
    let JiraDestination {
        project: jira_project,
        issue_type,
        ..
    } = &destination;
    let new_issue = jira::client::NewIssue {
        project_id: &jira_project.id,
        issue_type_id: &issue_type.id,
        summary: title,
        body,
    };

    let created = match jira::client::create_issue(config, new_issue).await {
        Ok(created) => created,
        Err(error) => {
            // The reason of Jira can hold a value of the form, so the log has the kind only.
            tracing::info!(provider = "jira", project = %project.id, issue = %issue_id, "The ticket was not created.");

            if error == JiraError::Unauthorized {
                tracker_connection::mark_refused(&mut integration, TicketProvider::Jira).await?;
            }

            invalid!(provider => jira::tickets::error_text(&error));
        }
    };
    let Some(issue) = jira::tickets::IssueRef::from_key(&config.site, &created.key) else {
        invalid!(provider => jira::tickets::error_text(&JiraError::BadAnswer));
    };
    let (key, url) = (issue.external_key(), back_url(project, issue_id));

    if let Err(error) = jira::client::link_url(config, &key, &url, &short_ids::format(issue_id)).await {
        tracing::info!(provider = "jira", project = %project.id, issue = %issue_id, error = ?error, "The link back to Mothtrap was not added.");
    }

    Ok(NewTicket {
        provider: TicketProvider::Jira,
        external_id: issue.external_id(),
        external_key: key,
        url: issue.url(),
        title: title.to_owned(),
        linked: false,
    })
}

/// The connection and the destination, or a validation error on `provider`.
fn ready<T>(target: TrackerTarget<T>, provider: TicketProvider) -> laravel::Result<(Box<OrganizationIntegration>, T)> {
    let name = provider.name();

    match target {
        TrackerTarget::Ready {
            integration,
            destination,
        } => Ok((integration, destination)),
        TrackerTarget::Broken { .. } => {
            invalid!(provider => format!("{name} is not ready. Ask an admin to reconnect {name} on the Integrations page."))
        }
        TrackerTarget::Unfinished { .. } => {
            invalid!(provider => format!("{name} is not ready. Ask an admin to finish the {name} setup on the Integrations page."))
        }
        TrackerTarget::NotConnected => invalid!(provider => NOT_CONNECTED),
    }
}

/// The URL of the Mothtrap issue, for the link back.
fn back_url(project: &Project, issue_id: IssueId) -> String {
    app_url::to(&format!("/projects/{}/issues/{issue_id}", project.id))
}

async fn is_linked(issue_id: IssueId, ticket: &NewTicket) -> laravel::Result<bool> {
    db::table("issue_tickets")
        .filter(
            col("issue_id").eq(issue_id)
                & col("provider").eq(ticket.provider.as_str())
                & col("external_id").eq(ticket.external_id.as_str()),
        )
        .exists()
        .await
}

async fn save(
    project: &Project,
    issue_id: IssueId,
    actor: &User,
    ticket: NewTicket,
    kind: ActivityKind,
) -> laravel::Result<IssueTicket> {
    let id = transaction::write(async |_| {
        let found = db::table("issues")
            .filter(col("id").eq(issue_id) & col("project_id").eq(project.id) & col("deleted_at").is_null())
            .exists()
            .await?;
        if !found {
            laravel::abort!(404);
        }

        if is_linked(issue_id, &ticket).await? {
            let field = if ticket.linked { "url" } else { "provider" };

            invalid!(field.to_owned() => ALREADY_LINKED);
        }

        let now = utc::now();
        let id = db::table("issue_tickets")
            .insert_get_id(
                values! {
                    issue_id: issue_id,
                    project_id: project.id,
                    provider: ticket.provider.as_str(),
                    external_id: ticket.external_id.as_str(),
                    external_key: ticket.external_key.as_str(),
                    url: ticket.url.as_str(),
                    title: ticket.title.as_str(),
                    created_by_user_id: actor.id,
                    linked: ticket.linked,
                    created_at: now,
                    updated_at: now,
                },
                "id",
            )
            .await?;
        change_state::record(
            actor.into(),
            vec![activity(
                issue_id,
                kind,
                ticket.provider.as_str(),
                &ticket.external_key,
                &ticket.url,
            )],
        )
        .await?;

        Ok(id)
    })
    .await?;

    IssueTicket::find(id).await?.or_abort(404)
}

fn activity(issue_id: IssueId, kind: ActivityKind, provider: &str, external_key: &str, url: &str) -> ActivityRow {
    ActivityRow {
        issue_id,
        kind,
        data: Some(json!({ "provider": provider, "external_key": external_key, "url": url })),
    }
}
