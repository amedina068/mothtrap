//! The profile page: the name and the email address.

use laravel::auth::{Authenticated, MustVerifyEmail};
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateProfile {
    #[validate(required, max_length(255))]
    pub name: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(255), unique(User::email, ignore = user))]
    pub email: String,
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

/// `PATCH /settings/profile`. A new email address needs a new verification. The email is stored
/// in lowercase, so the login with any case still works.
pub async fn update(
    Authenticated(mut user): Authenticated<User>,
    Valid(form): Valid<UpdateProfile>,
) -> laravel::Result<Redirect> {
    if form.email != user.email {
        update!(user {
            name: form.name,
            email: form.email,
            email_verified_at: None::<Timestamp>
        })
        .await?;
    } else {
        update!(user { name: form.name }).await?;
    }

    inertia::flash("toast", json!({ "type": "success", "message": "Profile updated." }))?;

    Ok(Redirect::to("/settings/profile"))
}
