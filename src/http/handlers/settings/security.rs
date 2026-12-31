//! The security page: the password change and two-factor authentication.

use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use crate::actions::two_factor;
use crate::models::User;
use crate::services::{password_rules, sso, users};

#[laravel::input]
#[validate(authenticated)]
pub struct UpdatePassword {
    #[validate(required, current_password)]
    pub current_password: Password,
    #[validate(required, password, confirmed)]
    pub password: Password,
}

/// `GET /settings/security`. The route needs a recent password confirmation. A setup that the
/// user did not confirm ends here, as Fortify `ensureStateIsValid()` does.
pub async fn edit(Authenticated(mut user): Authenticated<User>, session: Session) -> laravel::Result<Page> {
    two_factor::ensure_state_is_valid(&mut user, &session).await?;

    Ok(inertia::render(
        "settings/Security",
        props! {
            canManageTwoFactor => true,
            passwordRules => password_rules::for_password_managers(),
            passwordHint => password_rules::for_people(),
            twoFactorEnabled => user.has_enabled_two_factor_authentication(),
            requiresConfirmation => true,
            canUsePassword => sso::can_use_password(&user),
        },
    ))
}

/// `PUT /settings/password`. The new password logs out the other sessions of the user and ends an open
/// reset link. With single sign-on, only an instance owner has a password to change.
pub async fn update(
    auth: Auth<User>,
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<UpdatePassword>,
) -> laravel::Result<Redirect> {
    if !sso::can_use_password(&user) {
        invalid!(current_password => "You log in with single sign-on. Mothtrap accepts no password for your account.");
    }

    password_rules::refuse_common(&form.password, &user.email).await?;
    auth.update_password(&form.password).await?;
    users::end_reset_link(user.id).await?;
    inertia::flash("toast", json!({ "type": "success", "message": "Password updated." }))?;

    Ok(Redirect::back())
}
