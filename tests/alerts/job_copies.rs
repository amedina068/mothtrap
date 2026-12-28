//! Two copies of one alert job. On Postgres, a lost connection can write a job two times, because the
//! framework runs the insert again. Both rows then have the payload and the id of one job.

use app::alerts::message::AlertMessage;
use app::alerts::webhook_http::FakeAnswer;
use app::jobs::send_alert_notification::SendAlertNotification;
use app::models::Role;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;

use crate::alerts_support::{channel, fake_http, workspace};

fn database_queue_app() -> Application {
    app::testing::configure()
        .with_envs([("QUEUE_CONNECTION", "database"), ("CACHE_STORE", "database")])
        .create()
}

async fn queue_an_alert_with_a_copy() -> laravel::Result<()> {
    let (_, _, organization) = workspace(Role::Admin).await?;
    let url = json!({ "url": "https://hooks.slack.com/services/T/B/x" });
    let slack = channel(&organization, "slack", "Slack", url).await?;
    SendAlertNotification {
        channel_id: slack.id,
        message: AlertMessage::test(&slack),
    }
    .dispatch()
    .await?;
    db::query!(
        "INSERT INTO jobs (queue, payload, attempts, reserved_at, available_at, created_at) \
         SELECT queue, payload, attempts, reserved_at, available_at, created_at FROM jobs"
    )
    .insert()
    .await?;
    assert_eq!(jobs().await?, 2);

    Ok(())
}

async fn jobs() -> laravel::Result<i64> {
    Ok(db::query!("SELECT COUNT(*) FROM jobs").scalar().await?.unwrap_or(0))
}

#[laravel::test(app = database_queue_app)]
async fn two_copies_of_one_job_send_one_alert(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    queue_an_alert_with_a_copy().await?;

    app.command("queue:work --stop-when-empty").await.assert_successful();

    assert_eq!(http.sent().len(), 1);
    assert_eq!(jobs().await?, 0);

    Ok(())
}

/// A failed send gives its claim back, so the next copy, the next try or `queue:retry` sends the alert.
#[laravel::test(app = database_queue_app)]
async fn a_failed_send_does_not_stop_the_other_copy(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    http.answer(FakeAnswer::Status(503, String::new()));
    queue_an_alert_with_a_copy().await?;

    app.command("queue:work --max-jobs=2 --stop-when-empty")
        .await
        .assert_successful();

    assert_eq!(http.sent().len(), 2);

    Ok(())
}
