use laravel::auth::Auth;
use laravel::prelude::*;

use crate::http::handlers::{dashboard, session};
use crate::models::User;

/// `GET /`: the dashboard for a logged-in user, else the login page.
pub async fn show(auth: Auth<User>) -> laravel::Result<Redirect> {
    Ok(if auth.check().await? {
        redirect!(dashboard::show)
    } else {
        redirect!(session::create)
    })
}
