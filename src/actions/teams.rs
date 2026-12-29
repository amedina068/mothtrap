//! Makes, changes and deletes the teams of an organization, and selects the teams of a project. The
//! caller checks who can make the change.
//!
//! A change here can take a project away from a member. Then the member keeps no assigned issue in
//! that project (`unassign_lost_access`), as after a removal from the organization.

use std::collections::{BTreeMap, BTreeSet};

use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::last_owner;
use crate::models::{
    Organization, OrganizationId, OrganizationUser, Project, ProjectId, ProjectTeam, Team, TeamUser, UserId,
};
use crate::services::project_access;
use crate::support::{names, transaction};

pub const NAME_TAKEN: &str = "Another team has this name.";

pub const NOT_MEMBERS: &str = "A person on the list is not a member of the organization now. Reload the page.";

pub const NO_TEAM: &str = "A team on the list does not exist now. Reload the page.";

/// Creates a team with its members.
pub async fn create(organization: &Organization, name: &str, member_ids: &[UserId]) -> laravel::Result<Team> {
    let organization_id = organization.id;
    let name = names::clean(name);
    let member_ids = distinct(member_ids);

    transaction::write(async move |_| {
        // The lock makes two changes of the teams of one organization run one after the other.
        last_owner::lock_organizations(&[organization_id]).await?;
        let slug = free_slug(organization_id, &name, None).await?;
        let team = create!(Team {
            organization_id,
            name: &name,
            slug,
        })
        .await?;
        set_members(&team, &member_ids).await?;

        Ok(team)
    })
    .await
}

/// Changes the name and the members of the team.
pub async fn change(team: &Team, name: &str, member_ids: &[UserId]) -> laravel::Result<()> {
    let name = names::clean(name);
    let member_ids = distinct(member_ids);

    transaction::write(async move |_| {
        last_owner::lock_organizations(&[team.organization_id]).await?;
        let slug = free_slug(team.organization_id, &name, Some(team.id)).await?;
        let mut team = team.clone();
        update!(team { name: &name, slug }).await?;
        set_members(&team, &member_ids).await?;

        unassign_lost_access(team.organization_id).await
    })
    .await
}

/// Deletes the team. A project of this team only stays restricted: the owners and the admins can
/// open it, and no other member.
pub async fn delete(team: &Team) -> laravel::Result<()> {
    let (organization_id, team_id) = (team.organization_id, team.id);

    transaction::write(async move |_| {
        last_owner::lock_organizations(&[organization_id]).await?;
        Team::query().filter(Team::id.eq(team_id)).delete().await?;

        unassign_lost_access(organization_id).await
    })
    .await
}

/// Selects who can open the project: each member, or only the teams of `team_ids`. The teams of a
/// project that is not restricted do nothing, so the project keeps none.
pub async fn set_project_access(project: &Project, is_restricted: bool, team_ids: &[i64]) -> laravel::Result<()> {
    let (organization_id, project_id) = (project.organization_id, project.id);
    let team_ids = if is_restricted { distinct(team_ids) } else { Vec::new() };

    transaction::write(async move |_| {
        last_owner::lock_organizations(&[organization_id]).await?;

        let known = Team::query()
            .filter(Team::organization_id.eq(organization_id) & Team::id.is_in(team_ids.clone()))
            .count()
            .await?;

        if known != team_ids.len() as u64 {
            invalid!(team_ids => NO_TEAM);
        }

        Project::query()
            .filter(Project::id.eq(project_id))
            .update()
            .is_restricted(is_restricted)
            .await?;
        ProjectTeam::query()
            .filter(ProjectTeam::project_id.eq(project_id))
            .delete()
            .await?;

        for team_id in &team_ids {
            create!(ProjectTeam {
                project_id,
                team_id: *team_id,
            })
            .await?;
        }

        unassign_lost_access(organization_id).await
    })
    .await
}

/// Removes the member from each team of the organization. A person who comes back with a new
/// invitation gets no team again.
pub(crate) async fn leave_all(organization_id: OrganizationId, member_id: UserId) -> laravel::Result<()> {
    let team_ids = Team::query()
        .filter(Team::organization_id.eq(organization_id))
        .pluck(Team::id)
        .await?;

    TeamUser::query()
        .filter(TeamUser::user_id.eq(member_id) & TeamUser::team_id.is_in(team_ids))
        .delete()
        .await?;

    Ok(())
}

/// Removes the assignee from each issue of a project that the assignee cannot open now. Call it
/// after the change, in the same transaction.
///
/// It locks the membership rows first. An assignment that runs now has such a lock
/// (`change_state::resolve_assignee`), so this function waits for its commit and then removes it. An
/// assignment that starts later waits for this transaction and then reads the new access.
pub(crate) async fn unassign_lost_access(organization_id: OrganizationId) -> laravel::Result<()> {
    OrganizationUser::query()
        .filter(OrganizationUser::organization_id.eq(organization_id))
        .order_by(OrganizationUser::id.asc())
        .lock_for_update()
        .pluck(OrganizationUser::id)
        .await?;

    let mut closed: BTreeMap<UserId, Vec<ProjectId>> = BTreeMap::new();

    for (user_id, project_id) in project_access::closed_projects(organization_id).await? {
        closed.entry(user_id).or_default().push(project_id);
    }

    // One query for each member uses the index of the assignee.
    for (user_id, project_ids) in closed {
        db::table("issues")
            .filter(db::col("assigned_user_id").eq(user_id) & db::col("project_id").is_in(project_ids))
            .update(db::values! { assigned_user_id: None::<UserId> })
            .await?;
    }

    Ok(())
}

async fn set_members(team: &Team, member_ids: &[UserId]) -> laravel::Result<()> {
    let known = OrganizationUser::query()
        .filter(
            OrganizationUser::organization_id.eq(team.organization_id)
                & OrganizationUser::user_id.is_in(member_ids.to_vec()),
        )
        .count()
        .await?;

    if known != member_ids.len() as u64 {
        invalid!(member_ids => NOT_MEMBERS);
    }

    TeamUser::query().filter(TeamUser::team_id.eq(team.id)).delete().await?;

    for user_id in member_ids {
        create!(TeamUser {
            team_id: team.id,
            user_id: *user_id,
        })
        .await?;
    }

    Ok(())
}

/// The slug of the name. Two names with the same slug look the same to a person, so the second one
/// is an error on `name`. A name with no letter for a slug uses the name.
async fn free_slug(organization_id: OrganizationId, name: &str, team_id: Option<i64>) -> laravel::Result<String> {
    let slug = Some(name.ascii().slug())
        .filter(|slug| !slug.is_empty())
        .unwrap_or_else(|| name.to_lowercase());
    let mut taken = Team::query().filter(Team::organization_id.eq(organization_id) & Team::slug.eq(&slug));

    if let Some(team_id) = team_id {
        taken = taken.filter(Team::id.ne(team_id));
    }

    if taken.exists().await? {
        invalid!(name => NAME_TAKEN);
    }

    Ok(slug)
}

fn distinct<T: Copy + Ord>(ids: &[T]) -> Vec<T> {
    ids.iter().copied().collect::<BTreeSet<T>>().into_iter().collect()
}
