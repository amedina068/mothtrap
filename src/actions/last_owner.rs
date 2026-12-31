//! The rule that an organization always keeps one owner, and that the instance always keeps one
//! instance owner.
//!
//! The members page uses `guard_member_change` before it removes a member or changes a role to a
//! role that is not owner. The account delete uses `delete_account`.
//!
//! The check and the change run in one transaction. The transaction locks the organization rows
//! first, in the order of their id. On Postgres, two requests that change the owners of one
//! organization thus run one after the other, and the second request reads the result of the
//! first. SQLite has no row locks, but it lets only one transaction write at a time.

use laravel::validation::invalid;

use crate::actions::{invitations, sso_login};
use crate::config::sso::Sso;
use crate::models::{Organization, OrganizationId, OrganizationUser, Role, User, UserId};
use crate::services::sso;
use crate::support::transaction;

pub const LAST_OWNER: &str = "The organization must keep at least one owner.";

pub const ONLY_INSTANCE_OWNER: &str =
    "You are the only owner of this Mothtrap instance. Make another user an instance owner first.";

pub const NOT_A_MEMBER: &str = "You are not a member of the organization, so you cannot delete this account.";

pub const NO_ORGANIZATION: &str = "You are not a member of the organization, so you cannot delete this account. The account has no access to any project.";

/// Locks the organization row, then fails on `role` when `member_id` is the last owner of the
/// organization. Call it inside the transaction that makes the change.
pub async fn guard_member_change(organization_id: OrganizationId, member_id: UserId) -> laravel::Result<()> {
    lock_organizations(&[organization_id]).await?;

    let role = OrganizationUser::role_of(organization_id, member_id).await?;

    if role == Some(Role::Owner) && !has_another_owner(organization_id, member_id).await? {
        invalid!(role => LAST_OWNER);
    }

    Ok(())
}

/// Deletes the account of `user` if each organization of the user and the instance keep an owner.
/// Else it fails on `password` and deletes nothing.
pub async fn delete_account(user: &User) -> laravel::Result<()> {
    let user_id = user.id;

    transaction::write(async move |_| {
        let organization_ids = OrganizationUser::query()
            .filter(OrganizationUser::user_id.eq(user_id))
            .pluck(OrganizationUser::organization_id)
            .await?;
        lock_organizations(&organization_ids).await?;

        let instance_owners = User::query()
            .filter(User::is_owner.eq(true))
            .order_by(User::id.asc())
            .lock_for_update()
            .pluck(User::id)
            .await?;

        let message = match (organization_message(user_id).await?, way_back(user_id).await?) {
            (Some(message), _) => Some(message),
            (None, Some(message)) => Some(message.to_owned()),
            (None, None) if instance_owners == [user_id] => Some(ONLY_INSTANCE_OWNER.to_owned()),
            (None, None) => None,
        };

        if let Some(message) = message {
            invalid!(password => message);
        }

        // The delete of the user clears `invited_by_user_id`, so the open invitations end first.
        invitations::revoke_open_of(&organization_ids, user_id, None).await?;
        User::query().filter(User::id.eq(user_id)).delete().await?;

        Ok(())
    })
    .await
}

/// The error when the delete of the account gives the user more than the user has now. An admin
/// removed the person from the organization. With single sign-on, the next login makes a new member
/// when no account exists, so the person must keep the account with no access.
async fn way_back(user_id: UserId) -> laravel::Result<Option<&'static str>> {
    if !sso::is_on() {
        return Ok(None);
    }

    let mine = OrganizationUser::query()
        .filter(OrganizationUser::user_id.eq(user_id))
        .pluck(OrganizationUser::organization_id)
        .await?;

    if mine.is_empty() {
        return Ok(Some(NO_ORGANIZATION));
    }

    // A new member always comes to the first organization.
    let home = sso_login::home_organization().await?.map(|home| home.id);
    let domains = laravel::config().section::<Sso>().domains();

    let comes_back = !domains.is_empty() && home.is_some_and(|home| !mine.contains(&home));

    Ok(comes_back.then_some(NOT_A_MEMBER))
}

/// Whether the organization has an owner other than `user_id`.
pub async fn has_another_owner(organization_id: OrganizationId, user_id: UserId) -> laravel::Result<bool> {
    OrganizationUser::query()
        .filter(
            OrganizationUser::organization_id.eq(organization_id)
                & OrganizationUser::role.eq(Role::Owner)
                & OrganizationUser::user_id.ne(user_id),
        )
        .exists()
        .await
}

/// The error for the first organization (by name) where the user is the only owner, or `None`
/// when each organization keeps another owner.
async fn organization_message(user_id: UserId) -> laravel::Result<Option<String>> {
    let owned = OrganizationUser::query()
        .filter(OrganizationUser::user_id.eq(user_id) & OrganizationUser::role.eq(Role::Owner))
        .pluck(OrganizationUser::organization_id)
        .await?;

    if owned.is_empty() {
        return Ok(None);
    }

    let organizations = Organization::query()
        .filter(Organization::id.is_in(owned))
        .order_by(Organization::name.asc())
        .get()
        .await?;

    for organization in organizations {
        if has_another_owner(organization.id, user_id).await? {
            continue;
        }

        let members = OrganizationUser::query()
            .filter(OrganizationUser::organization_id.eq(organization.id))
            .count()
            .await?;
        let name = organization.name;

        return Ok(Some(if members == 1 {
            format!("You are the only member of {name}. Invite a member and make them an owner first.")
        } else {
            format!("You are the last owner of {name}. Make another member an owner first.")
        }));
    }

    Ok(None)
}

/// Locks the organization rows in the order of their id, so two transactions cannot lock them in
/// a different order. Call it first in a transaction that checks and then changes the rows of an
/// organization. On SQLite it only reads the rows.
pub(crate) async fn lock_organizations(ids: &[OrganizationId]) -> laravel::Result<()> {
    if ids.is_empty() {
        return Ok(());
    }

    Organization::query()
        .filter(Organization::id.is_in(ids.to_vec()))
        .order_by(Organization::id.asc())
        .lock_for_update()
        .pluck(Organization::id)
        .await?;

    Ok(())
}
