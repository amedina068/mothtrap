//! The webhook of the GitHub App (slice G3): the signature, the deduplication, the body limit and
//! the `ping`, `installation`, `installation_repositories` and `repository` events. Slice G6 (the
//! `push` and `pull_request` events) has its tests in `resolve_by_webhook.rs`.

mod github_support;
mod support;

use app::models::{GithubApp, ProjectRepository, Role};
use github_support::*;
use laravel::db::{self, col};
use laravel::testing::prelude::*;
use support::workspace;

const URL: &str = "/api/integrations/github/webhook";

async fn deliveries() -> laravel::Result<u64> {
    db::table("github_webhook_deliveries").count().await
}

#[laravel::test]
async fn a_signed_ping_gets_200_and_a_bad_signature_gets_401(app: Application) -> laravel::Result<()> {
    let github = github_app().await?;
    let ping = json!({ "zen": "Keep it logically awesome.", "hook_id": 1 });

    deliver(&app, "ping", "d-ping-1", &ping).await.assert_ok();
    let github = github.fresh().await?.expect("the app exists");
    assert!(github.webhook_active);
    assert!(github.last_webhook_at.is_some());

    let body = ping.to_string();
    app.post(URL)
        .header("x-github-event", "ping")
        .header("x-github-delivery", "d-ping-2")
        .header(
            "x-hub-signature-256",
            app::integrations::github::webhook::sign("wrong-secret", body.as_bytes()),
        )
        .body(body.clone())
        .await
        .assert_unauthorized();
    app.post(URL)
        .header("x-github-event", "ping")
        .header("x-github-delivery", "d-ping-3")
        .body(body)
        .await
        .assert_unauthorized();
    assert_eq!(deliveries().await?, 1, "an unsigned delivery writes nothing");

    Ok(())
}

#[laravel::test]
async fn a_second_delivery_with_the_same_id_does_nothing(app: Application) -> laravel::Result<()> {
    let github = github_app().await?;
    let (_, organization, _) = workspace(Role::Owner).await?;
    let installation = installation(&github, &organization).await?;
    let deleted = json!({ "action": "deleted", "installation": { "id": INSTALLATION_ID } });

    deliver(&app, "installation", "d-1", &deleted).await.assert_ok();
    let removed_at = installation.fresh().await?.unwrap().removed_at;
    assert!(removed_at.is_some(), "installation.deleted sets removed_at");

    // The replay of the first delivery changes nothing.
    deliver(&app, "installation", "d-1", &deleted)
        .await
        .assert_ok()
        .assert_json_path("message", "duplicate");
    assert_eq!(deliveries().await?, 1);
    assert_eq!(installation.fresh().await?.unwrap().removed_at, removed_at);

    Ok(())
}

#[laravel::test]
async fn a_body_of_3_mib_gets_413(app: Application) -> laravel::Result<()> {
    github_app().await?;
    let body = format!(r#"{{"zen":"{}"}}"#, "x".repeat(3 * 1024 * 1024));

    let response = app
        .post(URL)
        .header("x-github-event", "ping")
        .header("x-github-delivery", "d-big")
        .header(
            "x-hub-signature-256",
            app::integrations::github::webhook::sign(WEBHOOK_SECRET, body.as_bytes()),
        )
        .body(body)
        .await;

    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(deliveries().await?, 0);

    Ok(())
}

#[laravel::test]
async fn one_address_gets_600_requests_each_minute(app: Application) -> laravel::Result<()> {
    github_app().await?;
    // A frozen clock gives the bucket no attempt back during the loop.
    app.freeze_time();
    let sender: std::net::IpAddr = "203.0.113.9".parse().expect("an address");
    let unsigned = |delivery: String| {
        app.post(URL)
            .with_ip(sender)
            .header("x-github-event", "ping")
            .header("x-github-delivery", delivery)
            .body("{}")
    };

    for attempt in 0..app::routes::integrations::GITHUB_WEBHOOK_PER_MINUTE {
        let response = unsigned(format!("d-flood-{attempt}")).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "attempt {attempt}");
    }

    unsigned("d-flood-over".to_owned())
        .await
        .assert_status(429)
        .assert_header_present("retry-after");

    // Another address still gets a signed delivery through.
    deliver(&app, "ping", "d-other-address", &json!({ "zen": "ok" }))
        .await
        .assert_ok();

    // After one minute, the address can send again.
    app.travel(61.seconds());
    let response = unsigned("d-flood-later".to_owned()).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    Ok(())
}

#[laravel::test]
async fn suspend_and_unsuspend_change_the_installation(app: Application) -> laravel::Result<()> {
    let github = github_app().await?;
    let (_, organization, _) = workspace(Role::Owner).await?;
    let installation = installation(&github, &organization).await?;
    let payload = |action: &str| json!({ "action": action, "installation": { "id": INSTALLATION_ID } });

    deliver(&app, "installation", "d-s", &payload("suspend"))
        .await
        .assert_ok();
    assert!(installation.fresh().await?.unwrap().suspended_at.is_some());
    deliver(&app, "installation", "d-u", &payload("unsuspend"))
        .await
        .assert_ok();
    assert!(installation.fresh().await?.unwrap().suspended_at.is_none());

    Ok(())
}

#[laravel::test]
async fn an_unclaimed_installation_gets_202_and_no_change(app: Application) -> laravel::Result<()> {
    github_app().await?;
    let payload = json!({ "action": "deleted", "installation": { "id": 31337 } });

    let response = deliver(&app, "installation", "d-unclaimed", &payload).await;

    assert_eq!(response.status(), StatusCode::ACCEPTED);
    response.assert_json_path("message", "unclaimed");

    Ok(())
}

#[laravel::test]
async fn removed_repositories_lose_their_access_and_added_ones_get_it_back(app: Application) -> laravel::Result<()> {
    let github = github_app().await?;
    let (_, organization, project) = workspace(Role::Owner).await?;
    let installation = installation(&github, &organization).await?;
    let link = linked_repository(&project, Some(&installation)).await?;
    // A link of another organization with the same repository id and no installation of its own.
    let (_, _, other_project) = workspace(Role::Owner).await?;
    let other = linked_repository(&other_project, None).await?;
    let payload = |action: &str, key: &str| {
        json!({
            "action": action,
            "installation": { "id": INSTALLATION_ID },
            "repository_selection": "selected",
            key: [{ "id": REPOSITORY_ID, "name": "shop", "full_name": "acme/shop" }],
        })
    };

    deliver(
        &app,
        "installation_repositories",
        "d-r",
        &payload("removed", "repositories_removed"),
    )
    .await
    .assert_ok();
    assert!(link.fresh().await?.unwrap().access_lost_at.is_some());
    assert!(other.fresh().await?.unwrap().access_lost_at.is_none());

    deliver(
        &app,
        "installation_repositories",
        "d-a",
        &payload("added", "repositories_added"),
    )
    .await
    .assert_ok();
    assert!(link.fresh().await?.unwrap().access_lost_at.is_none());

    Ok(())
}

#[laravel::test]
async fn a_renamed_repository_updates_the_link(app: Application) -> laravel::Result<()> {
    let github = github_app().await?;
    let (_, organization, project) = workspace(Role::Owner).await?;
    let installation = installation(&github, &organization).await?;
    let link = linked_repository(&project, Some(&installation)).await?;
    let (_, _, other_project) = workspace(Role::Owner).await?;
    let other = linked_repository(&other_project, None).await?;
    let renamed = json!({
        "action": "renamed",
        "installation": { "id": INSTALLATION_ID },
        "repository": { "id": REPOSITORY_ID, "name": "storefront", "owner": { "login": "acme-inc" } },
        "changes": { "repository": { "name": { "from": "shop" } } },
    });

    deliver(&app, "repository", "d-rename", &renamed).await.assert_ok();

    let link: ProjectRepository = link.fresh().await?.unwrap();
    assert_eq!((link.owner.as_str(), link.name.as_str()), ("acme-inc", "storefront"));
    let other = other.fresh().await?.unwrap();
    assert_eq!(other.name, "shop", "a link of another installation does not change");

    Ok(())
}

#[laravel::test]
async fn a_push_with_no_fix_reference_is_accepted_and_ignored(app: Application) -> laravel::Result<()> {
    let github = github_app().await?;
    let (_, organization, _) = workspace(Role::Admin).await?;
    installation(&github, &organization).await?;
    let push = json!({ "ref": "refs/heads/main", "installation": { "id": INSTALLATION_ID } });

    let response = deliver(&app, "push", "d-push", &push).await;

    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let result: Option<String> = db::table("github_webhook_deliveries")
        .filter(col("delivery_id").eq("d-push"))
        .value("result")
        .await?;
    assert_eq!(result.as_deref(), Some("ignored"));
    assert!(
        github
            .fresh()
            .await?
            .is_some_and(|github: GithubApp| github.webhook_active)
    );

    Ok(())
}
