//! The authorization code flow of `OpenID` Connect, with PKCE (RFC 7636).
//!
//! The framework has a social login, but it always sends the client secret in the form, and some
//! providers accept it only in the header. So Mothtrap makes the request for the code and the
//! request for the tokens here.

use std::fmt;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use laravel::config::social::Credentials;
use laravel::http::client::{Client, PendingRequest};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use url::Url;

use super::claims::ClaimError;
use super::discovery::{ClientAuthentication, Document};
use super::{Failure, callback_url, one_line, transport};
use crate::support::crypto::constant_time_eq;

/// The time for the full answer of the token endpoint, and of the user info endpoint.
const TIMEOUT: Duration = Duration::from_secs(10);

const SCOPES: &str = "openid profile email";

/// The random values of one login. Only the session of the person has them.
#[derive(Clone, Serialize, Deserialize)]
pub struct Secrets {
    state: String,
    pub nonce: String,
    /// The PKCE verifier. The provider gets its hash first, and the verifier with the code.
    verifier: String,
}

/// The tokens that the login needs.
pub struct Tokens {
    /// The claims of the ID token, with no check yet.
    pub claims: Value,
    access_token: Option<String>,
}

/// Why the exchange did not work. The provider can write a part of the text, so the caller takes
/// the secrets out before the text goes to the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExchangeError {
    /// The person canceled, or the provider does not permit the login of this person.
    Denied,
    /// The `state` is not the state of this session.
    State,
    /// The provider sent the person back with an error.
    Callback {
        error: String,
        description: String,
    },
    NoCode,
    Unreachable(String),
    /// The token endpoint gave an error.
    Refused {
        status: u16,
        error: String,
        description: String,
    },
    /// The answer of the token endpoint has no ID token that Mothtrap can read.
    NoIdToken,
    Claim(ClaimError),
}

impl ExchangeError {
    pub fn failure(&self) -> Failure {
        let is_temporary = |error: &str| matches!(error, "temporarily_unavailable" | "server_error");

        match self {
            Self::Denied => Failure::Denied,
            Self::State => Failure::Expired,
            Self::Unreachable(_)
            | Self::Refused {
                status: 429 | 500..=599,
                ..
            } => Failure::Unavailable,
            Self::Callback { error, .. } | Self::Refused { error, .. } if is_temporary(error) => Failure::Unavailable,
            // The code is old, or a second request used it.
            Self::Refused { error, .. } if error == "invalid_grant" => Failure::Expired,
            Self::Claim(ClaimError::OldLogin) => Failure::OldLogin,
            Self::Claim(ClaimError::NoLoginTime) => Failure::NoLoginTime,
            Self::Callback { .. } | Self::NoCode | Self::Refused { .. } | Self::NoIdToken | Self::Claim(_) => {
                Failure::Configuration
            }
        }
    }
}

impl fmt::Display for ExchangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Denied => f.write_str("The person canceled the login, or the provider does not permit it."),
            Self::State => f.write_str("The `state` is not the state of this session."),
            Self::Callback { error, description } => {
                write!(f, "The provider gave the error `{error}`. {description}")
            }
            Self::NoCode => f.write_str("The provider sent no code and no error."),
            Self::Unreachable(detail) => write!(f, "The token endpoint does not answer: {detail}"),
            Self::Refused {
                status,
                error,
                description,
            } => write!(
                f,
                "The token endpoint gave the status {status} and the error `{error}`. {description}"
            ),
            Self::NoIdToken => f.write_str("The answer of the token endpoint has no ID token that Mothtrap can read."),
            Self::Claim(error) => error.fmt(f),
        }
    }
}

impl From<ClaimError> for ExchangeError {
    fn from(error: ClaimError) -> Self {
        Self::Claim(error)
    }
}

impl Secrets {
    pub fn random() -> Self {
        Self {
            state: laravel::str::random(40),
            nonce: laravel::str::random(40),
            verifier: laravel::str::random(64),
        }
    }

    /// The URL that sends the person to the provider. `None` when the endpoint is not a URL.
    pub fn authorization_url(&self, endpoint: &str, client_id: &str, more: &[(&str, &str)]) -> Option<String> {
        let mut url = Url::parse(endpoint).ok()?;

        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", client_id)
            .append_pair("redirect_uri", &callback_url())
            .append_pair("scope", SCOPES)
            .append_pair("state", &self.state)
            .append_pair("nonce", &self.nonce)
            .append_pair("code_challenge", &challenge(&self.verifier))
            .append_pair("code_challenge_method", "S256")
            .extend_pairs(more);

        Some(url.into())
    }

    /// The code in the query of the callback. The state comes first, so an answer that is not for
    /// this session changes nothing.
    pub fn code(&self, query: &str) -> Result<String, ExchangeError> {
        let find = |name: &str| {
            form_urlencoded::parse(query.as_bytes())
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.into_owned())
                .filter(|value| !value.is_empty())
        };

        if !find("state").is_some_and(|state| constant_time_eq(state.as_bytes(), self.state.as_bytes())) {
            return Err(ExchangeError::State);
        }

        match (find("error"), find("code")) {
            (Some(error), _) if error == "access_denied" => Err(ExchangeError::Denied),
            (Some(error), _) => Err(ExchangeError::Callback {
                error,
                description: find("error_description").unwrap_or_default(),
            }),
            (None, Some(code)) => Ok(code),
            (None, None) => Err(ExchangeError::NoCode),
        }
    }

    /// Changes the code for the tokens. The client secret goes in the header or in the form, and
    /// never in both (RFC 6749, section 2.3).
    pub async fn tokens(
        &self,
        http: &Client,
        document: &Document,
        client: &Credentials,
        code: &str,
    ) -> Result<Tokens, ExchangeError> {
        let request = http.post(&document.token_endpoint);
        let answer = transport::send(self.with_form(request, document, client, code), TIMEOUT)
            .await
            .map_err(|error| ExchangeError::Unreachable(error.0))?;
        let body: Option<Value> = answer.body.and_then(|body| serde_json::from_slice(&body).ok());

        if !(200..=299).contains(&answer.status) {
            let text = |name: &str| {
                body.as_ref()
                    .and_then(|body| body[name].as_str())
                    .unwrap_or_default()
                    .to_owned()
            };

            return Err(ExchangeError::Refused {
                status: answer.status,
                error: text("error"),
                description: text("error_description"),
            });
        }

        let body = body.ok_or(ExchangeError::NoIdToken)?;
        let claims = body["id_token"]
            .as_str()
            .and_then(payload)
            .ok_or(ExchangeError::NoIdToken)?;

        Ok(Tokens {
            claims,
            access_token: body["access_token"].as_str().map(ToOwned::to_owned),
        })
    }

    fn with_form(
        &self,
        request: PendingRequest,
        document: &Document,
        client: &Credentials,
        code: &str,
    ) -> PendingRequest {
        let redirect = callback_url();
        let mut form = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &redirect),
            ("code_verifier", &self.verifier),
        ];

        match document.client_authentication() {
            // RFC 6749, section 2.3.1: the form encoding comes before the header.
            ClientAuthentication::Basic => request
                .basic_auth(encode(&client.client_id), encode(&client.client_secret))
                .form(form),
            ClientAuthentication::Form => {
                form.push(("client_id", &client.client_id));
                form.push(("client_secret", &client.client_secret));
                request.form(form)
            }
        }
    }
}

impl Tokens {
    /// Adds the claims that some providers send only from the user info endpoint. The `sub` must be
    /// the `sub` of the ID token. The email and its verification stay one pair. A known identity
    /// needs no email, so a fault here does not stop the login.
    pub async fn add_user_info(&mut self, http: &Client, document: &Document) {
        let (Some(url), Some(token)) = (&document.userinfo_endpoint, &self.access_token) else {
            return;
        };

        let info: Option<Value> = match transport::send(http.get(url).token(token), TIMEOUT).await {
            Ok(answer) if answer.status == 200 => answer.body.and_then(|body| serde_json::from_slice(&body).ok()),
            _ => None,
        };
        let Some(info) = info else {
            tracing::warn!("The user info of the identity provider cannot be read.");
            return;
        };

        if info["sub"].as_str().is_none() || info["sub"] != self.claims["sub"] {
            tracing::warn!("The user info of the identity provider has another `sub` than the ID token.");
            return;
        }

        for name in ["email", "email_verified"] {
            self.claims[name] = info[name].clone();
        }
        if self.claims["name"].is_null() {
            self.claims["name"] = info["name"].clone();
        }
    }
}

/// The claims of a JWT. `claims` says why Mothtrap does not check the signature.
fn payload(token: &str) -> Option<Value> {
    let mut parts = token.split('.');
    let (Some(_), Some(payload), Some(_), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return None;
    };
    let bytes = URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;

    serde_json::from_slice(&bytes).ok().filter(Value::is_object)
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn encode(value: &str) -> String {
    form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

/// The text of the error for the log, on one line. The provider can repeat what the app sent, so
/// each secret and each token goes away.
pub fn redact(detail: &str, client: &Credentials, code: &str) -> String {
    const REDACTED: &str = "[redacted]";

    let header = STANDARD.encode(format!(
        "{}:{}",
        encode(&client.client_id),
        encode(&client.client_secret)
    ));
    let text = [client.client_secret.as_str(), &header, code]
        .iter()
        .filter(|secret| !secret.is_empty())
        .fold(detail.to_owned(), |text, secret| {
            text.replace(secret, REDACTED).replace(&encode(secret), REDACTED)
        });
    // A JWT starts with the base64 of `{"`.
    let text = text
        .split_inclusive(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '&' | '=' | ',' | '`'))
        .map(|word| if word.starts_with("eyJ") { "[redacted] " } else { word })
        .collect::<String>();

    one_line(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secrets() -> Secrets {
        Secrets {
            state: "the-state".to_owned(),
            nonce: "the-nonce".to_owned(),
            verifier: "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".to_owned(),
        }
    }

    #[test]
    fn a_log_text_has_no_secret() {
        let client = Credentials {
            client_id: "app".to_owned(),
            client_secret: "hush+hush/1".to_owned(),
            redirect: None,
        };
        let text = redact(
            "refused: hush+hush/1 hush%2Bhush%2F1 code=the-code\n{\"id_token\":\"eyJhbGciOi.J9.x\"}",
            &client,
            "the-code",
        );

        for secret in ["hush+hush", "hush%2B", "the-code", "eyJ", "\n"] {
            assert!(!text.contains(secret), "{text}");
        }
        assert!(text.starts_with("refused: [redacted]"), "{text}");
        assert!(redact(&"x".repeat(5000), &client, "").len() <= 200);

        // A provider can repeat the header of the token request. This is `app:hush%2Bhush%2F1`.
        let header = "YXBwOmh1c2glMkJodXNoJTJGMQ==";
        assert_eq!(redact(&format!("Basic {header}"), &client, ""), "Basic [redacted]");
    }

    /// The example of RFC 7636, appendix B.
    #[test]
    fn the_challenge_is_the_hash_of_the_verifier() {
        assert_eq!(
            challenge(&secrets().verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn the_state_comes_before_each_other_value() {
        let secrets = secrets();

        assert_eq!(secrets.code("state=the-state&code=a%2Fb"), Ok("a/b".to_owned()));
        for query in [
            "",
            "code=x",
            "state=&code=x",
            "state=other&code=x",
            "state=other&error=access_denied",
        ] {
            assert_eq!(secrets.code(query), Err(ExchangeError::State), "{query}");
        }
        assert_eq!(
            secrets.code("state=the-state&error=access_denied&code=x"),
            Err(ExchangeError::Denied)
        );
        assert_eq!(secrets.code("state=the-state&code="), Err(ExchangeError::NoCode));
    }

    #[test]
    fn an_error_of_the_provider_has_a_kind() {
        let refused = |status, error: &str| {
            ExchangeError::Refused {
                status,
                error: error.to_owned(),
                description: String::new(),
            }
            .failure()
        };

        assert_eq!(refused(400, "invalid_grant"), Failure::Expired);
        assert_eq!(refused(401, "invalid_client"), Failure::Configuration);
        assert_eq!(refused(400, "temporarily_unavailable"), Failure::Unavailable);
        assert_eq!(refused(503, ""), Failure::Unavailable);
        assert_eq!(refused(429, ""), Failure::Unavailable);
        assert_eq!(refused(302, ""), Failure::Configuration);
        assert_eq!(
            ExchangeError::Unreachable(String::new()).failure(),
            Failure::Unavailable
        );
    }

    #[test]
    fn only_a_token_of_three_parts_has_claims() {
        assert_eq!(payload("e30.eyJzdWIiOiJhIn0.x").unwrap()["sub"], "a");
        for wrong in ["", "e30.e30", "e30.e30.x.y", "e30.W10.x", "e30.!.x"] {
            assert_eq!(payload(wrong), None, "{wrong}");
        }
    }
}
