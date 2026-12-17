//! `GET /api/v1/projects/{project}/events/{eventId}`: one event of the project by its event id.

use laravel::prelude::*;
use laravel::str::Uuid;

use super::data;
use crate::models::{Event, Issue};
use crate::queries::issue_detail;
use crate::services::api_tokens::ApiToken;

/// The event with its issue, in the shape of "Get an issue". The id has hyphens or not.
pub async fn show(token: ApiToken, Params((project_id, event_id)): Params<(u64, String)>) -> laravel::Result<Response> {
    let (project, _) = super::project(&token, project_id).await?;
    let event_id = with_hyphens(&event_id.to_lowercase());
    let event_id: Uuid = event_id.parse().map_err(|_| laravel::abort(StatusCode::NOT_FOUND))?;
    let event = Event::query()
        .filter(Event::project_id.eq(project.id) & Event::event_id.eq(event_id))
        .first()
        .await?
        .or_abort(StatusCode::NOT_FOUND)?;
    let issue = Issue::find(event.issue_id).await?.or_abort(StatusCode::NOT_FOUND)?;

    data(issue_detail::for_issue(&issue, Some(event)).await?)
}

/// A 32-character id with no hyphens gets the hyphens of a UUID.
pub fn with_hyphens(id: &str) -> String {
    if id.contains('-') || id.len() != 32 || !id.is_ascii() {
        return id.to_owned();
    }

    format!(
        "{}-{}-{}-{}-{}",
        &id[..8],
        &id[8..12],
        &id[12..16],
        &id[16..20],
        &id[20..]
    )
}

#[cfg(test)]
mod tests {
    use super::with_hyphens;

    #[test]
    fn an_event_id_gets_its_hyphens() {
        assert_eq!(
            with_hyphens("0123456789abcdef0123456789abcdef"),
            "01234567-89ab-cdef-0123-456789abcdef"
        );
        assert_eq!(with_hyphens("abc"), "abc");
    }
}
