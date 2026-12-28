//! The login with the identity provider, and the confirmation of a logged-in user with it.
//!
//! The provider sends the person back to one URL. The session knows if the person started a login
//! or a confirmation.

use laravel::auth::Auth;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::sso_login::{self, Entry, Person};
use crate::http::handlers::{dashboard, projects};
use crate::http::toast_success as toast;
use crate::models::User;
use crate::services::password_confirmation::{self, INTENDED};
use crate::services::sso::{self, Attempt, Failure, Purpose};

/// The session key of the reason that the failure page shows.
const FAILURE: &str = "sso.failure";

/// `GET /auth/oidc/redirect`: starts a login.
pub async fn redirect(session: Session) -> laravel::Result<Redirect> {
    start_login(&session, None).await
}

/// Starts a login. The invitation is the page that the person came from.
pub async fn start_login(session: &Session, invitation: Option<i64>) -> laravel::Result<Redirect> {
    Ok(match sso::start(session, Purpose::Login { invitation }).await? {
        Ok(redirect) => redirect,
        Err(failure) => fail(session, failure),
    })
}

/// `POST /auth/oidc/confirm`: sends the logged-in user to the provider to log in there again.
pub async fn confirm(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<Redirect> {
    Ok(match sso::start(&session, Purpose::Confirm { user: user.id }).await? {
        Ok(redirect) => redirect,
        Err(failure) => refuse_confirmation(failure),
    })
}

/// `GET /auth/oidc/callback`: the provider sends the person back here.
pub async fn callback(auth: Auth<User>, request: Request) -> laravel::Result<Redirect> {
    let session = request.session()?.clone();
    let attempt = sso::take_attempt(&session);

    match (attempt, auth.user().await?) {
        (Some(attempt), Some(user)) if attempt.purpose == (Purpose::Confirm { user: user.id }) => {
            finish_confirmation(&attempt, &user, &session, &request).await
        }
        // The back button, or a second tab. The login never changes the user of an open session.
        (_, Some(_)) => Ok(redirect!(dashboard::show)),
        (Some(attempt), None) => match attempt.purpose {
            Purpose::Login { invitation } => finish_login(&auth, &attempt, invitation, &session, &request).await,
            Purpose::Confirm { .. } => Ok(fail(&session, Failure::Expired)),
        },
        (None, None) => Ok(fail(&session, Failure::Expired)),
    }
}

/// `GET /auth/oidc/failed`: says why the login did not work, and what to do.
pub async fn failed(session: Session) -> laravel::Result<Response> {
    let Some(failure) = session.get::<Failure>(FAILURE) else {
        return Ok(Redirect::to("/login").into_response());
    };
    let organization = match failure {
        Failure::NoAccess => sso_login::home_organization().await?.map(|found| found.name),
        _ => None,
    };

    Ok(inertia::render(
        "auth/SsoFailed",
        props! {
            title => failure.title(),
            message => failure.message(organization.as_deref()),
            loginUrl => sso::login_url(),
        },
    )
    .into_response())
}

async fn finish_login(
    auth: &Auth<User>,
    attempt: &Attempt,
    invitation: Option<i64>,
    session: &Session,
    request: &Request,
) -> laravel::Result<Redirect> {
    let claims = match sso::finish(attempt, request).await? {
        Ok(claims) => claims,
        Err(failure) => return Ok(fail(session, failure)),
    };

    let (user, joined) = match sso_login::enter(&Person::from_claims(&claims), invitation).await? {
        Entry::User(user) => (user, None),
        Entry::Joined(user, organization) => (user, Some(organization)),
        Entry::Refused(failure) => {
            tracing::info!(reason = ?failure, "The identity provider knows this person, but Mothtrap refused the login.");

            return Ok(fail(session, failure));
        }
    };

    session.forget(FAILURE);
    password_confirmation::forget(session);

    // The second factor of Mothtrap stays, as after a password.
    if user.has_enabled_two_factor_authentication() {
        session.regenerate()?;
        session.put("login.id", user.id);
        session.put("login.remember", false);

        return Ok(Redirect::to("/two-factor-challenge"));
    }

    // The login gives the session a new id.
    auth.login(&user).await?;

    if let Some(organization) = joined {
        // The intended page is the invitation, and its link does not work now.
        session.forget(INTENDED);
        toast(format!("You joined {organization}."))?;

        return Ok(redirect!(projects::index));
    }

    Ok(to_intended(session, request))
}

/// Confirms only when the person at the provider is the logged-in user. Else nothing changes.
async fn finish_confirmation(
    attempt: &Attempt,
    user: &User,
    session: &Session,
    request: &Request,
) -> laravel::Result<Redirect> {
    let claims = match sso::finish(attempt, request).await? {
        Ok(claims) => claims,
        Err(failure) => return Ok(refuse_confirmation(failure)),
    };

    if let Err(failure) = sso_login::confirm(&Person::from_claims(&claims), user).await? {
        return Ok(refuse_confirmation(failure));
    }

    password_confirmation::confirm(session);

    Ok(to_intended(session, request))
}

fn to_intended(session: &Session, request: &Request) -> Redirect {
    Redirect::to(
        password_confirmation::pull_intended(session, &request.origin()).unwrap_or_else(|| "/dashboard".to_owned()),
    )
}

/// The session keeps the reason, so nobody can make a link that shows a text of their choice.
fn fail(session: &Session, failure: Failure) -> Redirect {
    session.put(FAILURE, failure);

    Redirect::to("/auth/oidc/failed")
}

fn refuse_confirmation(failure: Failure) -> Redirect {
    Redirect::to("/user/confirm-password").with_errors(InvalidInput::new().with("sso", failure.message(None)))
}
