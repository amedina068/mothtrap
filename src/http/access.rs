//! The access checks of the web routes and of the REST API, as handler arguments (extractors).
//!
//! A handler takes one of these types to get the record of the route. The extractor finds the
//! record and checks the role of the user before the handler runs, and before `Valid<T>` reads the
//! form. A handler that does not take one of these types has no record, so a new handler cannot
//! forget the check. `tests/project_routes.rs` sends each project route of the web and of the API
//! as a user of another organization and expects 404.
//!
//! - The project routes: [`ProjectMember`], [`ProjectManager`] and [`ProjectIssue`]. A missing
//!   project, a deleted project and a project of another organization answer 404, so the answer
//!   never shows that the project exists. A missing issue and an issue of another project also
//!   answer 404.
//! - The organization routes (members, invitations, channels): [`Membership`] (the current
//!   organization of the user, 404 with no organization), [`OrganizationManager`],
//!   [`ManagedChannel`] and [`ManagedInvitation`]. A channel or an invitation of another
//!   organization answers 404. `POST /channels` can name a project in its form, so
//!   `channels::store` checks the role itself, before it validates the form.
//! - The REST API: [`ApiProject`], [`ApiProjectManager`], [`ApiAlertRule`], [`ApiIssue`] and
//!   [`ApiOrganizationManager`], for the user of the API token.
//! - A role below admin answers 403 where the route needs admin. The 403 message of each route
//!   stays as it was: see [`Denial`].

use std::fmt;
use std::marker::PhantomData;
use std::ops::Deref;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use laravel::prelude::*;
use serde::Deserialize;

use crate::http::handlers::api;
use crate::models::{AlertRule, Issue, IssueId, NotificationChannel, OrganizationInvitation, Project, Role, User};
use crate::queries;
use crate::services::api_tokens::ApiToken;
use crate::services::current_organization::{self, Membership};
use crate::services::project_access::{self, ProjectMember};
use crate::services::short_ids;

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
        laravel::abort_with(StatusCode::FORBIDDEN, api::UNAUTHORIZED)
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

/// The current organization of the logged-in user and the role. A user with no organization gets
/// 404.
impl<S: Send + Sync> FromRequestParts<S> for Membership {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let Authenticated(user) = Authenticated::<User>::from_request_parts(parts, state).await?;

        current_organization::for_user_or_fail(&user).await
    }
}

/// A [`Membership`] with the role `admin` or `owner`. A lower role gets the 403 of `D`.
pub struct OrganizationManager<D: Denial = Forbidden> {
    membership: Membership,
    denial: PhantomData<D>,
}

impl<D: Denial> Deref for OrganizationManager<D> {
    type Target = Membership;

    fn deref(&self) -> &Membership {
        &self.membership
    }
}

impl<D: Denial> fmt::Debug for OrganizationManager<D> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("OrganizationManager")
            .field(&self.membership)
            .finish()
    }
}

impl<S: Send + Sync, D: Denial> FromRequestParts<S> for OrganizationManager<D> {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let membership = Membership::from_request_parts(parts, state).await?;

        if !membership.has_role(Role::Admin) {
            return Err(D::error());
        }

        Ok(Self {
            membership,
            denial: PhantomData,
        })
    }
}

/// The notification channel of the route `/channels/{channel}`, for an admin or an owner of the
/// current organization. The role check comes first (403), then the channel (404). The extractor
/// also puts a copy in the request extensions, so the `rules` of a form can read the channel.
#[derive(Debug, Clone)]
pub struct ManagedChannel {
    pub membership: Membership,
    pub channel: NotificationChannel,
}

#[derive(Deserialize)]
struct ChannelParam {
    channel: i64,
}

impl<S: Send + Sync> FromRequestParts<S> for ManagedChannel {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let manager = OrganizationManager::<Forbidden>::from_request_parts(parts, state).await?;
        let Params(ChannelParam { channel }) = Params::<ChannelParam>::from_request_parts(parts, state).await?;
        let channel = queries::channels::find_in_organization(manager.organization.id, channel)
            .await?
            .or_abort(StatusCode::NOT_FOUND)?;
        let managed = Self {
            membership: manager.membership,
            channel,
        };

        parts.extensions.insert(managed.clone());

        Ok(managed)
    }
}

/// The invitation of the route `/members/invitations/{invitation}`. An invitation of another
/// organization answers 404 for each role. Then a role below admin gets 403.
#[derive(Debug, Clone)]
pub struct ManagedInvitation {
    pub membership: Membership,
    pub invitation: OrganizationInvitation,
}

#[derive(Deserialize)]
struct InvitationParam {
    invitation: i64,
}

impl<S: Send + Sync> FromRequestParts<S> for ManagedInvitation {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let Params(InvitationParam { invitation }) =
            Params::<InvitationParam>::from_request_parts(parts, state).await?;
        let membership = Membership::from_request_parts(parts, state).await?;
        let invitation = OrganizationInvitation::find(invitation)
            .await?
            .filter(|invitation| invitation.organization_id == membership.organization.id)
            .or_abort(StatusCode::NOT_FOUND)?;

        if !membership.has_role(Role::Admin) {
            return Err(Forbidden::error());
        }

        Ok(Self { membership, invitation })
    }
}

/// The token of the request. The `authenticate_token` middleware of each API route puts it there.
fn api_token(parts: &Parts) -> laravel::Result<ApiToken> {
    parts
        .extensions
        .get::<ApiToken>()
        .cloned()
        .or_abort(StatusCode::UNAUTHORIZED)
}

#[derive(Deserialize)]
struct ProjectParam {
    project: String,
}

/// The project of an `/api/v1/projects/{project}` route that the token user can see. Else 404.
/// `{project}` is the id, the slug, or `organization-slug/project-slug` with the slash sent as
/// `%2F` (`project_access::find_in_path`). A slug of two organizations of the user answers 409.
#[derive(Debug, Clone)]
pub struct ApiProject {
    pub token: ApiToken,
    pub member: ProjectMember,
}

impl<S: Send + Sync> FromRequestParts<S> for ApiProject {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let Params(ProjectParam { project }) = Params::<ProjectParam>::from_request_parts(parts, state).await?;
        let token = api_token(parts)?;
        let (project, role) = project_access::find_in_path(&token.user, &project).await?;

        Ok(Self {
            token,
            member: ProjectMember { project, role },
        })
    }
}

/// An [`ApiProject`] that the token user can manage. A lower role gets 403
/// `This action is unauthorized.` (`api::forbidden`).
#[derive(Debug, Clone)]
pub struct ApiProjectManager(pub ApiProject);

impl<S: Send + Sync> FromRequestParts<S> for ApiProjectManager {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let project = ApiProject::from_request_parts(parts, state).await?;

        if project.member.role < project_access::MANAGE {
            return Err(api::forbidden());
        }

        Ok(Self(project))
    }
}

/// The alert rule of an `/api/v1/projects/{project}/alert-rules/{rule}` route, for a token user who
/// can manage the project. A rule of another project answers 404.
#[derive(Debug, Clone)]
pub struct ApiAlertRule {
    pub project: Project,
    pub rule: AlertRule,
}

#[derive(Deserialize)]
struct RuleParam {
    rule: String,
}

impl<S: Send + Sync> FromRequestParts<S> for ApiAlertRule {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let ApiProjectManager(managed) = ApiProjectManager::from_request_parts(parts, state).await?;
        let project = managed.member.project;
        let Params(RuleParam { rule }) = Params::<RuleParam>::from_request_parts(parts, state).await?;
        let id = rule.parse().ok().or_abort(StatusCode::NOT_FOUND)?;
        let rule = queries::alert_rules::find(project.id, id)
            .await?
            .or_abort(StatusCode::NOT_FOUND)?;

        Ok(Self { project, rule })
    }
}

#[derive(Deserialize)]
struct ApiIssueParam {
    issue: String,
}

/// The issue of an `/api/v1/issues/{issue}` route, when the token user can see its project. A
/// missing issue, an issue of another organization and an issue of a deleted project answer 404.
/// `{issue}` is the id or the short id, for example `MOTH-123` (`short_ids::id_or_short_id`). A
/// short id with another prefix answers 404.
#[derive(Debug, Clone)]
pub struct ApiIssue {
    pub token: ApiToken,
    pub issue: Issue,
    pub member: ProjectMember,
}

impl<S: Send + Sync> FromRequestParts<S> for ApiIssue {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let Params(ApiIssueParam { issue }) = Params::<ApiIssueParam>::from_request_parts(parts, state).await?;
        let issue = short_ids::id_or_short_id(&issue).or_abort(StatusCode::NOT_FOUND)?;
        let token = api_token(parts)?;
        let (issue, project, role) = project_access::find_issue(&token.user, issue)
            .await?
            .or_abort(StatusCode::NOT_FOUND)?;

        Ok(Self {
            token,
            issue,
            member: ProjectMember { project, role },
        })
    }
}

/// The current organization of the token user, with the role `admin` or `owner`. No organization
/// answers 404, and a lower role answers 403 `This action is unauthorized.`
#[derive(Debug, Clone)]
pub struct ApiOrganizationManager {
    pub token: ApiToken,
    pub membership: Membership,
}

impl<S: Send + Sync> FromRequestParts<S> for ApiOrganizationManager {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> laravel::Result<Self> {
        let token = api_token(parts)?;
        let membership = current_organization::for_user_or_fail(&token.user).await?;

        if !membership.has_role(project_access::MANAGE) {
            return Err(api::forbidden());
        }

        Ok(Self { token, membership })
    }
}
