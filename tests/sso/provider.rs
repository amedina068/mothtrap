//! A fake identity provider: the discovery document, the token endpoint and the user info.

use std::sync::{Arc, Mutex};

use app::models::{Organization, OrganizationInvitation, OrganizationUser, Role, User, UserIdentity};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::http::client::{self, HttpFake};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

pub const ISSUER: &str = "https://id.example.com";
pub const SECRET: &str = "the-client-secret";
pub const CODE: &str = "the-code-of-the-provider";
pub const EMAIL: &str = "ada@example.com";

pub fn on() -> Application {
    with(&[])
}

/// The app with single sign-on, and more variables.
pub fn with(more: &[(&str, &str)]) -> Application {
    app::testing::configure_with_mail()
        .with_envs([
            ("OIDC_ISSUER", ISSUER),
            ("OIDC_CLIENT_ID", "mothtrap"),
            ("OIDC_CLIENT_SECRET", SECRET),
        ])
        .with_envs(more.iter().copied())
        .with_config(|config, _| {
            // Only a test with the file driver writes here.
            config.session.files = concat!(env!("CARGO_MANIFEST_DIR"), "/target/testing/sso-sessions").into();
        })
        .create()
}

pub fn with_domain() -> Application {
    with(&[("OIDC_ALLOWED_DOMAINS", "example.com")])
}

pub fn discovery(issuer: &str) -> Value {
    json!({
        "issuer": issuer,
        "authorization_endpoint": "https://id.example.com/authorize",
        "token_endpoint": "https://id.example.com/token",
        "userinfo_endpoint": "https://id.example.com/userinfo",
    })
}

/// Keep it for the full test: the drop removes the fake.
pub struct Provider {
    pub http: HttpFake,
    token: Arc<Mutex<Value>>,
}

impl Provider {
    pub fn start() -> Self {
        Self::with_issuer(ISSUER)
    }

    pub fn with_issuer(issuer: &str) -> Self {
        Self::with_document(discovery(issuer))
    }

    /// The document lists these methods for the client secret.
    pub fn with_methods(methods: &[&str]) -> Self {
        let mut document = discovery(ISSUER);
        document["token_endpoint_auth_methods_supported"] = json!(methods);

        Self::with_document(document)
    }

    fn with_document(document: Value) -> Self {
        let token = Arc::new(Mutex::new(Value::Null));
        let answer = Arc::clone(&token);
        let http = client::fake()
            .with("*/.well-known/openid-configuration", document)
            .with("id.example.com/token", move |_: &client::Request| {
                answer.lock().unwrap().clone()
            });

        Self { http, token }
    }

    /// The user info endpoint knows the person with this subject.
    pub fn with_user_info(self, subject: &str) -> Self {
        let info = json!({ "sub": subject, "email": EMAIL, "email_verified": true });

        Self {
            http: self.http.with("id.example.com/userinfo", info),
            ..self
        }
    }

    /// The next token has these claims.
    pub fn answer(&self, claims: &Value) {
        let part = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
        let id_token = format!("{}.{}.c2ln", part(&json!({ "alg": "RS256" })), part(claims));

        *self.token.lock().unwrap() = json!({
            "access_token": "the-access-token", "token_type": "Bearer", "id_token": id_token,
        });
    }

    /// The full login of a person with these claims, in a new session.
    pub async fn log_in(&self, app: &Application, claims: &Value) -> TestResponse {
        let start = app.get("/auth/oidc/redirect").await;

        self.come_back(app, &start, claims).await.0
    }

    /// The person logs in at the provider and comes back. The second value is the authorization URL.
    pub async fn come_back(
        &self,
        app: &Application,
        start: &TestResponse,
        changes: &Value,
    ) -> (TestResponse, Vec<(String, String)>) {
        let query = authorize_query(start);
        let mut claims = person(&find(&query, "nonce"));
        for (name, value) in changes.as_object().unwrap() {
            claims[name] = value.clone();
        }
        self.answer(&claims);

        let state = find(&query, "state");
        let response = app
            .get(format!("/auth/oidc/callback?code={CODE}&state={state}"))
            .with_cookies_from(start)
            .await;

        (response, query)
    }
}

/// The parameters of the redirect to the provider.
pub fn authorize_query(start: &TestResponse) -> Vec<(String, String)> {
    let location = start
        .header("location")
        .or_else(|| start.header("x-inertia-location"))
        .expect("a redirect to the provider");
    let query = location
        .strip_prefix("https://id.example.com/authorize?")
        .unwrap_or_else(|| panic!("not the provider: {location}"));

    form_urlencoded::parse(query.as_bytes()).into_owned().collect()
}

pub fn find(query: &[(String, String)], name: &str) -> String {
    query
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}

/// The claims of Ada.
pub fn person(nonce: &str) -> Value {
    let now = laravel::now().timestamp().as_second();

    json!({
        "iss": ISSUER, "aud": "mothtrap", "sub": "ada-1", "iat": now, "exp": now + 300, "nonce": nonce,
        "email": EMAIL, "email_verified": true, "name": "Ada Example",
    })
}

pub async fn organization() -> laravel::Result<Organization> {
    create!(Organization {
        name: "Acme",
        slug: "acme"
    })
    .await
}

pub async fn member(organization: &Organization, email: &str, role: Role) -> laravel::Result<User> {
    let user = create!(User::factory() {
        email,
        password: "secret-password",
    })
    .await?;
    create!(OrganizationUser {
        organization_id: organization.id,
        user_id: user.id,
        role,
    })
    .await?;

    Ok(user)
}

pub async fn invite(organization: &Organization, token: &str, email: &str, role: Role) -> laravel::Result<()> {
    create!(OrganizationInvitation {
        organization_id: organization.id,
        email,
        role,
        token_hash: OrganizationInvitation::hash_token(token),
        expires_at: laravel::now().plus(7.days()),
    })
    .await?;

    Ok(())
}

pub async fn identity(user: &User, subject: &str) -> laravel::Result<UserIdentity> {
    create!(UserIdentity {
        user_id: user.id,
        issuer: ISSUER,
        subject,
    })
    .await
}

/// The text of the failure page after a refused login.
pub async fn failure(app: &Application, refused: &TestResponse) -> String {
    refused.assert_redirect_to("/auth/oidc/failed").assert_guest();
    let page = app.get("/auth/oidc/failed").with_cookies_from(refused).await;
    let inertia = page.assert_ok().assert_inertia();
    inertia.component("auth/SsoFailed");

    inertia
        .prop("message")
        .and_then(Value::as_str)
        .expect("a message")
        .to_owned()
}
