//! A rollbar-laravel item, in the shape of rollbar-php 4.2.1, through the ingest and the issue
//! page. From the dogfood report of 2026-12-15 (m4 to m8):
//!
//! - m4: the paths are relative to `server.root`. `abs_path` keeps the path of the SDK.
//! - m5: a `manual` telemetry item shows its `body.message`.
//! - m6: each frame has the name of the function that holds its line.
//! - m7: the Rollbar level `critical` stays `critical`, and the level filter finds it.
//! - m8: the Laravel version comes from `framework`.
//!
//! The fingerprint does not change: the events of an issue of v0.3.1 still join it.

use crate::ingest_support::{ROLLBAR_SERVER, TestApp, fixture, post_with};
use app::models::{OrganizationUser, Role, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// The fingerprint that v0.3.1 wrote for this item. v0.3.1 also wrote the culprit
/// `/var/www/shop/app/Services/Payments.php` and the level `fatal`. A change of the fingerprint
/// splits the issues of the rollbar-php apps that exist.
const V0_3_1_FINGERPRINT: &str = "ebe1f5f26daec0ec2a913038c50d8308c18fd3b5382d36c4155e1cf0438097a0";

async fn ingest_item(app: &mut TestApp) -> Value {
    let item = fixture("raw/rollbar-laravel-critical.json");
    let answer = app
        .send(post_with(
            "/api/1/item/",
            &[
                ("content-type", "application/json"),
                ("x-rollbar-access-token", ROLLBAR_SERVER),
            ],
            item,
        ))
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    app.process().await;

    let event_id = app
        .text("SELECT CAST(event_id AS TEXT) FROM events")
        .await
        .expect("one event");
    app.payload(&event_id).await
}

#[laravel::test]
async fn a_rollbar_laravel_item_shows_relative_paths_and_the_function_of_each_line(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let payload = ingest_item(&mut app).await;
    let frames = payload["exception"]["values"][0]["stacktrace"]["frames"]
        .as_array()
        .expect("the frames");

    let functions: Vec<&Value> = frames.iter().map(|frame| &frame["function"]).collect();
    assert_eq!(
        functions,
        [
            &Value::Null,
            &json!("Illuminate\\Foundation\\Http\\Kernel::handle"),
            &json!("Illuminate\\Routing\\ControllerDispatcher::dispatch"),
            &json!("App\\Http\\Controllers\\CheckoutController::store"),
            &json!("App\\Services\\Payments::charge"),
        ]
    );
    assert_eq!(frames[4]["filename"], "app/Services/Payments.php");
    assert_eq!(frames[4]["abs_path"], "/var/www/shop/app/Services/Payments.php");
    assert_eq!(frames[0]["filename"], "public/index.php");
    assert_eq!(frames[1]["in_app"], false);
    assert_eq!(frames[4]["in_app"], true);

    assert_eq!(
        app.text("SELECT culprit FROM issues").await.as_deref(),
        Some("App\\Services\\Payments::charge")
    );
}

#[laravel::test]
async fn the_frame_names_do_not_change_the_fingerprint(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    ingest_item(&mut app).await;

    assert_eq!(
        app.text("SELECT fingerprint FROM issues").await.as_deref(),
        Some(V0_3_1_FINGERPRINT)
    );
}

#[laravel::test]
async fn a_manual_telemetry_item_shows_its_message(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let payload = ingest_item(&mut app).await;
    let crumbs = payload["breadcrumbs"].as_array().expect("the breadcrumbs");

    assert_eq!(crumbs[0]["message"], "Checkout started");
    assert_eq!(crumbs[1]["category"], "manual");
    assert_eq!(crumbs[1]["message"], "Payment provider answered in 4200 ms");
    assert_eq!(crumbs[1]["level"], "warning");
}

#[laravel::test]
async fn the_critical_level_stays_critical_and_the_filter_finds_it(laravel: Application) -> laravel::Result<()> {
    let mut app = TestApp::new(&laravel).await;
    let payload = ingest_item(&mut app).await;
    assert_eq!(payload["level"], "critical");
    assert_eq!(app.text("SELECT level FROM issues").await.as_deref(), Some("critical"));

    let user = User::factory().create().await?;
    create!(OrganizationUser {
        organization_id: app::models::OrganizationId::new(1),
        user_id: user.id,
        role: Role::Member,
    })
    .await?;

    let rows = |query: &'static str| {
        let user = user.clone();
        let laravel = laravel.clone();
        async move {
            laravel
                .get(format!("/projects/1/issues?{query}"))
                .acting_as(&user)
                .await
                .assert_inertia()
                .prop("issues.data")
                .and_then(|rows| rows.as_array().cloned())
                .unwrap_or_default()
                .len()
        }
    };
    assert_eq!(rows("level=critical").await, 1);
    assert_eq!(rows("level=fatal").await, 0);

    Ok(())
}

#[laravel::test]
async fn the_laravel_version_comes_from_the_framework_field(laravel: Application) -> laravel::Result<()> {
    let mut app = TestApp::new(&laravel).await;
    ingest_item(&mut app).await;
    let issue_id = app.count("SELECT id FROM issues").await;

    let user = User::factory().create().await?;
    create!(OrganizationUser {
        organization_id: app::models::OrganizationId::new(1),
        user_id: user.id,
        role: Role::Member,
    })
    .await?;

    laravel
        .get(format!("/projects/1/issues/{issue_id}"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("detail.laravel.versions.laravel", "12.70.2")
        .equals("detail.laravel.versions.sdk", "rollbar-php 4.2.1");

    Ok(())
}
