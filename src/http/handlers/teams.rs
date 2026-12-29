//! The teams of the organization and the teams of a project. Only an owner or an admin changes them.

use laravel::prelude::*;
use serde::Deserialize;

use crate::actions::teams;
use crate::http::access::{OrganizationManager, ProjectManager};
use crate::http::toast_success as toast;
use crate::models::{Team, UserId};
use crate::queries;
use crate::services::current_organization::Membership;

#[laravel::input]
#[validate(authenticated)]
pub struct TeamInput {
    #[validate(required, max_length(100), regex(r"[^\p{C}\s]").message("Enter a name."))]
    pub name: String,
    /// The full list. A person who is not on the list leaves the team.
    #[validate(present, max_items(1000))]
    pub member_ids: Vec<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ProjectAccess {
    #[validate(required)]
    pub is_restricted: bool,
    /// The full list. The server ignores it when the project is not restricted.
    #[validate(present, max_items(1000))]
    pub team_ids: Vec<i64>,
}

/// The `{team}` of the route. The route parses it before the access check, so a value that is not
/// a number answers 404 for each role.
#[derive(Deserialize)]
pub struct TeamParam {
    team: i64,
}

/// `POST /teams`.
pub async fn store(membership: OrganizationManager, Valid(form): Valid<TeamInput>) -> laravel::Result<Redirect> {
    let team = teams::create(&membership.organization, &form.name, &user_ids(&form.member_ids)).await?;
    toast(format!("Team {} created.", team.name))?;

    Ok(Redirect::back())
}

/// `PATCH /teams/{team}`.
pub async fn update(
    Params(TeamParam { team }): Params<TeamParam>,
    membership: OrganizationManager,
    Valid(form): Valid<TeamInput>,
) -> laravel::Result<Redirect> {
    let team = team_of(&membership, team).await?;
    teams::change(&team, &form.name, &user_ids(&form.member_ids)).await?;
    toast("Team saved.")?;

    Ok(Redirect::back())
}

/// `DELETE /teams/{team}`.
pub async fn destroy(
    Params(TeamParam { team }): Params<TeamParam>,
    membership: OrganizationManager,
) -> laravel::Result<Redirect> {
    let team = team_of(&membership, team).await?;
    teams::delete(&team).await?;
    toast(format!("Team {} deleted.", team.name))?;

    Ok(Redirect::back())
}

/// `PATCH /projects/{project}/access`: each member, or only the teams of the list, can open the
/// project.
pub async fn project_access(manager: ProjectManager, Valid(form): Valid<ProjectAccess>) -> laravel::Result<Redirect> {
    teams::set_project_access(&manager.project, form.is_restricted, &form.team_ids).await?;
    toast("Project access saved.")?;

    Ok(Redirect::back())
}

/// The team. 404 when the team is not of the organization.
async fn team_of(membership: &Membership, team_id: i64) -> laravel::Result<Team> {
    queries::teams::find_in_organization(membership.organization.id, team_id)
        .await?
        .or_abort(StatusCode::NOT_FOUND)
}

fn user_ids(ids: &[i64]) -> Vec<UserId> {
    ids.iter().copied().map(UserId::from).collect()
}
