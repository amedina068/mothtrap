//! The `sso` check of `doctor`.

use app::services::instance_doctor::{self, Check};
use laravel::http::client;
use laravel::testing::prelude::*;

use crate::provider::{ISSUER, SECRET, discovery, on, with};

const CALLBACK: &str = "http://localhost/auth/oidc/callback";

fn incomplete() -> Application {
    app::testing::configure()
        .with_envs([("OIDC_ISSUER", ISSUER), ("OIDC_CLIENT_SECRET", SECRET)])
        .create()
}

fn shared_microsoft() -> Application {
    with(&[("OIDC_ISSUER", "https://login.microsoftonline.com/common/v2.0")])
}

async fn check() -> Check {
    let checks = instance_doctor::run(false).await;

    checks.into_iter().find(|check| check.id == "sso").unwrap()
}

async fn with_document(document: impl Into<client::FakeHandler>) -> Check {
    let _http = client::fake().with("*/.well-known/openid-configuration", document);

    check().await
}

#[laravel::test]
async fn off_is_ok_and_shows_the_callback(_app: Application) {
    let found = check().await;

    assert_eq!(found.status, "ok");
    assert!(found.message.contains(CALLBACK), "{}", found.message);
}

#[laravel::test(app = incomplete)]
async fn a_missing_variable_has_its_name(_app: Application) {
    let found = check().await;

    assert_eq!(found.status, "warn");
    assert!(found.message.contains("OIDC_CLIENT_ID"), "{}", found.message);
    assert!(!found.message.contains("OIDC_ISSUER"), "{}", found.message);
    assert!(!format!("{found:?}").contains(SECRET));
}

#[laravel::test(app = shared_microsoft)]
async fn a_shared_microsoft_issuer_fails(_app: Application) {
    let found = check().await;

    assert_eq!(found.status, "fail");
    assert!(found.message.contains("tenant id"), "{}", found.message);
}

#[laravel::test(app = on)]
async fn the_document_gives_the_state(_app: Application) {
    let found = with_document(discovery(ISSUER)).await;
    assert_eq!(found.status, "ok");
    assert!(found.message.contains(ISSUER) && found.message.contains(CALLBACK));

    // The error names the issuer of the provider, so the operator can copy it.
    let found = with_document(discovery("https://id.example.com/")).await;
    assert_eq!(found.status, "fail");
    assert!(found.message.contains("https://id.example.com/."), "{}", found.message);

    let found = with_document(404).await;
    assert_eq!(found.status, "fail");

    let found = with_document(client::failed_connection()).await;
    assert_eq!(found.status, "warn");
    assert!(
        found
            .fix
            .contains("https://id.example.com/.well-known/openid-configuration")
    );

    let mut basic = discovery(ISSUER);
    basic["token_endpoint_auth_methods_supported"] = json!(["client_secret_basic"]);
    let found = with_document(basic).await;
    assert_eq!(found.status, "warn");
    assert!(found.fix.contains("client_secret_post"));
}
