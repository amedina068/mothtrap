//! Invites a person by email to an organization, and accepts an invitation.
//!
//! A new invitation replaces the pending invitation of the same email. The table keeps only the
//! SHA-256 of the token, so the caller gets the link one time. The caller checks who can invite.

use std::fmt;

use laravel::db::{self, col};
use laravel::hash::{self, Password, PasswordHash};
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::{last_owner, teams};
use crate::models::{OrganizationId, OrganizationInvitation, OrganizationUser, Role, User, UserId};
use crate::services::app_url;
use crate::support::transaction;

pub const ALREADY_MEMBER: &str = "This person is already a member.";

pub const NOT_VALID: &str = "This invitation is not valid. Ask an admin for a new link.";

/// A new invitation and its link. The link shows one time. The link holds the token, so the
/// debug output hides it.
#[derive(Clone)]
pub struct NewInvitation {
    pub invitation: OrganizationInvitation,
    pub url: String,
    /// True when the invitation replaced a pending invitation of the same email.
    pub renewed: bool,
}

impl fmt::Debug for NewInvitation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewInvitation")
            .field("invitation", &self.invitation)
            .field("url", &"[redacted]")
            .field("renewed", &self.renewed)
            .finish()
    }
}

/// The person who accepts an invitation.
#[derive(Debug, Clone)]
pub enum Joiner {
    /// A logged-in user with the invited email.
    Existing(Box<User>),
    /// A guest with no account. The action makes a user with a verified email.
    New { name: String, password: Password },
}

/// Makes an invitation. Fails on `email` when the person is already a member.
pub async fn invite(
    organization_id: OrganizationId,
    email: &str,
    role: Role,
    inviter_id: Option<UserId>,
) -> laravel::Result<NewInvitation> {
    let email = email.trim().to_lowercase();

    if is_member(organization_id, &email).await? {
        invalid!(email => ALREADY_MEMBER);
    }

    let token = OrganizationInvitation::new_token();
    let token_hash = OrganizationInvitation::hash_token(&token);

    // The organization lock makes two invitations of one email run one after the other on
    // Postgres, so the second one replaces the first and only one stays pending.
    let (invitation, renewed) = transaction::write(async move |_| {
        last_owner::lock_organizations(&[organization_id]).await?;
        let renewed = OrganizationInvitation::query()
            .filter(
                OrganizationInvitation::organization_id.eq(organization_id)
                    & OrganizationInvitation::email.eq(&email)
                    & OrganizationInvitation::accepted_at.is_null(),
            )
            .delete()
            .await?
            > 0;

        let invitation = create!(OrganizationInvitation {
            organization_id,
            email: &email,
            role,
            token_hash,
            invited_by_user_id: inviter_id,
            expires_at: laravel::now().plus(OrganizationInvitation::LIFETIME_DAYS.days()),
        })
        .await?;

        Ok((invitation, renewed))
    })
    .await?;

    Ok(NewInvitation {
        // The link goes in a message, so it uses APP_URL and never the host of the request.
        url: app_url::invitation(&token),
        invitation,
        renewed,
    })
}

/// Accepts an invitation. The row lock makes a second request with the same link wait, and then
/// it sees the link as used and fails on `token`. The password of a new user is hashed before the
/// transaction, so the transaction does not hold its locks during bcrypt.
pub async fn accept(invitation_id: i64, joiner: Joiner) -> laravel::Result<User> {
    let joiner = match joiner {
        Joiner::Existing(user) => HashedJoiner::Existing(user),
        Joiner::New { name, password } => HashedJoiner::New {
            name,
            password: hash::make(&password).await?,
        },
    };

    transaction::write(async move |_| match accept_locked(invitation_id, joiner).await? {
        Some(user) => Ok(user),
        None => invalid!(token => NOT_VALID),
    })
    .await
}

/// The part of `accept` that runs in the transaction of the caller. `None` when the invitation is
/// not pending.
pub(crate) async fn accept_locked(invitation_id: i64, joiner: HashedJoiner) -> laravel::Result<Option<User>> {
    let locked = OrganizationInvitation::query()
        .filter(OrganizationInvitation::id.eq(invitation_id))
        .lock_for_update()
        .first()
        .await?;
    let Some(invitation) = locked.filter(OrganizationInvitation::is_pending) else {
        return Ok(None);
    };

    let user = match joiner {
        HashedJoiner::Existing(user) => *user,
        HashedJoiner::New { name, password } => {
            create!(User {
                name: name.trim(),
                email: &invitation.email,
                password: &password,
                email_verified_at: laravel::now(),
            })
            .await?
        }
    };

    join(invitation.organization_id, user.id, invitation.role).await?;

    OrganizationInvitation::query()
        .filter(OrganizationInvitation::id.eq(invitation.id))
        .update()
        .accepted_at(laravel::now())
        .await?;

    Ok(Some(user))
}

/// A `Joiner` with the password already hashed.
#[derive(Debug, Clone)]
pub(crate) enum HashedJoiner {
    Existing(Box<User>),
    New { name: String, password: PasswordHash },
}

/// Whether a user with this email (in any case) is a member of the organization.
pub async fn is_member(organization_id: OrganizationId, email: &str) -> laravel::Result<bool> {
    db::table("organization_user")
        .join("users", col("users.id").eq(col("organization_user.user_id")))
        .filter(col("organization_user.organization_id").eq(organization_id))
        .filter(db::raw!("lower(users.email) = {email}"))
        .exists()
        .await
}

/// Adds the user with the role, or gives a member the role of the invitation. An admin who becomes a
/// member loses the restricted projects of the other teams.
async fn join(organization_id: OrganizationId, user_id: UserId, role: Role) -> laravel::Result<()> {
    let membership = OrganizationUser::query()
        .filter(OrganizationUser::organization_id.eq(organization_id) & OrganizationUser::user_id.eq(user_id));

    if membership.exists().await? {
        membership.update().role(role).await?;
        teams::unassign_lost_access(organization_id).await?;
    } else {
        create!(OrganizationUser {
            organization_id,
            user_id,
            role,
        })
        .await?;
    }

    Ok(())
}

/// Revokes an invitation: the link stops working at once.
pub async fn revoke(invitation: OrganizationInvitation) -> laravel::Result<()> {
    invitation.delete().await?;

    Ok(())
}

/// Revokes the open invitations that `inviter_id` made in the organizations. With `keep_up_to`, the
/// invitations for that role and the lower roles stay. Call it in the transaction that takes the right
/// to invite from the person, after the lock of the organizations.
pub(crate) async fn revoke_open_of(
    organization_ids: &[OrganizationId],
    inviter_id: UserId,
    keep_up_to: Option<Role>,
) -> laravel::Result<()> {
    let ended: Vec<Role> = [Role::Member, Role::Admin, Role::Owner]
        .into_iter()
        .filter(|role| keep_up_to.is_none_or(|kept| *role > kept))
        .collect();

    OrganizationInvitation::query()
        .filter(
            OrganizationInvitation::organization_id.is_in(organization_ids.to_vec())
                & OrganizationInvitation::invited_by_user_id.eq(inviter_id)
                & OrganizationInvitation::accepted_at.is_null()
                & OrganizationInvitation::role.is_in(ended),
        )
        .delete()
        .await?;

    Ok(())
}
