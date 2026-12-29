//! Two copies of one alert job. On Postgres, a lost connection can write a job two times, because the
//! framework runs the insert again. Both rows then have the payload and the id of one job.

use std::sync::Arc;
use std::time::Duration;

use app::alerts::message::AlertMessage;
use app::alerts::webhook_http::FakeAnswer;
use app::jobs::send_alert_notification::SendAlertNotification;
use app::models::Role;
use laravel::db;
use laravel::queue::JobId;
use laravel::testing::prelude::*;
use serde_json::json;
use tokio::sync::Notify;

use crate::alerts_support::{channel, fake_http, workspace};

fn database_queue_app() -> Application {
    app::testing::configure()
        .with_envs([("QUEUE_CONNECTION", "database"), ("CACHE_STORE", "database")])
        .create()
}

async fn queue_an_alert() -> laravel::Result<JobId> {
    let (_, _, organization) = workspace(Role::Admin).await?;
    let url = json!({ "url": "https://hooks.slack.com/services/T/B/x" });
    let slack = channel(&organization, "slack", "Slack", url).await?;
    let id = SendAlertNotification {
        channel_id: slack.id,
        message: AlertMessage::test(&slack),
    }
    .dispatch()
    .await?;

    Ok(id.expect("the job is in the queue"))
}

async fn queue_an_alert_with_a_copy() -> laravel::Result<()> {
    queue_an_alert().await?;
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

/// Only a sent alert leaves a mark, so a failed send does not stop the next copy.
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

/// The process stops while the request is on its way, so the attempt has no result. `queue:retry`
/// keeps the id of the job and starts at the first attempt again. The alert must go out.
#[laravel::test(app = database_queue_app)]
async fn a_retry_after_a_stop_during_the_send_sends_the_alert(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    http.answer(FakeAnswer::AcceptedAfter(Arc::new(Notify::new())));
    let id = queue_an_alert().await?;

    let request_is_out = async {
        while http.sent().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::select! {
        _ = app.command("queue:work --max-jobs=1") => panic!("the send has no answer, so the worker cannot end"),
        () = request_is_out => {}
    }

    // The queue puts the job in the failed jobs when it has no more tries.
    let id = id.to_string();
    db::query!(
        "INSERT INTO failed_jobs (job_id, connection, queue, payload, error, failed_at) \
         SELECT {id}, 'database', queue, payload, 'stopped', created_at FROM jobs"
    )
    .insert()
    .await?;
    db::query!("DELETE FROM jobs").delete().await?;

    http.answer(FakeAnswer::default());
    app.command("queue:retry all").await.assert_successful();
    app.command("queue:work --stop-when-empty").await.assert_successful();

    assert_eq!(http.sent().len(), 2);
    assert_eq!(jobs().await?, 0);

    Ok(())
}

/// The mark only prevents a double alert. A cache that fails must not stop an alert.
#[laravel::test(app = database_queue_app)]
async fn a_cache_that_fails_does_not_stop_the_alert(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    queue_an_alert().await?;
    db::query!("ALTER TABLE cache RENAME TO cache_gone").statement().await?;

    app.command("queue:work --max-jobs=1 --stop-when-empty")
        .await
        .assert_successful();

    assert_eq!(http.sent().len(), 1);
    assert_eq!(jobs().await?, 0);

    Ok(())
}
