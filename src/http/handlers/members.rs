//! The members of the organization and the open invitations. Public sign-up is off, so an admin
//! invites a person with a link. rustybar sends no email: the admin copies the link and sends it.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::actions::members;
use crate::http::handlers::home;
use crate::models::{OrganizationUser, Role, User};
use crate::queries::members as rows;
use crate::services::current_organization::{self, Membership};

/// The roles that the members page offers, highest first.
pub const ROLES: [Role; 3] = [Role::Owner, Role::Admin, Role::Member];

#[laravel::input]
#[validate(authenticated)]
pub struct RoleChange {
    #[validate(required)]
    pub role: Role,
}

/// `GET /members`. Only an owner or an admin sees the emails and the open invitations.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let membership = current_organization::for_user_or_fail(&user).await?;
    let organization_id = membership.organization.id;
    let manage = membership.has_role(Role::Admin);

    let members = rows::members(organization_id, manage).await?;
    let invitations = if manage {
        rows::open_invitations(organization_id).await?
    } else {
        Vec::new()
    };

    Ok(inertia::render(
        "members/Index",
        props! {
            members,
            invitations,
            roles => ROLES,
            can => json!({ "manage": manage, "manageOwners": membership.has_role(Role::Owner) }),
        },
    ))
}

/// `PATCH /members/{member}`. Only an owner gives or takes the owner role.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(member_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let membership = managing_membership(&user).await?;
    let change: RoleChange = request.validate().await?;
    let (member, current) = member_of(&membership, member_id).await?;

    if (current == Role::Owner || change.role == Role::Owner) && !membership.has_role(Role::Owner) {
        return Err(laravel::abort(403));
    }

    members::change_role(membership.organization.id, member.id, change.role).await?;
    toast(format!("{} is now {}.", member.name, change.role.as_str()))?;

    Ok(Redirect::back())
}

/// `DELETE /members/{member}`. A user who removes their own membership goes to the home page.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(member_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let membership = managing_membership(&user).await?;
    let (member, current) = member_of(&membership, member_id).await?;

    if current == Role::Owner && !membership.has_role(Role::Owner) {
        return Err(laravel::abort(403));
    }

    members::remove(membership.organization.id, member.id).await?;
    toast(format!("{} was removed.", member.name))?;

    Ok(if member.id == user.id {
        redirect!(home::show)
    } else {
        Redirect::back()
    })
}

/// The organization of the user. 404 without an organization, 403 for a role below admin.
pub(crate) async fn managing_membership(user: &User) -> laravel::Result<Membership> {
    let membership = current_organization::for_user_or_fail(user).await?;

    if !membership.has_role(Role::Admin) {
        return Err(laravel::abort(403));
    }

    Ok(membership)
}

/// A success toast on the next page.
pub(crate) fn toast(message: String) -> laravel::Result<()> {
    inertia::flash("toast", json!({ "type": "success", "message": message }))
}

/// The member and the role. 404 when the user is not a member of the organization.
async fn member_of(membership: &Membership, member_id: i64) -> laravel::Result<(User, Role)> {
    let member = User::find(member_id).await?.or_abort(404)?;
    let role = OrganizationUser::role_of(membership.organization.id, member.id)
        .await?
        .or_abort(404)?;

    Ok((member, role))
}
