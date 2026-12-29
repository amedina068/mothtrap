use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{OrganizationId, ProjectId, UserId};

/// A group of members of an organization. A restricted project opens for its teams.
#[model]
pub struct Team {
    pub id: i64,
    pub organization_id: OrganizationId,
    pub name: String,
    pub slug: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

#[model(table = "team_user")]
pub struct TeamUser {
    pub id: i64,
    pub team_id: i64,
    pub user_id: UserId,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

/// A team that can open a restricted project.
#[model(table = "project_team")]
pub struct ProjectTeam {
    pub id: i64,
    pub project_id: ProjectId,
    pub team_id: i64,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
