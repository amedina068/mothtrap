//! Changes the role of a member and removes a member. Both keep the last owner of the
//! organization: see `last_owner`. The caller checks who can make the change.

use laravel::db;

use crate::actions::last_owner;
use crate::models::{OrganizationId, OrganizationUser, Role, UserId};
use crate::support::transaction;

/// Gives `member_id` the role `role`. A change to owner needs no guard, because it adds an owner.
pub async fn change_role(organization_id: OrganizationId, member_id: UserId, role: Role) -> laravel::Result<()> {
    transaction::write(async move |_| {
        if role != Role::Owner {
            last_owner::guard_member_change(organization_id, member_id).await?;
        }

        OrganizationUser::query()
            .filter(OrganizationUser::organization_id.eq(organization_id) & OrganizationUser::user_id.eq(member_id))
            .update()
            .role(role)
            .await?;

        Ok(())
    })
    .await
}

/// Removes `member_id` from the organization. The member keeps no assigned issues in the projects
/// of this organization.
pub async fn remove(organization_id: OrganizationId, member_id: UserId) -> laravel::Result<()> {
    transaction::write(async move |_| {
        last_owner::guard_member_change(organization_id, member_id).await?;

        OrganizationUser::query()
            .filter(OrganizationUser::organization_id.eq(organization_id) & OrganizationUser::user_id.eq(member_id))
            .delete()
            .await?;

        db::query!(
            "UPDATE issues SET assigned_user_id = NULL WHERE assigned_user_id = {member_id} \
             AND project_id IN (SELECT id FROM projects WHERE organization_id = {organization_id})"
        )
        .update()
        .await?;

        Ok(())
    })
    .await
}
