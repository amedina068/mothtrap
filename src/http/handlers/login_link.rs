//! The one-time login link that the CLI prints. It replaces the password, not the two-factor
//! code: a user with two-factor authentication goes to the challenge.

use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::models::{User, UserId};
use crate::services::login_link;

const REFUSED: &str =
    "This login link expired or was used. Run rustybar install --json on the server to get a new link.";

/// `GET /login/link/{user}/{nonce}`. The route has no guest middleware, as in the PHP app.
pub async fn show(
    auth: Auth<User>,
    Params((user_id, nonce)): Params<(UserId, String)>,
    request: Request,
) -> laravel::Result<Redirect> {
    if !login_link::has_valid_signature(request.path(), request.uri().query()) {
        return Ok(refuse());
    }
    let Some(user) = login_link::consume(user_id, &nonce).await? else {
        return Ok(refuse());
    };

    let session = request.session()?;

    if user.has_enabled_two_factor_authentication() {
        session.regenerate()?;
        session.put("login.id", user.id);
        session.put("login.remember", false);

        return Ok(Redirect::to("/two-factor-challenge"));
    }

    auth.login(&user).await?;

    Ok(Redirect::to("/dashboard"))
}

/// Sends the visitor to the login page with the error on `email`.
fn refuse() -> Redirect {
    Redirect::to("/login").with_errors(InvalidInput::new().with("email", REFUSED))
}
