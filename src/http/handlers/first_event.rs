//! The first-run page of a project: the DSN, the Rollbar browser token, the SDK snippets and a
//! test command. The page polls the `firstEvent` prop and shows "First event received" when the
//! first event exists.
//!
//! Each prop is lazy, so the poll (a partial reload of `firstEvent`) runs one query. A project with
//! no browser token gets a placeholder and a "Create browser token" button that posts to
//! `project_keys::store`.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use serde_json::json;

use crate::models::{Project, User};
use crate::queries::first_event;
use crate::services::project_access;

/// `GET /projects/{project}/first-event`.
pub async fn show(Authenticated(user): Authenticated<User>, project: Project) -> laravel::Result<Page> {
    let role = project_access::view(&user, &project).await?;
    let id = project.id;
    let name = project.name;
    let manage_keys = role >= project_access::MANAGE;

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
