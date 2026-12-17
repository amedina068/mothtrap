//! The invitations of the members page. The link shows one time, in the `invitation` flash, and
//! never in the page props.

use laravel::inertia;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::invitations;
use crate::http::access::{ManagedInvitation, OrganizationManager};
use crate::http::toast_success as toast;
use crate::models::{Role, User};
use crate::support::utc;

#[laravel::input]
#[validate(authenticated)]
pub struct NewInvitation {
    #[validate(required, email, max_length(255))]
    pub email: String,
    #[validate(required)]
    pub role: Role,
}

/// `POST /members/invitations`. An invitation with the owner role needs an owner. A new
/// invitation for the same email replaces the open one.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    membership: OrganizationManager,
    request: Request,
) -> laravel::Result<Redirect> {
    let input: NewInvitation = request.validate().await?;

    if input.role == Role::Owner && !membership.has_role(Role::Owner) {
        return Err(laravel::abort(StatusCode::FORBIDDEN));
    }

    let created = invitations::invite(membership.organization.id, &input.email, input.role, Some(user.id)).await?;

    inertia::flash(
        "invitation",
        json!({
            "email": created.invitation.email,
            "url": created.url,
            "expires_at": utc::iso(created.invitation.expires_at),
        }),
    )?;

    Ok(Redirect::back())
}

/// `DELETE /members/invitations/{invitation}`. An invitation of another organization answers 404.
pub async fn destroy(ManagedInvitation { invitation, .. }: ManagedInvitation) -> laravel::Result<Redirect> {
    invitations::revoke(invitation).await?;
    toast("Invitation revoked. The link does not work now.".to_owned())?;

    Ok(Redirect::back())
}
