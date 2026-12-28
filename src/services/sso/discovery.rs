//! The discovery document of the identity provider: `/.well-known/openid-configuration`.
//!
//! The server starts when the provider is down. The first login reads the document, and the
//! memory of the process keeps it for one hour. An error stays for some seconds, so many visitors
//! cannot make the server send many requests to a provider that does not answer.

use std::fmt;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use laravel::http::client::Client;
use laravel::stream::TryStreamExt;
use serde::Deserialize;
use url::Url;

use crate::config::sso::is_protected;

/// How long a document stays in the memory.
const LIFETIME_SECONDS: i64 = 3600;

/// How long an error stays in the memory.
const ERROR_LIFETIME_SECONDS: i64 = 5;

/// The time for the full answer.
const TIMEOUT: Duration = Duration::from_secs(5);

const MAX_BYTES: usize = 256 * 1024;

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

impl Document {
    /// Whether the provider says that it does not take the client secret in the form. A provider
    /// with no list gives no answer, so this function does not guess.
    pub fn refuses_the_secret_in_the_form(&self) -> bool {
        self.token_endpoint_auth_methods_supported
            .as_ref()
            .is_some_and(|methods| !methods.iter().any(|method| method == POST))
    }
}

/// Why Mothtrap cannot use the document. The text is safe to show to the operator and to log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscoveryError {
    /// No answer in time, no connection, or a `5xx`.
    Unreachable(String),
    /// A status that is not `2xx` or `5xx`.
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

/// The document of this process. Clones share it, so the login driver reads the document that a
/// handler loaded.
#[derive(Clone)]
pub struct Discovery {
    kept: Arc<RwLock<Option<Kept>>>,
    /// Only one request loads the document. The others wait for its result.
    loading: Arc<tokio::sync::Mutex<()>>,
    http: Client,
}

impl fmt::Debug for Discovery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Discovery").finish_non_exhaustive()
    }
}

impl Default for Discovery {
    fn default() -> Self {
        Self {
            kept: Arc::default(),
            loading: Arc::default(),
            // A redirect can leave https, so the client follows none.
            http: Client::new().configure_transport(|transport| transport.redirect(reqwest::redirect::Policy::none())),
        }
    }
}

impl Discovery {
    /// The document that is in the memory, also when it is old. The login driver has no async
    /// function for its URLs, so a handler calls [`Self::load`] first.
    pub fn current(&self) -> Option<Document> {
        self.read().and_then(|kept| kept.result.ok())
    }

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
        let body = tokio::time::timeout(TIMEOUT, self.download(&document_url(issuer)))
            .await
            .map_err(|_| DiscoveryError::Unreachable(format!("no answer in {} seconds.", TIMEOUT.as_secs())))??;
        let document: Document = serde_json::from_slice(&body).map_err(|_| DiscoveryError::NotADocument)?;

        check(document, issuer)
    }

    async fn download(&self, url: &str) -> Result<Vec<u8>, DiscoveryError> {
        let unreachable =
            |error: laravel::http::client::Error| DiscoveryError::Unreachable(one_line(&error.to_string()));
        let response = self
            .http
            .get(url)
            .accept_json()
            .timeout(TIMEOUT)
            .stream()
            .await
            .map_err(unreachable)?;
        let status = response.status().as_u16();

        match status {
            200..=299 => {}
            500..=599 => return Err(DiscoveryError::Unreachable(format!("status {status}."))),
            _ => return Err(DiscoveryError::Status(status)),
        }

        let mut body = Vec::new();
        let mut chunks = response.chunks();

        while let Some(chunk) = chunks.try_next().await.map_err(unreachable)? {
            if body.len() + chunk.len() > MAX_BYTES {
                return Err(DiscoveryError::TooLarge);
            }

            body.extend_from_slice(&chunk);
        }

        Ok(body)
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

/// A text of another system for a log line or `doctor`: one line, at most 200 characters.
pub fn one_line(text: &str) -> String {
    crate::support::names::clean(text).chars().take(200).collect()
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
    fn a_list_with_no_post_refuses_the_form() {
        let with = |methods: Option<Vec<&str>>| Document {
            token_endpoint_auth_methods_supported: methods
                .map(|methods| methods.into_iter().map(str::to_owned).collect()),
            ..document()
        };

        assert!(!with(None).refuses_the_secret_in_the_form());
        assert!(!with(Some(vec!["client_secret_basic", "client_secret_post"])).refuses_the_secret_in_the_form());
        assert!(with(Some(vec!["client_secret_basic"])).refuses_the_secret_in_the_form());
    }
}
