use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

use crate::models::{Project, ProjectId, User, UserId};
use crate::queries;
use crate::services::{current_organization, legacy_notice, mail_health};

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    /// The props of each page, as in the PHP app: `name`, `auth.user`, `sidebarOpen`, and the lazy
    /// `workspace` and `mail_health`. The framework adds `errors`. A project page also gets the lazy
    /// `legacy_notice`: the notice of a project that still sends Sentry or Rollbar payloads, or null.
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<User> = request.user().await?;
        let sidebar_open = request.cookie("sidebar_state").is_none_or(|value| value == "true");
        let current_project = request
            .route("project")
            .and_then(|id| id.parse::<i64>().ok())
            .map(ProjectId::new);
        let workspace_user = user.clone();
        let notice_user = user.as_ref().map(|user| user.id);
        let logged_in = user.is_some();

        Ok(props! {
            name => laravel::config().app.name.clone(),
            auth => json!({ "user": user.as_ref().map(SharedUser::from) }),
            sidebarOpen => sidebar_open,
            workspace => inertia::lazy(async move || workspace(workspace_user, current_project).await),
            mail_health => inertia::lazy(async move || if logged_in { mail_health::message() } else { None }),
            legacy_notice => inertia::lazy(async move || match (notice_user, current_project) {
                (Some(user), Some(project)) => legacy_notice::for_user(user, project).await,
                _ => Ok(None),
            }),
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

/// The organization, its projects and the current project, for the sidebar and the project
/// switcher.
async fn workspace(user: Option<User>, current_project: Option<ProjectId>) -> laravel::Result<Value> {
    let Some(user) = user else {
        return Ok(Value::Null);
    };
    let Some(membership) = current_organization::for_user(&user).await? else {
        return Ok(Value::Null);
    };

    let projects = queries::projects::live_of_organization(membership.organization.id).await?;
    let summary = |project: &Project| json!({ "id": project.id, "name": project.name, "platform": project.platform });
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
