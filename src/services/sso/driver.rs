use laravel::auth::social::{self, Driver, Profile, Tokens};
use laravel::config::Config;
use serde_json::Value;

use super::{Discovery, claims};
use crate::config::sso::{Setup, Sso, microsoft_tenant};

/// The social login driver of the identity provider. A handler loads the discovery document
/// before the framework asks for a URL.
#[derive(Debug)]
pub struct Oidc {
    discovery: Discovery,
    issuer: String,
    client_id: String,
}

impl Oidc {
    pub fn new(discovery: Discovery, config: &Config) -> Self {
        let (issuer, client_id) = match config.section::<Sso>().setup() {
            Setup::On { issuer, client_id } => (issuer, client_id),
            _ => (String::new(), String::new()),
        };

        Self {
            discovery,
            issuer,
            client_id,
        }
    }

    /// Adds the claims that some providers send only from the user info endpoint. The `sub` must be
    /// the `sub` of the ID token. The email and its verification stay one pair.
    async fn add_user_info(&self, claims: &mut Value, tokens: &Tokens<'_>) {
        let Some(url) = self.discovery.current().and_then(|document| document.userinfo_endpoint) else {
            return;
        };

        match tokens.user_info(url).await {
            Ok(info) if claims["sub"].as_str() == Some(info.id.as_str()) => {
                for name in ["email", "email_verified"] {
                    claims[name] = info.raw[name].clone();
                }
                if claims["name"].is_null() {
                    claims["name"] = info.raw["name"].clone();
                }
            }
            Ok(_) => tracing::warn!("The user info of the identity provider has another `sub` than the ID token."),
            // A known identity needs no email, so the login goes on.
            Err(_) => tracing::warn!("The user info of the identity provider cannot be read."),
        }
    }
}

impl Driver for Oidc {
    fn authorize_url(&self) -> String {
        self.discovery
            .current()
            .map_or_else(String::new, |document| document.authorization_endpoint)
    }

    fn token_url(&self) -> String {
        self.discovery
            .current()
            .map_or_else(String::new, |document| document.token_endpoint)
    }

    fn scopes(&self) -> &[&str] {
        &["openid", "profile", "email"]
    }

    async fn user(&self, tokens: &Tokens<'_>) -> Result<Profile, social::Error> {
        let mut claims = tokens.id_token()?;
        let now = laravel::now().timestamp().as_second();

        claims::check(&claims, &self.issuer, &self.client_id, now)
            .map_err(|error| social::Error::Provider(error.to_string()))?;

        let has_no_email = claims["email"].is_null();
        let has_no_answer = claims["email_verified"].is_null() && microsoft_tenant(&self.issuer).is_none();
        if has_no_email || has_no_answer {
            self.add_user_info(&mut claims, tokens).await;
        }

        Ok(Profile {
            id: claims["sub"].as_str().unwrap_or_default().to_owned(),
            raw: claims,
            ..Profile::default()
        })
    }
}
