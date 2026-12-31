//! Renames the organization, changes the role of a member and removes a member. The last two keep
//! the last owner of the organization: see `last_owner`. The caller checks who can make the change.

use laravel::db;
use laravel::model::update;

use crate::actions::{invitations, last_owner, teams};
use crate::models::{Organization, OrganizationId, OrganizationUser, Role, UserId};
use crate::support::{names, transaction};

/// Changes the name, on one line (`names::clean`). The slug stays.
pub async fn rename_organization(organization: &mut Organization, name: &str) -> laravel::Result<()> {
    update!(organization {
        name: names::clean(name)
    })
    .await
}

/// Gives `member_id` the role `role`. A change to owner needs no guard, because it adds an owner. An
/// admin who becomes a member loses the restricted projects of the other teams. The open invitations
/// that the person cannot make with the new role end. Else the person could take the old role back
/// with an invitation for a second email.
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

        // A member cannot invite, and an admin cannot invite an owner.
        if role < Role::Admin {
            invitations::revoke_open_of(&[organization_id], member_id, None).await?;
        } else {
            invitations::revoke_open_of(&[organization_id], member_id, Some(role)).await?;
        }

        teams::unassign_lost_access(organization_id).await
    })
    .await
}

/// Removes `member_id` from the organization and from its teams. The member keeps no assigned issues
/// in the projects of this organization. Their open invitations end, so the person cannot come back
/// with an invitation for a second email.
pub async fn remove(organization_id: OrganizationId, member_id: UserId) -> laravel::Result<()> {
    transaction::write(async move |_| {
        last_owner::guard_member_change(organization_id, member_id).await?;

        OrganizationUser::query()
            .filter(OrganizationUser::organization_id.eq(organization_id) & OrganizationUser::user_id.eq(member_id))
            .delete()
            .await?;
        teams::leave_all(organization_id, member_id).await?;
        invitations::revoke_open_of(&[organization_id], member_id, None).await?;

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
