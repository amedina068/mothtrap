//! The login with an identity provider (`OpenID` Connect).
//!
//! The framework makes the state and the PKCE values, and gets the tokens. This module adds the
//! discovery document, the nonce, the checks of the ID token and the confirmation. The action
//! `sso_login` decides who can log in.

pub mod claims;
pub mod discovery;
mod driver;

use laravel::auth::social;
use laravel::config::social::Social;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use self::discovery::Discovery;
pub use self::driver::Oidc;
use crate::config::sso::{self as config, Setup, Sso, microsoft_tenant};
use crate::models::{User, UserId};
use crate::services::app_url;

/// The name of the driver. The framework reads `OIDC_CLIENT_ID` and `OIDC_CLIENT_SECRET` for it.
pub const PROVIDER: &str = "oidc";

pub const CALLBACK_PATH: &str = "/auth/oidc/callback";

/// The text of each form that takes a password when single sign-on is on. It is the same for each
/// email, so it does not tell who has an account and who is the owner.
pub const OWNER_ONLY: &str = "This email and password do not work. Only the instance owner can use a password.";

/// The session key of the login or the confirmation that waits for the provider.
const ATTEMPT: &str = "sso.attempt";

/// How long the person can stay at the provider.
const ATTEMPT_SECONDS: i64 = 30 * 60;

const NONCE_LENGTH: usize = 40;

pub fn setup() -> Setup {
    laravel::config().section::<Sso>().setup()
}

pub fn is_on() -> bool {
    matches!(setup(), Setup::On { .. })
}

/// Changes the framework config of the client. The callback is always on `APP_URL`, as `doctor` and
/// the docs show it, and never on the host of the request.
pub fn configure(app_url: &str, social: &mut Social) {
    if let Some(client) = social.clients.get_mut(PROVIDER) {
        client.client_id = client.client_id.trim().to_owned();
        client.client_secret = client.client_secret.trim().to_owned();
        client.redirect = Some(format!("{}{CALLBACK_PATH}", app_url.trim_end_matches('/')));
    }
}

/// Whether the user can log in with a password, reset it and change it. With single sign-on, only
/// an instance owner can, so a provider that is down does not lock the instance.
pub fn can_use_password(user: &User) -> bool {
    user.is_owner || !is_on()
}

/// The URL that the operator copies to the provider.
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Purpose {
    /// A login. The invitation is the page that the person came from.
    Login { invitation: Option<i64> },
    /// A confirmation of the logged-in user before a sensitive page.
    Confirm { user: UserId },
}

/// A login or a confirmation that waits for the provider.
#[derive(Clone, Serialize, Deserialize)]
pub struct Attempt {
    nonce: String,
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
    /// A user with the email exists, but the login cannot link to it.
    NotLinked,
    NoAccess,
    /// The confirmation came from another identity than the logged-in user.
    OtherIdentity,
}

impl Failure {
    pub fn title(self) -> &'static str {
        match self {
            Self::Denied => "You did not log in",
            Self::Expired => "This login is too old",
            Self::Unavailable => "The identity provider does not answer",
            Self::Configuration => "Single sign-on has a fault",
            Self::Unverified => "Your email is not verified",
            Self::NotLinked => "Mothtrap cannot link your account",
            Self::NoAccess => "You have no access",
            Self::OtherIdentity => "This is another account",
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
                "Mothtrap needs an email that the identity provider verified. Verify your email there, then try again."
                    .to_owned()
            }
            Self::NotLinked => {
                "An account with your email exists, but Mothtrap cannot make sure that it is yours. Ask an admin for help."
                    .to_owned()
            }
            Self::NoAccess => format!(
                "Ask an admin of {} for an invitation.",
                organization.unwrap_or("this Mothtrap")
            ),
            Self::OtherIdentity => {
                "You used another account at the identity provider. Use the account of the logged-in user.".to_owned()
            }
        }
    }
}

/// Sends the person to the provider.
pub async fn start(session: &Session, purpose: Purpose) -> laravel::Result<Result<Redirect, Failure>> {
    let Setup::On { issuer, .. } = setup() else {
        laravel::abort!(StatusCode::NOT_FOUND);
    };

    if let Err(error) = load(&issuer).await? {
        return Ok(Err(error));
    }

    let attempt = Attempt {
        nonce: laravel::str::random(NONCE_LENGTH),
        started_at: now(),
        purpose,
    };
    let mut parameters = vec![("nonce", attempt.nonce.clone())];

    if matches!(purpose, Purpose::Confirm { .. }) {
        parameters.push(("prompt", "login".to_owned()));

        // With `max_age=0`, Microsoft Entra ID gives an ID token that expired. It asks for the
        // password with `prompt=login` alone.
        if microsoft_tenant(&issuer).is_none() {
            parameters.push(("max_age", "0".to_owned()));
        }
    }

    let redirect = social::provider(PROVIDER).with(parameters).redirect()?;
    session.put(ATTEMPT, &attempt);

    Ok(Ok(redirect))
}

/// Takes the attempt of the session. Each attempt works one time.
pub fn take_attempt(session: &Session) -> Option<Attempt> {
    session
        .pull::<Attempt>(ATTEMPT)
        .filter(|attempt| (0..=ATTEMPT_SECONDS).contains(&(now() - attempt.started_at)))
}

/// The claims of the person that the provider sent back, after each check.
pub async fn finish(attempt: &Attempt, request: &Request) -> laravel::Result<Result<Value, Failure>> {
    let Setup::On { issuer, .. } = setup() else {
        laravel::abort!(StatusCode::NOT_FOUND);
    };

    // The server can start again while the person is at the provider.
    if let Err(error) = load(&issuer).await? {
        return Ok(Err(error));
    }

    let claims = match social::user(PROVIDER).await {
        Ok(person) => person.raw,
        Err(social::Error::Denied) => return Ok(Err(Failure::Denied)),
        Err(social::Error::InvalidState) => return Ok(Err(Failure::Expired)),
        Err(social::Error::Provider(detail)) => {
            let failure = failure_of(&detail);
            tracing::warn!(detail = %redact(&detail, request), "The login with the identity provider failed.");

            return Ok(Err(failure));
        }
        Err(error) => return Err(error.into()),
    };

    let mut checked = claims::check_nonce(&claims, &attempt.nonce);
    if matches!(attempt.purpose, Purpose::Confirm { .. }) {
        checked = checked.and_then(|()| claims::check_fresh_login(&claims, attempt.started_at));
    }

    if let Err(error) = checked {
        tracing::warn!(detail = %error, "The login with the identity provider failed.");

        return Ok(Err(match error {
            claims::ClaimError::OldLogin => Failure::Expired,
            _ => Failure::Configuration,
        }));
    }

    Ok(Ok(claims))
}

async fn load(issuer: &str) -> laravel::Result<Result<(), Failure>> {
    let discovery = laravel::resolve::<Discovery>().await?;

    Ok(match discovery.load(issuer).await {
        Ok(_) => Ok(()),
        Err(error) => {
            tracing::warn!(detail = %error, "The discovery document of the identity provider cannot be used.");

            Err(if error.is_temporary() {
                Failure::Unavailable
            } else {
                Failure::Configuration
            })
        }
    })
}

/// The kind of a provider error. The framework gives only a text.
fn failure_of(detail: &str) -> Failure {
    let has = |parts: &[&str]| parts.iter().any(|part| detail.contains(part));

    if has(&["`invalid_grant`"]) {
        Failure::Expired
    } else if has(&[
        "couldn't reach",
        "`temporarily_unavailable`",
        "`server_error`",
        "HTTP 5",
    ]) {
        Failure::Unavailable
    } else {
        Failure::Configuration
    }
}

/// The error of the provider for the log, on one line. The provider can repeat what the app sent,
/// so the client secret, the code, the state and each token go away.
fn redact(detail: &str, request: &Request) -> String {
    let config = laravel::config();
    let social = config.section::<Social>();
    let mut secrets: Vec<String> = form_urlencoded::parse(request.uri().query().unwrap_or_default().as_bytes())
        .filter(|(name, _)| matches!(name.as_ref(), "code" | "state" | "id_token" | "access_token"))
        .map(|(_, value)| value.into_owned())
        .collect();
    secrets.extend(social.client(PROVIDER).map(|client| client.client_secret.clone()));

    without_secrets(detail, &secrets)
}

fn without_secrets(detail: &str, secrets: &[String]) -> String {
    const REDACTED: &str = "[redacted]";

    let text = secrets
        .iter()
        .filter(|secret| !secret.is_empty())
        .fold(detail.to_owned(), |text, secret| {
            let encoded: String = form_urlencoded::byte_serialize(secret.as_bytes()).collect();

            text.replace(secret.as_str(), REDACTED).replace(&encoded, REDACTED)
        });
    // A JWT starts with the base64 of `{"`.
    let text = text
        .split_inclusive(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '&' | '=' | ',' | '`'))
        .map(|word| if word.starts_with("eyJ") { "[redacted] " } else { word })
        .collect::<String>();

    discovery::one_line(&text)
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

/// The names of the three variables, for the texts of `doctor`.
pub const VARIABLES: [&str; 3] = [config::ISSUER, config::CLIENT_ID, config::CLIENT_SECRET];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_text_has_no_secret() {
        let secrets = ["hush+hush/1".to_owned(), "the-code".to_owned(), String::new()];
        let text = without_secrets(
            "refused: hush+hush/1 hush%2Bhush%2F1 code=the-code\n{\"id_token\":\"eyJhbGciOi.J9.x\"}",
            &secrets,
        );

        for secret in ["hush+hush", "hush%2B", "the-code", "eyJ", "\n"] {
            assert!(!text.contains(secret), "{text}");
        }
        assert!(text.starts_with("refused: [redacted]"), "{text}");
        assert!(without_secrets(&"x".repeat(5000), &secrets).len() <= 200);
    }

    #[test]
    fn a_provider_error_has_a_kind() {
        for (detail, failure) in [
            ("couldn't reach oidc's token endpoint: timeout", Failure::Unavailable),
            (
                "oidc refused the token exchange with HTTP 503: busy",
                Failure::Unavailable,
            ),
            (
                "oidc refused the token exchange with HTTP 401 and `invalid_client`",
                Failure::Configuration,
            ),
            (
                "oidc refused the token exchange with HTTP 400 and `invalid_grant`",
                Failure::Expired,
            ),
            ("The ID token has no usable `sub`.", Failure::Configuration),
        ] {
            assert_eq!(failure_of(detail), failure, "{detail}");
        }
    }
}
