//! The discarded groups of a project: the list, and the stop of a discard.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::json;

use crate::actions::discarded_groups;
use crate::http::toast_success;
use crate::models::User;
use crate::queries;
use crate::services::page;
use crate::services::project_access::{self, ProjectMember};

/// The `{group}` of the route.
#[derive(Deserialize)]
pub struct GroupParam {
    group: i64,
}

/// `GET /projects/{project}/discarded-groups`. Each member can read the list.
pub async fn index(ProjectMember { project, role }: ProjectMember) -> laravel::Result<Page> {
    let groups = queries::discarded_groups::page(project.id).await?;
    let rows = queries::discarded_groups::fields(groups.items()).await?;

    Ok(inertia::render(
        "projects/DiscardedGroups",
        props! {
            project => json!({ "id": project.id, "name": project.name }),
            groups => page::from_offset(&groups, rows),
            can => json!({ "manage": role >= project_access::MANAGE }),
        },
    ))
}

/// `DELETE /projects/{project}/discarded-groups/{group}`.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(GroupParam { group }): Params<GroupParam>,
    member: ProjectMember,
) -> laravel::Result<Redirect> {
    discarded_groups::stop(&member.project, group, &user).await?;
    toast_success("Discard stopped. The next event makes a new issue.")?;

    Ok(Redirect::back())
}
