use laravel::model::{HasMany, model};
use laravel::time::Timestamp;

use crate::models::{Project, Role};

#[model]
pub struct Organization {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,

    #[has_many]
    pub projects: HasMany<Project>,
}

/// The membership of a user in an organization, with the role.
#[model(table = "organization_user")]
pub struct OrganizationUser {
    pub id: i64,
    pub organization_id: i64,
    pub user_id: i64,
    #[default]
    pub role: Role,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
