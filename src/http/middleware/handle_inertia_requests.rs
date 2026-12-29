use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

use crate::models::{Project, ProjectId, User, UserId};
use crate::queries;
use crate::services::{current_organization, mail_health};

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    /// The props of each page, as in the PHP app: `name`, `auth.user`, `sidebarOpen`, and the lazy
    /// `workspace` and `mail_health`. The framework adds `errors`.
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<User> = request.user().await?;
        let sidebar_open = request.cookie("sidebar_state").is_none_or(|value| value == "true");
        let current_project = request
            .route("project")
            .and_then(|id| id.parse::<i64>().ok())
            .map(ProjectId::new);
        let workspace_user = user.clone();
        let logged_in = user.is_some();

        Ok(props! {
            name => laravel::config().app.name.clone(),
            auth => json!({ "user": user.as_ref().map(SharedUser::from) }),
            sidebarOpen => sidebar_open,
            workspace => inertia::lazy(async move || workspace(workspace_user, current_project).await),
            mail_health => inertia::lazy(async move || if logged_in { mail_health::banner() } else { None }),
        })
    }

    /// No `Error` page exists in `resources/js/pages`, so errors use the framework's error pages.
    /// The React app shows a toast for them.
    fn error_page(&self) -> Option<&str> {
        None
    }
}

/// The fields of the logged-in user that each page can read. A list of fields, not the model, so
/// a new column never reaches a page.
#[derive(Serialize)]
struct SharedUser {
    id: UserId,
    name: String,
    email: String,
    two_factor_enabled: bool,
}

impl From<&User> for SharedUser {
    fn from(user: &User) -> Self {
        Self {
            id: user.id,
            name: user.name.clone(),
            email: user.email.clone(),
            two_factor_enabled: user.has_enabled_two_factor_authentication(),
        }
    }
}

/// The organization, its projects that the user can open and the current project, for the sidebar and the project
/// switcher.
async fn workspace(user: Option<User>, current_project: Option<ProjectId>) -> laravel::Result<Value> {
    let Some(user) = user else {
        return Ok(Value::Null);
    };
    let Some(membership) = current_organization::for_user(&user).await? else {
        return Ok(Value::Null);
    };

    let projects = queries::projects::visible_in_organization(membership.organization.id, user.id).await?;
    let not_new = queries::projects::with_a_first_issue(membership.organization.id).await?;
    // The menu shows the setup guide until the first issue of the project. It does not come back when a
    // person deletes all the issues.
    let summary = |project: &Project| {
        json!({
            "id": project.id,
            "name": project.name,
            "platform": project.platform,
            "had_issue": not_new.contains(&project.id),
        })
    };
    let current = projects
        .iter()
        .find(|project| Some(project.id) == current_project)
        .map(summary);

    Ok(json!({
        "organization": {
            "id": membership.organization.id,
            "name": membership.organization.name,
            "role": membership.role,
        },
        "projects": projects.iter().map(summary).collect::<Vec<_>>(),
        "project": current,
    }))
}
