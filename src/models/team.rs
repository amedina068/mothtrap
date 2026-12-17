use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{OrganizationId, UserId};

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
