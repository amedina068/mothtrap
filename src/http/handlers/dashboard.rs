use laravel::prelude::*;

use crate::http::handlers::projects;

/// `/dashboard`: the home page after login. It sends the user to the project list.
#[laravel::auth::page(home)]
pub async fn show() -> Redirect {
    redirect!(projects::index)
}
