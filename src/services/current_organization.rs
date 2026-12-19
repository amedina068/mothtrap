//! The organization that the dashboard shows for a user. In practice each user has one
//! organization, so it is the first organization that the user joined.

use std::collections::HashMap;

use laravel::prelude::*;

use crate::models::{Organization, OrganizationUser, Role, User};

/// An organization and the role of the user in it.
#[derive(Debug, Clone)]
pub struct Membership {
    pub organization: Organization,
    pub role: Role,
}

impl Membership {
    /// Whether the role of the user is `minimum` or higher.
    pub fn has_role(&self, minimum: Role) -> bool {
        self.role >= minimum
    }
}

pub async fn for_user(user: &User) -> laravel::Result<Option<Membership>> {
    let Some(membership) = OrganizationUser::query()
        .filter(OrganizationUser::user_id.eq(user.id))
        .order_by(OrganizationUser::id.asc())
        .first()
        .await?
    else {
        return Ok(None);
    };

    let organization = Organization::find(membership.organization_id).await?;

    Ok(organization.map(|organization| Membership {
        organization,
        role: membership.role,
    }))
}

/// Like `for_user`, but answers 404 when the user has no organization.
pub async fn for_user_or_fail(user: &User) -> laravel::Result<Membership> {
    for_user(user).await?.or_abort(404)
}

/// Each organization of the user with the role, in the order that the user joined them. The first
/// one is the organization of `for_user`.
pub async fn memberships(user: &User) -> laravel::Result<Vec<Membership>> {
    let rows = OrganizationUser::query()
        .filter(OrganizationUser::user_id.eq(user.id))
        .order_by(OrganizationUser::id.asc())
        .get()
        .await?;

    if rows.is_empty() {
        return Ok(Vec::new());
    }

    let ids: Vec<_> = rows.iter().map(|row| row.organization_id).collect();
    let mut organizations: HashMap<_, _> = Organization::query()
        .filter(Organization::id.is_in(ids))
        .get()
        .await?
        .into_iter()
        .map(|organization| (organization.id, organization))
        .collect();

    Ok(rows
        .into_iter()
        .filter_map(|row| {
            organizations
                .remove(&row.organization_id)
                .map(|organization| Membership {
                    organization,
                    role: row.role,
                })
        })
        .collect())
}
