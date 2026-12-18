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

use crate::integrations::github::{self, tickets};
use crate::models::{ActivityKind, IssueId, IssueTicket, Project, TicketProvider, User};
use crate::services::issue_tickets::{GithubTarget, NOT_CONNECTED};
use crate::support::{transaction, utc};

use super::change_state::{self, ActivityRow};

pub const ALREADY_LINKED: &str = "This ticket is already linked to the issue.";
pub const BAD_URL: &str = "Paste the URL of a GitHub issue, for example https://github.com/acme/shop/issues/57.";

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
    };

    save(project, issue_id, actor, ticket, ActivityKind::TicketCreated).await
}

/// Saves the URL of a ticket that exists. Mothtrap does not call the tracker for a link.
pub async fn link(project: &Project, issue_id: IssueId, actor: &User, url: &str) -> laravel::Result<IssueTicket> {
    change_state::authorize(project, actor).await?;

    let Some(issue) = tickets::parse_url(url, &github::allowed_web_urls().await?) else {
        invalid!(url => BAD_URL);
    };
    let ticket = NewTicket {
        provider: TicketProvider::Github,
        external_id: issue.external_id(),
        external_key: issue.external_key(),
        url: issue.url(),
        title: issue.external_key(),
        linked: true,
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
            actor,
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
            .filter(col("id").eq(issue_id) & col("project_id").eq(project.id))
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
            actor,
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
