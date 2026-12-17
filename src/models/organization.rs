use std::collections::HashMap;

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

impl OrganizationUser {
    /// The role of the user in the organization, or `None` when the user is not a member.
    pub async fn role_of(organization_id: i64, user_id: i64) -> laravel::Result<Option<Role>> {
        Self::query()
            .filter(Self::organization_id.eq(organization_id) & Self::user_id.eq(user_id))
            .value(Self::role)
            .await
    }

    /// The role of the user in each organization where the user is a member, by organization id.
    pub async fn roles_of_user(user_id: i64) -> laravel::Result<HashMap<i64, Role>> {
        Ok(Self::query()
            .filter(Self::user_id.eq(user_id))
            .get()
            .await?
            .into_iter()
            .map(|membership| (membership.organization_id, membership.role))
            .collect())
    }
}
