//! The login with the identity provider, and the confirmation of a logged-in user with it.
//!
//! The provider sends the person back to one URL. The session knows if the person started a login
//! or a confirmation.

use laravel::auth::Auth;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::validation::{InvalidInput, ValidRequest};
use serde::{Deserialize, Serialize};

use crate::actions::sso_login::{self, Entry, Person};
use crate::http::handlers::confirm_password::continue_to;
use crate::http::handlers::{dashboard, projects};
use crate::http::toast_success as toast;
use crate::models::User;
use crate::services::password_confirmation::{self, INTENDED, Waiting};
use crate::services::sso::{self, Account, Attempt, Failure, Purpose};

/// The session key of the login that failed.
const FAILED: &str = "sso.failed";

/// What the failure page and the next try need. The session keeps it, so nobody can make a link
/// that shows a text of their choice.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Failed {
    failure: Failure,
    invitation: Option<i64>,
}

#[laravel::query]
pub struct LoginQuery {
    /// Set on the button of the failure page.
    pub retry: Option<String>,
    /// `other` when the person must use another account.
    pub account: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct Confirm {
    /// The page to open after the confirmation.
    #[serde(default, rename = "return")]
    pub return_to: Option<String>,
    /// `1` when an action waits.
    #[serde(default)]
    pub interrupted: Option<String>,
}

/// `GET /auth/oidc/redirect`: starts a login. A new try keeps the invitation of the last one.
pub async fn redirect(Query(query): Query<LoginQuery>, request: Request) -> laravel::Result<Response> {
    let last = request
        .session()?
        .get::<Failed>(FAILED)
        .filter(|_| query.retry.is_some());
    let account = if query.account.as_deref() == Some("other") {
        Account::Other
    } else {
        Account::Any
    };

    start(&request, last.and_then(|last| last.invitation), account).await
}

/// Starts a login from the page of an invitation.
pub async fn start_login(request: &Request, invitation: i64) -> laravel::Result<Response> {
    start(request, Some(invitation), Account::Any).await
}

async fn start(request: &Request, invitation: Option<i64>, account: Account) -> laravel::Result<Response> {
    Ok(
        match sso::start(request, Purpose::Login { invitation }, account).await? {
            Ok(response) => response,
            Err(failure) => fail(request.session()?, failure, invitation).into_response(),
        },
    )
}

/// `POST /auth/oidc/confirm`: sends the logged-in user to the provider to log in there again.
pub async fn confirm(
    Authenticated(user): Authenticated<User>,
    form: ValidRequest<Confirm>,
) -> laravel::Result<Response> {
    let request = form.request();
    let waiting = Waiting::new(
        form.return_to.as_deref(),
        form.interrupted.as_deref(),
        &request.origin(),
    );
    let purpose = Purpose::Confirm {
        user: user.id,
        waiting: waiting.clone(),
    };

    Ok(match sso::start(request, purpose, Account::Any).await? {
        Ok(response) => response,
        Err(failure) => refuse_confirmation(&waiting, &failure.message(None)).into_response(),
    })
}

/// `GET /auth/oidc/callback`: the provider sends the person back here.
pub async fn callback(auth: Auth<User>, request: Request) -> laravel::Result<Redirect> {
    let session = request.session()?.clone();
    let attempt = sso::take_attempt(&session);
    let user = auth.user().await?;

    match (attempt.as_ref().map(|attempt| (attempt, &attempt.purpose)), user) {
        (Some((attempt, Purpose::Confirm { user: id, waiting })), Some(user)) if *id == user.id => {
            finish_confirmation(attempt, &user, waiting, &request).await
        }
        // A second tab. The login never changes the user of an open session.
        (Some((_, Purpose::Login { .. })), Some(_)) => Ok(redirect!(dashboard::show)),
        (_, Some(_)) => Ok(lost_confirmation(&session)),
        (Some((attempt, Purpose::Login { invitation })), None) => {
            finish_login(&auth, attempt, *invitation, &session, &request).await
        }
        (_, None) => Ok(fail(&session, Failure::Expired, None)),
    }
}

/// The back button, or a confirmation that the session lost. Another request saves the session at
/// its end, and can remove the attempt. The person must not think that the confirmation worked.
fn lost_confirmation(session: &Session) -> Redirect {
    if password_confirmation::is_recent(session) {
        return redirect!(dashboard::show);
    }

    refuse_confirmation(
        &Waiting::default(),
        "Mothtrap did not get the end of the confirmation. Confirm again.",
    )
}

/// `GET /auth/oidc/failed`: says why the login did not work, and what to do.
pub async fn failed(session: Session) -> laravel::Result<Response> {
    let Some(Failed { failure, .. }) = session.get::<Failed>(FAILED) else {
        return Ok(Redirect::to("/login").into_response());
    };
    let organization = match failure {
        Failure::NoAccess => sso_login::home_organization().await?.map(|found| found.name),
        _ => None,
    };
    let needs_other_account = failure.needs_other_account();
    let query = if needs_other_account {
        "?retry=1&account=other"
    } else {
        "?retry=1"
    };

    Ok(inertia::render(
        "auth/SsoFailed",
        props! {
            title => failure.title(),
            message => failure.message(organization.as_deref()),
            loginUrl => sso::login_url().map(|url| format!("{url}{query}")),
            needsOtherAccount => needs_other_account,
            accountHint => sso::other_account_hint().filter(|_| needs_other_account),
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
        Err(failure) => return Ok(fail(session, failure, invitation)),
    };

    let (user, joined) = match sso_login::enter(&Person::from_claims(&claims), invitation).await? {
        Entry::User(user) => (user, None),
        Entry::Joined(user, organization) => (user, Some(organization)),
        Entry::Refused(failure) => {
            tracing::info!(reason = ?failure, "The identity provider knows this person, but Mothtrap refused the login.");

            return Ok(fail(session, failure, invitation));
        }
    };

    session.forget(FAILED);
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

    Ok(Redirect::to(
        password_confirmation::pull_intended(session, &request.origin()).unwrap_or_else(|| "/dashboard".to_owned()),
    ))
}

/// Confirms only when the person at the provider is the logged-in user. Else nothing changes.
async fn finish_confirmation(
    attempt: &Attempt,
    user: &User,
    waiting: &Waiting,
    request: &Request,
) -> laravel::Result<Redirect> {
    let claims = match sso::finish(attempt, request).await? {
        Ok(claims) => claims,
        Err(failure) => return Ok(refuse_confirmation(waiting, &failure.message(None))),
    };

    if let Err(failure) = sso_login::confirm(&Person::from_claims(&claims), user).await? {
        return Ok(refuse_confirmation(waiting, &failure.message(None)));
    }

    password_confirmation::confirm(request.session()?);

    continue_to(waiting)
}

fn fail(session: &Session, failure: Failure, invitation: Option<i64>) -> Redirect {
    session.put(FAILED, Failed { failure, invitation });

    Redirect::to("/auth/oidc/failed")
}

fn refuse_confirmation(waiting: &Waiting, message: &str) -> Redirect {
    Redirect::to(waiting.url()).with_errors(InvalidInput::new().with("sso", message))
}
