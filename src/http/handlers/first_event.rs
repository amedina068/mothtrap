//! The first-run page of a project: the rustybar URL, the browser key, the SDK snippets and a
//! test command. The legacy values (the DSN and the Rollbar browser token) are in a section that
//! is closed at first. The page polls the `firstEvent` prop and shows "First event received" when
//! the first event exists.
//!
//! Each prop is lazy, so the poll (a partial reload of `firstEvent`) runs one query. A project with
//! no Rollbar browser token gets a placeholder and a "Create browser token" button that posts to
//! `project_keys::store`.

use laravel::inertia::{self, Page, props};
use serde_json::json;

use crate::queries::first_event;
use crate::services::project_access::{self, ProjectMember};

/// `GET /projects/{project}/first-event`.
pub async fn show(member: ProjectMember) -> laravel::Result<Page> {
    let manage_keys = member.role >= project_access::MANAGE;
    let id = member.project.id;
    let name = member.project.name;

    Ok(inertia::render(
        "projects/FirstEvent",
        props! {
            project => inertia::lazy(async move || json!({ "id": id, "name": name })),
            connection => inertia::lazy(async move || first_event::connection(id).await),
            client_token => inertia::lazy(async move || first_event::client_token(id).await),
            can => inertia::lazy(async move || json!({ "manageKeys": manage_keys })),
            snippets => inertia::lazy(async move || first_event::snippets(id).await),
            firstEvent => inertia::lazy(async move || first_event::first_event(id).await),
        },
    ))
}
