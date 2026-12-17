//! The notice of a project that still sends Sentry or Rollbar payloads. The shared prop
//! `legacy_notice` shows it on each project page (`services::legacy_notice`).

use laravel::prelude::*;

use crate::models::User;
use crate::services::legacy_notice;
use crate::services::project_access::ProjectMember;

/// `DELETE /projects/{project}/legacy-notice`: hides the notice of the project for the user for
/// 7 days. Each member can hide it.
pub async fn destroy(member: ProjectMember, Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    legacy_notice::hide(user.id, member.project.id).await?;

    Ok(Redirect::back())
}
