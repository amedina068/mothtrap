//! The reads of the teams of an organization.

use std::collections::{HashMap, HashSet};

use laravel::db;
use serde::Serialize;

use crate::models::{OrganizationId, Project, ProjectId, ProjectTeam, Team, UserId};

/// A team on the members page.
#[derive(Debug, Serialize)]
pub struct TeamRow {
    pub id: i64,
    pub name: String,
    pub member_ids: Vec<UserId>,
    /// The names of the restricted projects that the team opens.
    pub projects: Vec<String>,
}

/// A team as a choice in the settings of a project.
#[derive(Debug, Serialize)]
pub struct TeamChoice {
    pub id: i64,
    pub name: String,
    pub members: usize,
    pub selected: bool,
}

#[derive(db::FromRow)]
struct TeamMember {
    team_id: i64,
    user_id: UserId,
}

#[derive(db::FromRow)]
struct TeamProject {
    team_id: i64,
    name: String,
}

/// The teams of the organization with their members and projects, in name order.
pub async fn of_organization(organization_id: OrganizationId) -> laravel::Result<Vec<TeamRow>> {
    let teams = in_name_order(organization_id).await?;
    let mut members = member_ids(organization_id).await?;
    let mut projects: HashMap<i64, Vec<String>> = HashMap::new();
    let rows = db::query!(
        "SELECT l.team_id, p.name FROM project_team l JOIN projects p ON p.id = l.project_id \
         WHERE p.organization_id = {organization_id} AND p.deleted_at IS NULL ORDER BY p.name, p.id"
    )
    .select_as::<TeamProject>()
    .await?;

    for row in rows {
        projects.entry(row.team_id).or_default().push(row.name);
    }

    Ok(teams
        .into_iter()
        .map(|team| TeamRow {
            member_ids: members.remove(&team.id).unwrap_or_default(),
            projects: projects.remove(&team.id).unwrap_or_default(),
            id: team.id,
            name: team.name,
        })
        .collect())
}

/// The teams for the settings of the project, in name order. A person who cannot manage the project
/// gets only the teams that can open it.
pub async fn for_project(project: &Project, can_manage: bool) -> laravel::Result<Vec<TeamChoice>> {
    let selected = selected_ids(project.id).await?;
    let members = member_ids(project.organization_id).await?;

    Ok(in_name_order(project.organization_id)
        .await?
        .into_iter()
        .map(|team| TeamChoice {
            members: members.get(&team.id).map_or(0, Vec::len),
            selected: selected.contains(&team.id),
            id: team.id,
            name: team.name,
        })
        .filter(|team| can_manage || team.selected)
        .collect())
}

pub async fn find_in_organization(organization_id: OrganizationId, team_id: i64) -> laravel::Result<Option<Team>> {
    Team::query()
        .filter(Team::organization_id.eq(organization_id) & Team::id.eq(team_id))
        .first()
        .await
}

async fn in_name_order(organization_id: OrganizationId) -> laravel::Result<Vec<Team>> {
    Team::query()
        .filter(Team::organization_id.eq(organization_id))
        .order_by(Team::name.asc())
        .order_by(Team::id.asc())
        .get()
        .await
}

async fn selected_ids(project_id: ProjectId) -> laravel::Result<HashSet<i64>> {
    Ok(ProjectTeam::query()
        .filter(ProjectTeam::project_id.eq(project_id))
        .pluck(ProjectTeam::team_id)
        .await?
        .into_iter()
        .collect())
}

/// The members of each team of the organization. A team with no member is not in the map.
async fn member_ids(organization_id: OrganizationId) -> laravel::Result<HashMap<i64, Vec<UserId>>> {
    let rows = db::query!(
        "SELECT l.team_id, l.user_id FROM team_user l JOIN teams t ON t.id = l.team_id \
         WHERE t.organization_id = {organization_id} ORDER BY l.user_id"
    )
    .select_as::<TeamMember>()
    .await?;
    let mut members: HashMap<i64, Vec<UserId>> = HashMap::new();

    for row in rows {
        members.entry(row.team_id).or_default().push(row.user_id);
    }

    Ok(members)
}
