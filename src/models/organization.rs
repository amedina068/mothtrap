use laravel::model::{HasMany, model};
use laravel::time::Timestamp;

use crate::models::{OrganizationId, Project, Role, UserId};

#[model]
pub struct Organization {
    pub id: OrganizationId,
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
    pub organization_id: OrganizationId,
    pub user_id: UserId,
    #[default]
    pub role: Role,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl OrganizationUser {
    /// The role of the user in the organization, or `None` when the user is not a member.
    pub async fn role_of(organization_id: OrganizationId, user_id: UserId) -> laravel::Result<Option<Role>> {
        Self::query()
            .filter(Self::organization_id.eq(organization_id) & Self::user_id.eq(user_id))
            .value(Self::role)
            .await
    }
}
