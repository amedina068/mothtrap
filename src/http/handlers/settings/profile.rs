//! The profile page: the name and the email address.

use laravel::auth::{Auth, Authenticated, MustVerifyEmail};
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::mail;
use laravel::model::update;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde_json::json;

use crate::actions::last_owner;
use crate::mail::email_changed_mail::EmailChangedMail;
use crate::models::User;

pub const PASSWORD_REQUIRED: &str = "Enter your current password to change the email address.";

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateProfile {
    #[validate(required, max_length(255))]
    pub name: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(255), unique(User::email, ignore = user))]
    pub email: String,
    /// The current password. Only a change of the email needs it.
    #[serde(default)]
    pub password: Option<Password>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct DeleteAccount {
    #[validate(required, current_password)]
    pub password: Password,
}

/// `GET /settings/profile`. An unverified user can open it and correct the email, so the route
/// needs no verified email.
pub async fn edit(Authenticated(user): Authenticated<User>, session: Session) -> Page {
    inertia::render(
        "settings/Profile",
        props! {
            mustVerifyEmail => !user.has_verified_email(),
            status => session.get::<String>("status"),
        },
    )
}

/// `PATCH /settings/profile`. A new email address needs the current password and a new
/// verification, and the old address gets a notice. The email is stored in lowercase, so the login
/// with any case still works.
pub async fn update(
    auth: Auth<User>,
    Authenticated(mut user): Authenticated<User>,
    Valid(form): Valid<UpdateProfile>,
) -> laravel::Result<Redirect> {
    if form.email != user.email {
        let password = form.password.as_ref().filter(|password| !password.as_str().is_empty());
        let Some(password) = password else {
            invalid!(password => PASSWORD_REQUIRED);
        };
        if !auth.check_password(password).await? {
            invalid!(password => "The password is incorrect.");
        }

        let old_email = user.email.clone();
        update!(user {
            name: form.name,
            email: form.email,
            email_verified_at: None::<Timestamp>
        })
        .await?;
        notify_old_address(old_email, user.email.clone()).await;
    } else {
        update!(user { name: form.name }).await?;
    }

    inertia::flash("toast", json!({ "type": "success", "message": "Profile updated." }))?;

    Ok(Redirect::to("/settings/profile"))
}

/// Queues the notice to the old address. A mail fault does not undo the change: the log keeps it.
async fn notify_old_address(old_email: String, new_email: String) {
    let notice = EmailChangedMail {
        old_email: old_email.clone(),
        new_email,
    };

    if let Err(failure) = mail::to(old_email).queue(notice).await {
        tracing::error!(error = %format_args!("{failure:#}"), "The email-change notice to the old address was not sent.");
    }
}

/// `DELETE /settings/profile`. The last owner of an organization or of the instance cannot delete
/// the account: the error is on `password`. After the delete, the session ends and gets a new
/// CSRF token.
pub async fn destroy(
    auth: Auth<User>,
    Authenticated(user): Authenticated<User>,
    Valid(_form): Valid<DeleteAccount>,
) -> laravel::Result<Redirect> {
    last_owner::delete_account(&user).await?;
    auth.logout().await?;

    Ok(Redirect::to("/"))
}
