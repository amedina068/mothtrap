//! The members of the organization and the open invitations. Public sign-up is off, so an admin
//! invites a person with a link. Mothtrap sends no email: the admin copies the link and sends it.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::actions::members;
use crate::http::access::OrganizationManager;
use crate::http::handlers::home;
use crate::http::toast_success as toast;
use crate::models::{OrganizationUser, Role, User, UserId};
use crate::queries::{members as rows, teams};
use crate::services::current_organization::Membership;

/// The roles that the members page offers, highest first.
pub const ROLES: [Role; 3] = [Role::Owner, Role::Admin, Role::Member];

#[laravel::input]
#[validate(authenticated)]
pub struct RoleChange {
    #[validate(required)]
    pub role: Role,
}

#[laravel::input]
#[validate(authenticated)]
pub struct OrganizationName {
    #[validate(required, max_length(255), regex(r"[^\p{C}\s]").message("Enter a name."))]
    pub name: String,
}

/// `PATCH /organization`: only an owner changes the name. The slug stays, because the paths of the
/// API have it.
pub async fn rename_organization(membership: Membership, request: Request) -> laravel::Result<Redirect> {
    if !membership.has_role(Role::Owner) {
        return Err(laravel::abort(StatusCode::FORBIDDEN));
    }

    let form: OrganizationName = request.validate().await?;
    let mut organization = membership.organization;
    members::rename_organization(&mut organization, &form.name).await?;
    toast(format!("The organization is now {}.", organization.name))?;

    Ok(Redirect::back())
}

/// `GET /members`. Only an owner or an admin sees the emails, the open invitations and the teams.
pub async fn index(membership: Membership) -> laravel::Result<Page> {
    let organization_id = membership.organization.id;
    let manage = membership.has_role(Role::Admin);

    let members = rows::members(organization_id, manage).await?;
    let (invitations, teams) = if manage {
        (
            rows::open_invitations(organization_id).await?,
            teams::of_organization(organization_id).await?,
        )
    } else {
        (Vec::new(), Vec::new())
    };

    Ok(inertia::render(
        "members/Index",
        props! {
            members,
            invitations,
            teams,
            roles => ROLES,
            can => json!({ "manage": manage, "manageOwners": membership.has_role(Role::Owner) }),
        },
    ))
}

/// `PATCH /members/{member}`. Only an owner gives or takes the owner role.
pub async fn update(
    Params(member_id): Params<UserId>,
    membership: OrganizationManager,
    request: Request,
) -> laravel::Result<Redirect> {
    let change: RoleChange = request.validate().await?;
    let (member, current) = member_of(&membership, member_id).await?;

    if (current == Role::Owner || change.role == Role::Owner) && !membership.has_role(Role::Owner) {
        return Err(laravel::abort(StatusCode::FORBIDDEN));
    }

    members::change_role(membership.organization.id, member.id, change.role).await?;
    toast(format!("{} is now {}.", member.name, change.role.as_str()))?;

    Ok(Redirect::back())
}

/// `DELETE /members/{member}`. A user who removes their own membership goes to the home page.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(member_id): Params<UserId>,
    membership: OrganizationManager,
) -> laravel::Result<Redirect> {
    let (member, current) = member_of(&membership, member_id).await?;

    if current == Role::Owner && !membership.has_role(Role::Owner) {
        return Err(laravel::abort(StatusCode::FORBIDDEN));
    }

    members::remove(membership.organization.id, member.id).await?;
    toast(format!("{} was removed.", member.name))?;

    Ok(if member.id == user.id {
        redirect!(home::show)
    } else {
        Redirect::back()
    })
}

/// The member and the role. 404 when the user is not a member of the organization.
async fn member_of(membership: &Membership, member_id: UserId) -> laravel::Result<(User, Role)> {
    let member = User::find(member_id).await?.or_abort(StatusCode::NOT_FOUND)?;
    let role = OrganizationUser::role_of(membership.organization.id, member.id)
        .await?
        .or_abort(StatusCode::NOT_FOUND)?;

    Ok((member, role))
}
