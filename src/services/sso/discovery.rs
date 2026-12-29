//! The discovery document of the identity provider: `/.well-known/openid-configuration`.
//!
//! The server starts when the provider is down. The first login reads the document, and the
//! memory of the process keeps it for one hour. An error stays for some seconds, so many visitors
//! cannot make the server send many requests to a provider that does not answer.

use std::fmt;
use std::sync::{PoisonError, RwLock};
use std::time::Duration;

use laravel::http::client::Client;
use serde::Deserialize;
use url::Url;

use super::{one_line, transport};
use crate::config::sso::is_protected;

/// How long a document stays in the memory.
const LIFETIME_SECONDS: i64 = 3600;

/// How long an error stays in the memory.
const ERROR_LIFETIME_SECONDS: i64 = 5;

/// The time for the full answer.
const TIMEOUT: Duration = Duration::from_secs(5);

const BASIC: &str = "client_secret_basic";
const POST: &str = "client_secret_post";

/// The fields of the document that Mothtrap uses.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Document {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub userinfo_endpoint: Option<String>,
    pub token_endpoint_auth_methods_supported: Option<Vec<String>>,
}

/// Where the token request has the client ID and the client secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientAuthentication {
    /// The `Authorization` header (`client_secret_basic`).
    Basic,
    /// The form (`client_secret_post`).
    Form,
}

impl Document {
    /// The header, when the document lists it or has no list. A document with no list means
    /// `client_secret_basic` (`OpenID` Connect Discovery 1.0, section 3).
    pub fn client_authentication(&self) -> ClientAuthentication {
        if self.has_no_list() || self.lists(BASIC) {
            ClientAuthentication::Basic
        } else {
            ClientAuthentication::Form
        }
    }

    /// Whether the document lists methods, and none of them takes a client secret as Mothtrap
    /// sends it.
    pub fn refuses_a_client_secret(&self) -> bool {
        !(self.has_no_list() || self.lists(BASIC) || self.lists(POST))
    }

    fn has_no_list(&self) -> bool {
        self.token_endpoint_auth_methods_supported
            .as_ref()
            .is_none_or(Vec::is_empty)
    }

    fn lists(&self, name: &str) -> bool {
        self.token_endpoint_auth_methods_supported
            .as_ref()
            .is_some_and(|methods| methods.iter().any(|method| method == name))
    }
}

/// Why Mothtrap cannot use the document. The text is safe to show to the operator and to log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscoveryError {
    /// No answer in time, no connection, a `429` or a `5xx`.
    Unreachable(String),
    /// Another status that is not `2xx`.
    Status(u16),
    TooLarge,
    NotADocument,
    /// The document has another issuer than `OIDC_ISSUER`.
    OtherIssuer(String),
    /// The URL in this field has no `https`.
    Unprotected(&'static str),
}

impl DiscoveryError {
    /// Whether the provider can answer later with no change of the configuration.
    pub fn is_temporary(&self) -> bool {
        matches!(self, Self::Unreachable(_))
    }
}

impl fmt::Display for DiscoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(detail) => write!(f, "The identity provider does not answer: {detail}"),
            Self::Status(status) => write!(
                f,
                "The identity provider has no discovery document for this issuer (status {status})."
            ),
            Self::TooLarge => f.write_str("The discovery document of the identity provider is too large."),
            Self::NotADocument => f.write_str("The answer of the identity provider is not a discovery document."),
            Self::OtherIssuer(issuer) => write!(
                f,
                "The identity provider says that its issuer is {issuer}. OIDC_ISSUER has another value."
            ),
            Self::Unprotected(field) => {
                write!(f, "The {field} in the discovery document does not start with https://.")
            }
        }
    }
}

impl std::error::Error for DiscoveryError {}

#[derive(Clone)]
struct Kept {
    until: i64,
    result: Result<Document, DiscoveryError>,
}

/// The document of this process, and the HTTP client for each request to the provider.
pub struct Discovery {
    kept: RwLock<Option<Kept>>,
    /// Only one request loads the document. The others wait for its result.
    loading: tokio::sync::Mutex<()>,
    pub(super) http: Client,
}

impl fmt::Debug for Discovery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Discovery").finish_non_exhaustive()
    }
}

impl Default for Discovery {
    fn default() -> Self {
        Self {
            kept: RwLock::default(),
            loading: tokio::sync::Mutex::default(),
            http: transport::client(),
        }
    }
}

impl Discovery {
    /// The document, from the memory or from the provider.
    pub async fn load(&self, issuer: &str) -> Result<Document, DiscoveryError> {
        if let Some(kept) = self.fresh() {
            return kept.result;
        }

        let _loading = self.loading.lock().await;

        if let Some(kept) = self.fresh() {
            return kept.result;
        }

        let result = self.fetch(issuer).await;
        let lifetime = if result.is_ok() {
            LIFETIME_SECONDS
        } else {
            ERROR_LIFETIME_SECONDS
        };

        *self.kept.write().unwrap_or_else(PoisonError::into_inner) = Some(Kept {
            until: now() + lifetime,
            result: result.clone(),
        });

        result
    }

    /// Reads the document from the provider, with no use of the memory. `doctor` calls it.
    pub async fn fetch(&self, issuer: &str) -> Result<Document, DiscoveryError> {
        let answer = transport::send(self.http.get(document_url(issuer)), TIMEOUT)
            .await
            .map_err(|error| DiscoveryError::Unreachable(error.0))?;

        match answer.status {
            200..=299 => {}
            429 | 500..=599 => return Err(DiscoveryError::Unreachable(format!("status {}.", answer.status))),
            status => return Err(DiscoveryError::Status(status)),
        }

        let body = answer.body.ok_or(DiscoveryError::TooLarge)?;
        let document: Document = serde_json::from_slice(&body).map_err(|_| DiscoveryError::NotADocument)?;

        check(document, issuer)
    }

    fn fresh(&self) -> Option<Kept> {
        self.read().filter(|kept| now() < kept.until)
    }

    fn read(&self) -> Option<Kept> {
        self.kept.read().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// `<issuer>/.well-known/openid-configuration`. An issuer can end with `/`, and the URL then has
/// only one.
pub fn document_url(issuer: &str) -> String {
    format!("{}/.well-known/openid-configuration", issuer.trim_end_matches('/'))
}

fn check(document: Document, issuer: &str) -> Result<Document, DiscoveryError> {
    if document.issuer != issuer {
        return Err(DiscoveryError::OtherIssuer(one_line(&document.issuer)));
    }

    for (field, url) in [
        ("authorization_endpoint", Some(&document.authorization_endpoint)),
        ("token_endpoint", Some(&document.token_endpoint)),
        ("userinfo_endpoint", document.userinfo_endpoint.as_ref()),
    ] {
        if let Some(url) = url
            && !Url::parse(url).is_ok_and(|url| is_protected(&url))
        {
            return Err(DiscoveryError::Unprotected(field));
        }
    }

    Ok(document)
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ISSUER: &str = "https://id.example.com";

    fn document() -> Document {
        Document {
            issuer: ISSUER.to_owned(),
            authorization_endpoint: "https://id.example.com/authorize".to_owned(),
            token_endpoint: "https://id.example.com/token".to_owned(),
            userinfo_endpoint: None,
            token_endpoint_auth_methods_supported: None,
        }
    }

    #[test]
    fn the_url_has_one_slash() {
        for issuer in [
            "https://id.example.com/realms/acme",
            "https://id.example.com/realms/acme/",
        ] {
            assert_eq!(
                document_url(issuer),
                "https://id.example.com/realms/acme/.well-known/openid-configuration"
            );
        }
    }

    #[test]
    fn the_issuer_is_exact() {
        assert!(check(document(), ISSUER).is_ok());
        assert_eq!(
            check(document(), "https://id.example.com/"),
            Err(DiscoveryError::OtherIssuer(ISSUER.to_owned()))
        );
    }

    #[test]
    fn each_endpoint_needs_https() {
        let http = "http://id.example.com/x".to_owned();

        for (field, document) in [
            (
                "authorization_endpoint",
                Document {
                    authorization_endpoint: http.clone(),
                    ..document()
                },
            ),
            (
                "token_endpoint",
                Document {
                    token_endpoint: http.clone(),
                    ..document()
                },
            ),
            (
                "userinfo_endpoint",
                Document {
                    userinfo_endpoint: Some(http),
                    ..document()
                },
            ),
        ] {
            assert_eq!(check(document, ISSUER), Err(DiscoveryError::Unprotected(field)));
        }

        let loopback = Document {
            token_endpoint: "http://127.0.0.1:9000/token".to_owned(),
            ..document()
        };
        assert!(check(loopback, ISSUER).is_ok());
    }

    #[test]
    fn the_header_comes_before_the_form() {
        let with = |methods: Option<Vec<&str>>| Document {
            token_endpoint_auth_methods_supported: methods
                .map(|methods| methods.into_iter().map(str::to_owned).collect()),
            ..document()
        };

        for (methods, authentication, refuses) in [
            (None, ClientAuthentication::Basic, false),
            (Some(vec![]), ClientAuthentication::Basic, false),
            (Some(vec![POST, BASIC]), ClientAuthentication::Basic, false),
            (Some(vec![POST]), ClientAuthentication::Form, false),
            (Some(vec!["private_key_jwt"]), ClientAuthentication::Form, true),
        ] {
            let document = with(methods);
            assert_eq!(document.client_authentication(), authentication, "{document:?}");
            assert_eq!(document.refuses_a_client_secret(), refuses, "{document:?}");
        }
    }
}
