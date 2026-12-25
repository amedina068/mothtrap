//! The hidden e2e commands and the demo pages they use. The commands run `migrate:fresh` in a child
//! process, so the tests check the guard and the parts the seed uses: the demo rows, the reset
//! token entry and the long login link.

use app::console::e2e;
use app::models::{Issue, User};
use app::services::login_link;
use app::support::{event_payload, utc};
use laravel::db;
use laravel::hash;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;

#[laravel::test]
async fn the_demo_issue_pages_render(app: Application) -> laravel::Result<()> {
    app.command_args(["demo", "--email=ana@example.com"])
        .await
        .assert_successful();
    let owner = User::query()
        .filter(User::email.eq("ana@example.com"))
        .first()
        .await?
        .expect("the demo owner");
    let issue = Issue::query().order_by(Issue::id).first().await?.expect("a demo issue");

    app.get(format!("/projects/{}/issues/{}", issue.project_id, issue.id))
        .acting_as(&owner)
        .await
        .assert_ok();

    Ok(())
}

/// The demo events pass the filter of the ingest, so the demo shows what the default rules do today:
/// an address stays, and a secret does not.
#[laravel::test]
async fn the_demo_events_obey_the_default_filter_rules(app: Application) -> laravel::Result<()> {
    app.command_args(["demo", "--email=ana@example.com"])
        .await
        .assert_successful();
    let issue = Issue::query()
        .filter(Issue::culprit.eq("App\\Http\\Controllers\\CheckoutController::pay"))
        .first()
        .await?
        .expect("the issue of the declined card");
    let row = db::query!("SELECT payload FROM events WHERE issue_id = {issue.id} ORDER BY id LIMIT 1")
        .select_as::<PayloadRow>()
        .await?
        .remove(0);
    let event = event_payload::decode(&row.payload).expect("a payload of the ingest");

    assert_eq!(event["request"]["data"]["email"], "ana@example.com");
    assert_eq!(event["user"]["email"], "ana@example.com");
    assert_eq!(event["request"]["data"]["note"], "Use card [Filtered] next time");
    for (part, key) in [
        (&event["request"]["data"], "password"),
        (&event["request"]["data"], "card_number"),
        (&event["request"]["headers"], "Authorization"),
        (&event["request"]["headers"], "Cookie"),
        (&event["contexts"]["billing"], "stripe_secret"),
        (&event["extra"], "client_secret"),
    ] {
        assert_eq!(part[key], "[Filtered]", "{key}");
    }
    let text = event_payload::json(&event.into());
    assert!(!text.contains("4111"), "{text}");
    assert!(!text.contains("demo-secret"), "{text}");

    Ok(())
}

/// The chart, "Last seen" and the counts of a demo issue tell the same story.
#[laravel::test]
async fn the_demo_counts_end_at_the_last_event(app: Application) -> laravel::Result<()> {
    app.command_args(["demo", "--email=ana@example.com"])
        .await
        .assert_successful();
    let rows = db::query!(
        "SELECT i.id AS id, i.times_seen AS times_seen, i.last_seen AS last_seen, MAX(c.hour) AS last_hour, \
         CAST(SUM(c.count) AS BIGINT) AS counted \
         FROM issues i JOIN issue_hourly_counts c ON c.issue_id = i.id \
         GROUP BY i.id, i.times_seen, i.last_seen ORDER BY i.last_seen DESC"
    )
    .select_as::<CountRow>()
    .await?;

    assert_eq!(rows.len(), 30);
    for row in &rows {
        assert_eq!(row.counted, row.times_seen, "issue {}", row.id);
        // The first 13 characters are the day and the hour.
        assert_eq!(
            row.last_hour.to_string()[..13],
            row.last_seen.to_string()[..13],
            "issue {}",
            row.id
        );
    }
    let age = utc::now().duration_since(rows[0].last_seen).as_secs();
    assert!((0..180).contains(&age), "the newest demo event is {age} seconds old");

    Ok(())
}

#[derive(db::FromRow)]
struct PayloadRow {
    payload: Vec<u8>,
}

#[derive(db::FromRow)]
struct CountRow {
    id: i64,
    times_seen: i64,
    last_seen: civil::DateTime,
    last_hour: civil::DateTime,
    counted: i64,
}

#[laravel::test]
async fn the_e2e_commands_refuse_to_run_without_the_e2e_variable(app: Application) -> laravel::Result<()> {
    app.command("e2e:seed").await.assert_failed();
    app.command("e2e:first-run fresh").await.assert_failed();

    Ok(())
}

#[laravel::test]
async fn the_reset_token_of_the_seed_resets_the_password(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { email: "rae@example.com" }).await?;
    let token = e2e::reset_token(&user).await?;

    app.post("/reset-password")
        .form([
            ("token", token.as_str()),
            ("email", "rae@example.com"),
            ("password", "new-password"),
            ("password_confirmation", "new-password"),
        ])
        .await
        .assert_valid(&[])
        .assert_redirect_to("/login");

    let user = User::find_or_fail(user.id).await?;
    assert!(hash::check("new-password", &user.password).await);

    Ok(())
}

#[laravel::test]
async fn a_long_login_link_works_after_the_default_time(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let url = login_link::create_for(&user, 180).await?;
    let path = url
        .strip_prefix("http://localhost")
        .expect("the link uses APP_URL")
        .to_owned();

    app.travel(60.minutes());

    app.get(&path)
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    Ok(())
}
