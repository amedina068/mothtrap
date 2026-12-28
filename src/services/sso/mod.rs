//! The login with an identity provider (`OpenID` Connect).
//!
//! `discovery` reads the document of the provider, `exchange` gets the ID token, and `claims` checks
//! it. The action `sso_login` decides who can log in.

pub mod claims;
pub mod discovery;
mod exchange;
mod transport;

use laravel::config::social::{Credentials, Social};
use laravel::inertia;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use self::discovery::Discovery;
use self::exchange::{ExchangeError, Secrets};
use crate::config::sso::{self as config, GOOGLE, Setup, Sso, microsoft_tenant};
use crate::models::{User, UserId};
use crate::services::app_url;
use crate::services::password_confirmation::Waiting;

/// The client in the section `social` of the framework. It reads `OIDC_CLIENT_ID` and
/// `OIDC_CLIENT_SECRET`.
const PROVIDER: &str = "oidc";

const CALLBACK_PATH: &str = "/auth/oidc/callback";

/// The text of each form that takes a password when single sign-on is on. It is the same for each
/// email, so it does not tell who has an account and who is the owner.
pub const OWNER_ONLY: &str = "This email and password do not work. Only the instance owner can use a password.";

/// The session key of the login or the confirmation that waits for the provider.
const ATTEMPT: &str = "sso.attempt";

/// How long the person can stay at the provider.
const ATTEMPT_SECONDS: i64 = 30 * 60;

pub fn setup() -> Setup {
    laravel::config().section::<Sso>().setup()
}

pub fn is_on() -> bool {
    matches!(setup(), Setup::On { .. })
}

/// Takes the spaces away that an operator copied with the client ID or the secret.
pub fn configure(social: &mut Social) {
    if let Some(client) = social.clients.get_mut(PROVIDER) {
        client.client_id = client.client_id.trim().to_owned();
        client.client_secret = client.client_secret.trim().to_owned();
    }
}

/// Whether the user can log in with a password, reset it and change it. With single sign-on, only
/// an instance owner can, so a provider that is down does not lock the instance.
pub fn can_use_password(user: &User) -> bool {
    user.is_owner || !is_on()
}

/// The URL that the operator copies to the provider. It is always on `APP_URL`, and never on the host
/// of the request.
pub fn callback_url() -> String {
    app_url::to(CALLBACK_PATH)
}

/// The URL of the login button. It is on `APP_URL`, because the provider sends the person back to
/// `APP_URL` and the session cookie must be on the same host.
pub fn login_url() -> Option<String> {
    is_on().then(|| app_url::to("/auth/oidc/redirect"))
}

/// The warning for the log when the variables have a fault.
pub fn warning(setup: &Setup) -> Option<String> {
    match setup {
        Setup::Off | Setup::On { .. } => None,
        Setup::Incomplete(missing) => Some(format!(
            "Single sign-on is off, because these variables have no value: {}.",
            missing.join(", ")
        )),
        Setup::Refused(reason) => Some(format!("Single sign-on is off. {reason}")),
    }
}

/// What the person does at the provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Purpose {
    /// A login. The invitation is the page that the person came from.
    Login { invitation: Option<i64> },
    /// A confirmation of the logged-in user before a sensitive page.
    Confirm { user: UserId, waiting: Waiting },
}

/// Which account the provider uses for a login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Account {
    /// The account of the open session at the provider, or a new login.
    Any,
    /// The provider asks, because Mothtrap refused the last account.
    Other,
}

/// A login or a confirmation that waits for the provider.
#[derive(Clone, Serialize, Deserialize)]
pub struct Attempt {
    secrets: Secrets,
    started_at: i64,
    pub purpose: Purpose,
}

/// Why a login or a confirmation did not work. The page shows a text for each value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    Denied,
    Expired,
    /// The provider does not answer.
    Unavailable,
    Configuration,
    /// The provider did not verify the email.
    Unverified,
    /// The user with the email has another identity of this provider.
    NotLinked,
    /// The user with the email exists, but Mothtrap did not verify that email.
    EmailNotProven,
    /// Two users have the email, with other capital letters.
    TwoAccounts,
    NoAccess,
    /// The person came from an invitation, and its email is not the email at the provider.
    OtherInvitation,
    /// The confirmation came from another identity than the logged-in user.
    OtherIdentity,
    /// The logged-in user has no identity yet, and another email than the person at the provider.
    OtherEmail,
    /// The provider did not ask for the password at the confirmation.
    OldLogin,
    /// The provider does not say when the person logged in.
    NoLoginTime,
}

impl Failure {
    /// Whether the same account at the provider gets the same answer again.
    pub fn needs_other_account(self) -> bool {
        matches!(
            self,
            Self::NoAccess
                | Self::OtherInvitation
                | Self::Unverified
                | Self::NotLinked
                | Self::EmailNotProven
                | Self::TwoAccounts
        )
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Denied => "You did not log in",
            Self::Expired => "This login is too old",
            Self::Unavailable => "The identity provider does not answer",
            Self::Configuration => "Single sign-on has a fault",
            Self::Unverified => "Your email is not verified",
            Self::NotLinked | Self::EmailNotProven | Self::TwoAccounts => "Mothtrap cannot link your account",
            Self::NoAccess => "You have no access",
            Self::OtherInvitation => "This invitation is for another email address",
            Self::OtherIdentity | Self::OtherEmail => "This is another account",
            Self::OldLogin | Self::NoLoginTime => "You did not log in again",
        }
    }

    /// What happened and what to do. The log has the detail for the operator.
    pub fn message(self, organization: Option<&str>) -> String {
        match self {
            Self::Denied => "The identity provider did not permit the login, or you canceled it. Try again.".to_owned(),
            Self::Expired => "The login took too long, or its page was open two times. Try again.".to_owned(),
            Self::Unavailable => "The identity provider does not answer. Wait some minutes, then try again.".to_owned(),
            Self::Configuration => {
                "Ask the person who installed Mothtrap to read the log and to run mothtrap doctor.".to_owned()
            }
            Self::Unverified => {
                "The identity provider sent no verified email for this account. Verify your email there and log in again, or use another account. If you cannot, ask the person who installed Mothtrap."
                    .to_owned()
            }
            Self::NotLinked => {
                "The Mothtrap account with your email belongs to another account at the identity provider. Ask the person who installed Mothtrap."
                    .to_owned()
            }
            Self::EmailNotProven => {
                "A Mothtrap account with your email exists, but nobody verified the email in Mothtrap. Ask the person who installed Mothtrap."
                    .to_owned()
            }
            Self::TwoAccounts => {
                "Two Mothtrap accounts have your email. Ask the person who installed Mothtrap.".to_owned()
            }
            Self::NoAccess => format!(
                "Ask an admin of {} for an invitation.",
                organization.unwrap_or("this Mothtrap")
            ),
            Self::OtherInvitation => {
                "Log in with the account that has the invited email address. If you do not have it, ask for an invitation for your email address."
                    .to_owned()
            }
            Self::OtherIdentity => {
                "You used another account at the identity provider. Use the account of the logged-in user.".to_owned()
            }
            Self::OtherEmail => {
                "Your email at the identity provider is not the email of your Mothtrap account. Use another account there, or ask the person who installed Mothtrap."
                    .to_owned()
            }
            Self::OldLogin => {
                "The identity provider did not ask you to log in again. Log out there, then try again.".to_owned()
            }
            Self::NoLoginTime => {
                "The identity provider does not send the claim auth_time. Ask the person who installed Mothtrap to read \"The confirmation before a sensitive page\" in docs/sso.md."
                    .to_owned()
            }
        }
    }
}

/// Sends the person to the provider.
pub async fn start(
    request: &Request,
    purpose: Purpose,
    account: Account,
) -> laravel::Result<Result<Response, Failure>> {
    let Setup::On { issuer, client_id } = setup() else {
        laravel::abort!(StatusCode::NOT_FOUND);
    };
    let service = laravel::resolve::<Discovery>().await?;
    let document = match load(&service, &issuer).await {
        Ok(document) => document,
        Err(failure) => return Ok(Err(failure)),
    };

    let secrets = Secrets::random();
    let parameters = match (&purpose, account) {
        (Purpose::Confirm { .. }, _) => new_login(&issuer),
        (Purpose::Login { .. }, Account::Other) => other_account(&issuer),
        (Purpose::Login { .. }, Account::Any) => Vec::new(),
    };
    let Some(url) = secrets.authorization_url(&document.authorization_endpoint, &client_id, &parameters) else {
        return Ok(Err(Failure::Configuration));
    };

    request.session()?.put(
        ATTEMPT,
        &Attempt {
            secrets,
            started_at: now(),
            purpose,
        },
    );

    // An Inertia visit cannot follow a redirect to another site.
    Ok(Ok(inertia::location(url)?.into_response()))
}

/// The parameters that ask for a new login. Google documents only the choice of the account. With
/// `max_age=0`, Microsoft Entra ID gives an ID token that expired, and it asks for the password with
/// `prompt=login` alone.
fn new_login(issuer: &str) -> Vec<(&'static str, &'static str)> {
    if issuer == GOOGLE {
        vec![("prompt", "select_account")]
    } else if microsoft_tenant(issuer).is_some() {
        vec![("prompt", "login")]
    } else {
        vec![("prompt", "login"), ("max_age", "0")]
    }
}

/// Only Google and Microsoft document the choice of the account.
fn has_account_list(issuer: &str) -> bool {
    issuer == GOOGLE || microsoft_tenant(issuer).is_some()
}

/// The parameter that lets the person use another account.
fn other_account(issuer: &str) -> Vec<(&'static str, &'static str)> {
    if has_account_list(issuer) {
        vec![("prompt", "select_account")]
    } else {
        vec![("prompt", "login")]
    }
}

/// The help for the button "Log in with another account". Google and Microsoft show a list of the
/// accounts. Another provider can show the last person again: Keycloak has a small button next to the
/// name that starts the login again.
pub fn other_account_hint() -> Option<&'static str> {
    match setup() {
        Setup::On { issuer, .. } if !has_account_list(&issuer) => Some(
            "If the identity provider shows the last account again, restart the login there, or log out there first.",
        ),
        _ => None,
    }
}

/// Takes the attempt of the session. Each attempt works one time.
pub fn take_attempt(session: &Session) -> Option<Attempt> {
    session
        .pull::<Attempt>(ATTEMPT)
        .filter(|attempt| (0..=ATTEMPT_SECONDS).contains(&(now() - attempt.started_at)))
}

/// The claims of the person that the provider sent back, after each check.
pub async fn finish(attempt: &Attempt, request: &Request) -> laravel::Result<Result<Value, Failure>> {
    let config = laravel::config();
    let (Setup::On { issuer, .. }, Some(client)) = (setup(), config.section::<Social>().client(PROVIDER)) else {
        laravel::abort!(StatusCode::NOT_FOUND);
    };
    let service = laravel::resolve::<Discovery>().await?;
    // The server can start again while the person is at the provider.
    let document = match load(&service, &issuer).await {
        Ok(document) => document,
        Err(failure) => return Ok(Err(failure)),
    };
    let query = request.uri().query().unwrap_or_default();

    let code = match attempt.secrets.code(query) {
        Ok(code) => code,
        Err(error) => return Ok(Err(log(&error, client, ""))),
    };

    Ok(claims_of(attempt, &service, &document, client, &code)
        .await
        .map_err(|error| log(&error, client, &code)))
}

async fn claims_of(
    attempt: &Attempt,
    service: &Discovery,
    document: &discovery::Document,
    client: &Credentials,
    code: &str,
) -> Result<Value, ExchangeError> {
    let issuer = &document.issuer;
    let mut tokens = attempt.secrets.tokens(&service.http, document, client, code).await?;

    claims::check(&tokens.claims, issuer, &client.client_id, now())?;
    claims::check_nonce(&tokens.claims, &attempt.secrets.nonce)?;
    if matches!(attempt.purpose, Purpose::Confirm { .. }) {
        claims::check_fresh_login(&tokens.claims, issuer, attempt.started_at)?;
    }

    let has_no_email = tokens.claims["email"].is_null();
    let has_no_answer = tokens.claims["email_verified"].is_null() && microsoft_tenant(issuer).is_none();
    if has_no_email || has_no_answer {
        tokens.add_user_info(&service.http, document).await;
    }

    Ok(tokens.claims)
}

fn log(error: &ExchangeError, client: &Credentials, code: &str) -> Failure {
    // A person who cancels is not a fault.
    if *error != ExchangeError::Denied {
        let detail = exchange::redact(&error.to_string(), client, code);
        tracing::warn!(%detail, "The login with the identity provider failed.");
    }

    error.failure()
}

async fn load(service: &Discovery, issuer: &str) -> Result<discovery::Document, Failure> {
    service.load(issuer).await.map_err(|error| {
        tracing::warn!(detail = %error, "The discovery document of the identity provider cannot be used.");

        if error.is_temporary() {
            Failure::Unavailable
        } else {
            Failure::Configuration
        }
    })
}

/// A text of another system for a log line or `doctor`: one line, at most 200 characters.
fn one_line(text: &str) -> String {
    crate::support::names::clean(text).chars().take(200).collect()
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

/// How a change of the variables comes into the container. `docker restart` keeps the old values.
pub const APPLY_VARIABLES: &str = "Then make the container again, because a restart keeps the old values. For the installer, run curl -fsSL https://raw.githubusercontent.com/amedina068/mothtrap/main/install.sh | bash -s -- --env-file=<file>, and add the other options that you used before. For Docker Compose with the published image, run docker compose -f docker-compose.image.yml up -d. For Docker Compose with your own build, run docker compose up -d.";

/// The names of the three variables, for the texts of `doctor`.
pub const VARIABLES: [&str; 3] = [config::ISSUER, config::CLIENT_ID, config::CLIENT_SECRET];
