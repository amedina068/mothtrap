//! The first-run page of a project: the Mothtrap URL, the browser key, the SDK snippets and a
//! test command. The page polls the `firstEvent` prop and shows "First event received" when the
//! first event exists. The `alerts` prop is for the step "Where do alerts go?".
//!
//! Each prop is lazy, so the poll (a partial reload of `firstEvent`) runs one query.

use laravel::inertia::{self, Page, props};
use serde_json::json;

use crate::queries::{channels, first_event};
use crate::services::project_access::{self, ProjectMember};

/// `GET /projects/{project}/first-event`.
pub async fn show(member: ProjectMember) -> laravel::Result<Page> {
    let manage_keys = member.role >= project_access::MANAGE;
    let id = member.project.id;
    let name = member.project.name.clone();
    // The page opens the snippets of this platform. `null` until a person or the first event sets it.
    let platform = member.project.platform.clone();
    let project = member.project;

    Ok(inertia::render(
        "projects/FirstEvent",
        props! {
            project => inertia::lazy(async move || json!({ "id": id, "name": name, "platform": platform })),
            connection => inertia::lazy(async move || first_event::connection(id).await),
            can => inertia::lazy(async move || json!({ "manageKeys": manage_keys })),
            alerts => inertia::lazy(async move || channels::of_project(&project, manage_keys).await),
            snippets => inertia::lazy(async move || first_event::snippets(id).await),
            firstEvent => inertia::lazy(async move || first_event::first_event(id).await),
        },
    ))
}
