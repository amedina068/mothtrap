//! The tickets of an issue: create a ticket in a tracker, link the URL of a ticket, and unlink a
//! ticket. Each member of the organization can do all three. The route of the create has a
//! throttle of 10 requests each minute for each user.

use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Deserialize;

use crate::actions::issues::tickets;
use crate::http::access::ProjectIssue;
use crate::http::toast_success;
use crate::models::{TicketProvider, User};

#[laravel::input]
#[validate(authenticated)]
pub struct NewTicket {
    #[validate(required, max_length(16))]
    pub provider: String,
    #[validate(required, max_length(255))]
    pub title: String,
    #[validate(max_length(65000))]
    pub body: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TicketLink {
    #[validate(required, max_length(2048))]
    pub url: String,
}

#[derive(Deserialize)]
pub struct TicketParam {
    ticket: i64,
}

/// `POST /projects/{project}/issues/{issue}/tickets`.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    ProjectIssue { member, issue }: ProjectIssue,
    Valid(input): Valid<NewTicket>,
) -> laravel::Result<Redirect> {
    let Some(provider) = TicketProvider::parse(&input.provider) else {
        invalid!(provider => "Pick a ticket provider from the list.");
    };
    let title = input.title.trim();

    if title.is_empty() {
        invalid!(title => "The title is required.");
    }

    let ticket = tickets::create(
        &member.project,
        issue.id,
        &user,
        provider,
        title,
        input.body.as_deref().unwrap_or_default(),
    )
    .await?;

    toast_success(format!("{} {} created.", provider.label(), ticket.external_key))?;

    Ok(Redirect::back())
}

/// `POST /projects/{project}/issues/{issue}/tickets/link`.
pub async fn link(
    Authenticated(user): Authenticated<User>,
    ProjectIssue { member, issue }: ProjectIssue,
    Valid(input): Valid<TicketLink>,
) -> laravel::Result<Redirect> {
    let ticket = tickets::link(&member.project, issue.id, &user, &input.url).await?;

    toast_success(format!("Ticket {} linked.", ticket.external_key))?;

    Ok(Redirect::back())
}

/// `DELETE /projects/{project}/issues/{issue}/tickets/{ticket}`. The ticket stays in the tracker.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    ProjectIssue { member, issue }: ProjectIssue,
    Params(TicketParam { ticket }): Params<TicketParam>,
) -> laravel::Result<Redirect> {
    let ticket = tickets::unlink(&member.project, issue.id, &user, ticket).await?;

    toast_success(format!("Ticket {} unlinked.", ticket.external_key))?;

    Ok(Redirect::back())
}
