//! The invitation link. A new person sets a name and a password. A person with an account logs in,
//! and then joins with one click. The page posts to its own URL, so no page prop holds the token.

use laravel::auth::Auth;
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::actions::invitations::{self, Joiner, NOT_VALID};
use crate::http::handlers::members::toast;
use crate::http::handlers::{projects, session};
use crate::models::{Organization, OrganizationInvitation, User};
use crate::queries::members::utc;

pub const OTHER_EMAIL: &str = "This invitation is for another email address. Log out, then open the link again.";

/// The session key of the page that the login sends the user to. `Authenticate` and
/// `Redirect::intended` of the framework use the same key.
const INTENDED: &str = "url.intended";

#[laravel::input]
#[validate(anyone)]
pub struct NewAccount {
    #[validate(required, max_length(255))]
    pub name: String,
    #[validate(required, password, confirmed)]
    pub password: Password,
}

/// `GET /invitations/{token}`. The `encrypt_history` middleware keeps the page, and the token in
/// its URL, out of the plain browser history.
pub async fn show(auth: Auth<User>, Params(token): Params<String>) -> laravel::Result<Page> {
    let Some(invitation) = pending(&token).await? else {
        return Ok(inertia::render(
            "auth/AcceptInvitation",
            props! { invitation => Value::Null },
        ));
    };

    let organization = Organization::find_or_fail(invitation.organization_id).await?;
    let mode = match auth.user().await? {
        Some(user) if user.email.eq_ignore_ascii_case(&invitation.email) => "join",
        Some(_) => "other",
        None if has_account(&invitation.email).await? => "login",
        None => "new",
    };

    Ok(inertia::render(
        "auth/AcceptInvitation",
        props! {
            invitation => json!({
                "email": invitation.email,
                "role": invitation.role,
                "organization": organization.name,
                "expires_at": utc(invitation.expires_at),
            }),
            mode,
        },
    ))
}

/// `POST /invitations/{token}`. A guest whose email has an account goes to the login page, and
/// comes back to the link after the login.
pub async fn store(auth: Auth<User>, Params(token): Params<String>, request: Request) -> laravel::Result<Redirect> {
    let Some(invitation) = pending(&token).await? else {
        invalid!(token => NOT_VALID);
    };

    let joiner = match auth.user().await? {
        Some(user) if user.email.eq_ignore_ascii_case(&invitation.email) => Joiner::Existing(Box::new(user)),
        Some(_) => invalid!(token => OTHER_EMAIL),
        None if has_account(&invitation.email).await? => {
            request.session()?.put(INTENDED, request.full_url());

            return Ok(redirect!(session::create));
        }
        None => {
            let account: NewAccount = request.validate().await?;

            Joiner::New {
                name: account.name,
                password: account.password,
            }
        }
    };
    let is_new = matches!(joiner, Joiner::New { .. });

    let user = invitations::accept(invitation.id, joiner).await?;

    if is_new {
        auth.login(&user).await?;
    }

    let organization = Organization::find_or_fail(invitation.organization_id).await?;
    toast(format!("You joined {}.", organization.name))?;

    Ok(redirect!(projects::index))
}

async fn pending(token: &str) -> laravel::Result<Option<OrganizationInvitation>> {
    Ok(OrganizationInvitation::find_by_token(token)
        .await?
        .filter(OrganizationInvitation::is_pending))
}

/// Whether a user with this email (in any case) exists.
async fn has_account(email: &str) -> laravel::Result<bool> {
    let email = email.to_lowercase();

    User::query().filter(db::raw!("lower(email) = {email}")).exists().await
}
