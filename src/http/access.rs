//! The access check of the `/projects/{project}` routes, as handler arguments (extractors).
//!
//! A handler of a project route takes [`ProjectMember`], [`ProjectManager`] or [`ProjectIssue`] to
//! get the project. The extractor finds the project of the route and checks the role of the
//! logged-in user before the handler runs, and before `Valid<T>` reads the form. A handler that
//! does not take one of these types has no project, so a new handler cannot forget the check.
//! `tests/project_routes.rs` sends each project route as a user of another organization and
//! expects 404.
//!
//! - A missing project, a deleted project and a project of another organization answer 404, so
//!   the answer never shows that the project exists. A missing issue and an issue of another
//!   project also answer 404.
//! - A role below the role of [`ProjectManager`] answers 403.

use std::fmt;
use std::marker::PhantomData;
use std::ops::Deref;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use laravel::prelude::*;
use serde::Deserialize;

use crate::models::{Issue, IssueId, Project, User};
use crate::services::project_access::{self, ProjectMember};

impl<S: Send + Sync> FromRequestParts<S> for ProjectMember {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let Authenticated(user) = Authenticated::<User>::from_request_parts(parts, state).await?;
        let project = Project::from_request_parts(parts, state).await?;
        let role = project_access::view(&user, &project).await?;

        Ok(Self { project, role })
    }
}

/// The 403 of [`ProjectManager`] for a role that is too low.
pub trait Denial: Send + Sync + 'static {
    fn error() -> laravel::Error;
}

/// A 403 with the standard text of the status.
pub struct Forbidden;

impl Denial for Forbidden {
    fn error() -> laravel::Error {
        laravel::abort(StatusCode::FORBIDDEN)
    }
}

/// A 403 with "This action is unauthorized.", the answer of a form whose `authorize` returns
/// false.
pub struct NotAuthorized;

impl Denial for NotAuthorized {
    fn error() -> laravel::Error {
        laravel::abort_with(StatusCode::FORBIDDEN, "This action is unauthorized.")
    }
}

/// A [`ProjectMember`] with a role that can manage the project: the settings, the keys and the
/// alert rules (`project_access::MANAGE`). A lower role gets the 403 of `D`.
pub struct ProjectManager<D: Denial = Forbidden> {
    member: ProjectMember,
    denial: PhantomData<D>,
}

impl<D: Denial> ProjectManager<D> {
    pub fn into_project(self) -> Project {
        self.member.project
    }
}

impl<D: Denial> Deref for ProjectManager<D> {
    type Target = ProjectMember;

    fn deref(&self) -> &ProjectMember {
        &self.member
    }
}

impl<D: Denial> fmt::Debug for ProjectManager<D> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("ProjectManager").field(&self.member).finish()
    }
}

impl<S: Send + Sync, D: Denial> FromRequestParts<S> for ProjectManager<D> {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let member = ProjectMember::from_request_parts(parts, state).await?;

        if member.role < project_access::MANAGE {
            return Err(D::error());
        }

        Ok(Self {
            member,
            denial: PhantomData,
        })
    }
}

/// The issue of the route `/projects/{project}/issues/{issue}`, and the [`ProjectMember`] of its
/// project.
#[derive(Debug, Clone)]
pub struct ProjectIssue {
    pub member: ProjectMember,
    pub issue: Issue,
}

#[derive(Deserialize)]
struct IssueParam {
    issue: IssueId,
}

impl<S: Send + Sync> FromRequestParts<S> for ProjectIssue {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let member = ProjectMember::from_request_parts(parts, state).await?;
        let Params(IssueParam { issue }) = Params::<IssueParam>::from_request_parts(parts, state).await?;
        let issue = project_access::issue(&member.project, issue).await?;

        Ok(Self { member, issue })
    }
}
