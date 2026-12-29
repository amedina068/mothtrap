//! The `sso` check of `doctor`.

use app::models::{Role, User};
use app::services::instance_doctor::{self, Check};
use laravel::http::client;
use laravel::testing::prelude::*;

use crate::provider::{ISSUER, SECRET, discovery, identity, member, on, organization, with};

const CALLBACK: &str = "http://localhost/auth/oidc/callback";

fn incomplete() -> Application {
    app::testing::configure()
        .with_envs([("OIDC_ISSUER", ISSUER), ("OIDC_CLIENT_SECRET", SECRET)])
        .create()
}

fn shared_microsoft() -> Application {
    with(&[("OIDC_ISSUER", "https://login.microsoftonline.com/common/v2.0")])
}

/// `docker restart` keeps the old variables, so each text gives the two commands that work.
fn assert_new_container(found: &Check) {
    for part in [
        "install.sh",
        "--env-file",
        "docker compose -f docker-compose.image.yml up -d",
        "docker compose up -d",
    ] {
        assert!(found.fix.contains(part), "{}", found.fix);
    }
    assert!(!found.fix.contains("restart Mothtrap"), "{}", found.fix);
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
    assert_new_container(&found);
    assert!(!found.message.contains("OIDC_ISSUER"), "{}", found.message);
    assert!(!format!("{found:?}").contains(SECRET));
}

#[laravel::test(app = shared_microsoft)]
async fn a_shared_microsoft_issuer_fails(_app: Application) {
    let found = check().await;

    assert_eq!(found.status, "fail");
    assert!(found.message.contains("tenant id"), "{}", found.message);
    assert_new_container(&found);
}

#[laravel::test(app = on)]
async fn the_document_gives_the_state(_app: Application) {
    let found = with_document(discovery(ISSUER)).await;
    assert_eq!(found.status, "ok");
    assert!(found.message.contains(ISSUER) && found.message.contains(CALLBACK));
    assert!(
        found
            .message
            .contains("does not test the client ID or the client secret"),
        "{}",
        found.message
    );

    // The error names the issuer of the provider, so the operator can copy it.
    let found = with_document(discovery("https://id.example.com/")).await;
    assert_eq!(found.status, "fail");
    assert!(found.message.contains("https://id.example.com/."), "{}", found.message);
    assert_new_container(&found);

    // The operator forgot a part of the path. No document has the correct value.
    for wrong_path in [client::response().status(404), client::response().body("<html>")] {
        let found = with_document(wrong_path).await;
        assert_eq!(found.status, "fail");
        assert!(found.fix.contains("docs/sso.md"), "{}", found.fix);
        assert!(!found.fix.contains("exact value"), "{}", found.fix);
        assert_new_container(&found);
    }

    let found = with_document(client::failed_connection()).await;
    assert_eq!(found.status, "warn");
    assert!(
        found
            .fix
            .contains("https://id.example.com/.well-known/openid-configuration")
    );

    for (methods, status) in [
        (json!(["client_secret_basic"]), "ok"),
        (json!(["client_secret_post"]), "ok"),
        (json!(["private_key_jwt"]), "warn"),
    ] {
        let mut document = discovery(ISSUER);
        document["token_endpoint_auth_methods_supported"] = methods;
        assert_eq!(with_document(document).await.status, status);
    }
}

/// The first login of these members cannot link, so the operator must know them before.
#[laravel::test(app = on)]
async fn members_with_no_verified_email_have_a_number(_app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let mut people = Vec::new();
    for email in ["a@example.com", "b@example.com", "c@example.com", "d@example.com"] {
        people.push(member(&organization, email, Role::Member).await?);
    }
    // C knows the way already, and D is the instance owner, who can use the password.
    identity(&people[2], "c-1").await?;
    User::query()
        .filter(User::id.eq(people[3].id))
        .update()
        .is_owner(true)
        .await?;
    assert_eq!(with_document(discovery(ISSUER)).await.status, "ok");

    User::query()
        .update()
        .email_verified_at(None::<laravel::time::Timestamp>)
        .await?;

    let found = with_document(discovery(ISSUER)).await;
    assert_eq!(found.status, "warn");
    assert!(found.message.contains("2 members"), "{}", found.message);
    assert!(found.fix.contains("mothtrap user:sso"), "{}", found.fix);
    assert!(
        found
            .fix
            .starts_with("First make sure that each account belongs to the person with its email"),
        "{}",
        found.fix
    );
    assert!(found.fix.contains("mothtrap user:list"), "{}", found.fix);

    Ok(())
}
