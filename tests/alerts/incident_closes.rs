//! The closes of the PagerDuty incidents that wait in `alert_incident_closes`: the start, the limits, the
//! failures and the end.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::alerts_support::{channel, fake_http, issue};
use crate::pagerduty::{Setup, events, open_incidents, pagerduty_channel, setup, waiting};
use app::actions::close_incidents::{self, BUDGET, PER_MINUTE, Progress, REQUEST_TIMEOUT};
use app::actions::{alert_incidents, purge_issues};
use app::alerts::message::AlertMessage;
use app::alerts::webhook_http::{FakeAnswer, WebhookHttp};
use app::console::start_waiting_closes;
use app::jobs::CloseIncidents;
use app::jobs::send_alert_notification::SendAlertNotification;
use app::models::{Issue, IssueStatus, Level, NotificationChannel};
use laravel::db::{self, values};
use laravel::queue;
use laravel::testing::prelude::*;
use serde_json::json;
use tokio::sync::Notify;

const US: &str = "events.pagerduty.com";
const WAITS: &str = "Mothtrap could not close an incident yet. It tries again each minute for 24 hours.";
const LOST: &str = "Mothtrap could not close an incident. If the incident is open, close it in PagerDuty.";

/// Adds waiting closes with the keys `<prefix>-0`, `<prefix>-1` and so on.
async fn add_closes(channel: &NotificationChannel, prefix: &str, count: usize) -> laravel::Result<()> {
    let now = app::support::utc::now();
    let rows: Vec<_> = (0..count)
        .map(|number| {
            values! {
                notification_channel_id: channel.id,
                dedup_key: format!("{prefix}-{number}"),
                created_at: now,
            }
        })
        .collect();
    db::table("alert_incident_closes").insert(rows).await?;

    Ok(())
}

/// An unresolved issue with an open incident.
async fn open_issue(s: &Setup, title: &str) -> laravel::Result<Issue> {
    let issue = issue(&s.project, title, Level::Error, IssueStatus::Unresolved).await?;
    alert_incidents::open(s.channel.id, issue.id)
        .await?
        .expect("an incident");

    Ok(issue)
}

/// The keys of the closes that PagerDuty got.
fn closed(http: &WebhookHttp) -> Vec<String> {
    events(http)
        .into_iter()
        .filter(|(action, _)| action == "resolve")
        .map(|(_, key)| key)
        .collect()
}

fn status(code: u16) -> FakeAnswer {
    FakeAnswer::Status(code, String::new())
}

// The alerts of the other channels.

/// The worker runs one job at a time, so the alert waits for the runs before it.
#[laravel::test]
async fn a_hang_with_100_closes_holds_an_alert_for_one_run(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let http = fake_http(&app);
    http.answer_from(US, FakeAnswer::AcceptedAfter(Arc::new(Notify::new())));
    let s = setup().await?;
    let url = json!({ "url": "https://hooks.slack.com/services/T/B/x" });
    let slack = channel(&s.organization, "slack", "Slack", url).await?;
    for number in 0..100 {
        let issue = open_issue(&s, &format!("I{number}")).await?;
        s.set_status(&issue, IssueStatus::Resolved).await?;
    }
    assert_eq!(waiting().await?.len(), 100);
    queue.assert_pushed_times::<CloseIncidents>(1);

    let start = Instant::now();
    assert_eq!(close_incidents::run().await?, Progress::Done);
    assert!(start.elapsed() < BUDGET + REQUEST_TIMEOUT, "{:?}", start.elapsed());
    assert_eq!(http.sent().len(), 1);

    app.job(SendAlertNotification {
        channel_id: slack.id,
        message: AlertMessage::test(&slack),
    })
    .await
    .assert_succeeded();
    assert_eq!(http.sent().len(), 2);

    // The next changes start runs that send nothing until the next minute.
    let start = Instant::now();
    for _ in 0..10 {
        assert_eq!(close_incidents::run().await?, Progress::Done);
    }
    assert!(start.elapsed() < REQUEST_TIMEOUT, "{:?}", start.elapsed());
    assert_eq!(http.sent().len(), 2);
    assert_eq!(waiting().await?.len(), 100);

    Ok(())
}

/// PagerDuty takes about 120 events of a key in a minute.
#[laravel::test]
async fn the_closes_of_a_key_leave_room_for_alerts(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;
    let same_key = pagerduty_channel(&s.organization, "Same key").await?;
    let limit = PER_MINUTE as usize;
    add_closes(&s.channel, "a", 50).await?;
    add_closes(&same_key, "b", 50).await?;

    close_incidents::run().await?;
    assert_eq!(http.sent().len(), limit);
    // The oldest closes go first, and the channels take turns.
    assert_eq!(closed(&http)[..4], ["a-0", "b-0", "a-1", "b-1"]);

    for runs in 2..=4 {
        app.travel(1.minutes());
        close_incidents::run().await?;
        assert_eq!(http.sent().len(), (limit * runs).min(100));
    }
    assert_eq!(waiting().await?.len(), 0);

    Ok(())
}

// The failures that end.

#[laravel::test]
async fn a_rate_limit_or_a_server_error_keeps_the_rows_for_a_later_run(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;

    for (answer, text) in [
        (status(429), "PagerDuty returned HTTP 429."),
        (status(503), "PagerDuty returned HTTP 503."),
        (FakeAnswer::ConnectionError, "PagerDuty did not answer in time,"),
    ] {
        add_closes(&s.channel, "k", 3).await?;
        let before = http.sent().len();
        http.answer(answer);

        app.job(CloseIncidents {}).await.assert_succeeded();
        assert_eq!(http.sent().len(), before + 1, "{text}");
        assert_eq!(waiting().await?, ["k-0", "k-1", "k-2"]);
        let error = s.stored().await?.last_error.unwrap_or_default();
        assert!(error.starts_with(&format!("{WAITS} {text}")), "{error}");

        http.answer(status(202));
        app.travel(1.minutes());
        start_waiting_closes().await?;
        assert_eq!(closed(&http)[before + 1..], ["k-0", "k-1", "k-2"]);
        assert_eq!(waiting().await?.len(), 0);
        assert_eq!(s.stored().await?.last_error, None);
        app.travel(1.minutes());
    }

    Ok(())
}

#[laravel::test]
async fn a_channel_that_fails_does_not_stop_the_other_channels(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    http.answer_from(US, status(503));
    let s = setup().await?;
    let unreadable = pagerduty_channel(&s.organization, "Old APP_KEY").await?;
    let id = unreadable.id;
    db::query!("UPDATE notification_channels SET config = 'x' WHERE id = {id}")
        .update()
        .await?;
    let config = json!({ "routing_key": "0123456789abcdef0123456789abcdef", "region": "eu" });
    let eu = channel(&s.organization, "pagerduty", "EU", config).await?;
    add_closes(&unreadable, "unreadable", 1).await?;
    add_closes(&s.channel, "us", 2).await?;
    add_closes(&eu, "eu", 2).await?;

    app.job(CloseIncidents {}).await.assert_succeeded();

    assert_eq!(closed(&http), ["us-0", "eu-0", "eu-1"]);
    assert_eq!(waiting().await?, ["unreadable-0", "us-0", "us-1"]);

    Ok(())
}

// The start.

fn database_queue_app() -> Application {
    app::testing::configure()
        .with_env("QUEUE_CONNECTION", "database")
        .create()
}

/// The queue refuses the job after the commit. The change is complete, and the schedule repairs the start.
#[laravel::test(app = database_queue_app)]
async fn the_schedule_repairs_a_lost_start(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;
    let resolved = open_issue(&s, "Resolved").await?;
    let deleted = open_issue(&s, "Deleted").await?;
    let jobs = async || db::table("jobs").count().await;

    // With no waiting close, the schedule queues nothing.
    start_waiting_closes().await?;
    assert_eq!(jobs().await?, 0);

    db::query!("ALTER TABLE jobs RENAME TO jobs_away").statement().await?;
    s.set_status(&resolved, IssueStatus::Resolved).await?;
    app.delete(format!("/projects/{}/issues/{}", s.project.id, deleted.id))
        .acting_as(&s.user)
        .json(json!({}))
        .await
        .assert_redirect();
    db::query!("ALTER TABLE jobs_away RENAME TO jobs").statement().await?;
    assert_eq!(open_incidents().await?, 0);
    assert_eq!(waiting().await?.len(), 2);

    start_waiting_closes().await?;
    start_waiting_closes().await?;
    assert_eq!(jobs().await?, 1);
    app.job(CloseIncidents {}).await.assert_succeeded();
    assert_eq!(closed(&http).len(), 2);
    assert_eq!(waiting().await?.len(), 0);

    Ok(())
}

/// The queue loses the job, for example because an operator cleared it.
#[laravel::test]
async fn the_schedule_repairs_a_lost_job(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    alert_incidents::close_unless_open(s.channel.id, "k").await?;
    queue.assert_pushed_times::<CloseIncidents>(1);

    app.travel(61.seconds());
    start_waiting_closes().await?;
    queue.assert_pushed_times::<CloseIncidents>(2);

    Ok(())
}

#[laravel::test]
async fn the_purge_of_an_issue_keeps_its_waiting_close(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    http.answer(status(503));
    let s = setup().await?;
    let issue = open_issue(&s, "Boom").await?;

    // The sync queue runs the close, which fails, and the purge.
    app.delete(format!("/projects/{}/issues/{}", s.project.id, issue.id))
        .acting_as(&s.user)
        .json(json!({}))
        .await
        .assert_redirect();
    purge_issues::purge("chain", 500, Duration::MAX).await?;
    assert!(Issue::find(issue.id).await?.is_none());
    let keys = waiting().await?;
    assert_eq!(keys.len(), 1);

    http.answer(status(202));
    app.travel(1.minutes());
    start_waiting_closes().await?;
    assert_eq!(closed(&http).last(), keys.last());
    assert_eq!(waiting().await?.len(), 0);

    Ok(())
}

// The end of a close that cannot go out.

#[laravel::test]
async fn a_refused_close_goes_away_with_a_text(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    http.answer(status(400));
    let s = setup().await?;
    add_closes(&s.channel, "refused", 1).await?;

    app.job(CloseIncidents {}).await.assert_succeeded();
    assert_eq!(waiting().await?.len(), 0);
    let error = s.stored().await?.last_error;
    let text = error.clone().unwrap_or_default();
    assert!(
        text.starts_with(&format!("{LOST} PagerDuty refused the event (HTTP 400).")),
        "{text}"
    );

    // A later close does not hide the lost one.
    http.answer(status(503));
    add_closes(&s.channel, "next", 1).await?;
    app.job(CloseIncidents {}).await.assert_succeeded();
    assert_eq!(s.stored().await?.last_error, error);
    http.answer(status(202));
    app.travel(1.minutes());
    app.job(CloseIncidents {}).await.assert_succeeded();
    assert_eq!(waiting().await?.len(), 0);
    assert_eq!(s.stored().await?.last_error, error);

    Ok(())
}

#[laravel::test]
async fn a_close_with_24_hours_of_failures_goes_away_with_a_text(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    http.answer(status(503));
    let s = setup().await?;
    add_closes(&s.channel, "old", 2).await?;
    app.job(CloseIncidents {}).await.assert_succeeded();
    app.travel(23.hours());
    add_closes(&s.channel, "young", 1).await?;
    app.job(CloseIncidents {}).await.assert_succeeded();
    assert_eq!(waiting().await?.len(), 3);

    app.travel(2.hours());
    app.job(CloseIncidents {}).await.assert_succeeded();

    // One request failed, and the two old closes went away.
    assert_eq!(closed(&http), ["old-0", "old-0", "old-0"]);
    assert_eq!(waiting().await?, ["young-0"]);
    let error = s.stored().await?.last_error.unwrap_or_default();
    assert!(
        error.starts_with(&format!("{LOST} PagerDuty returned HTTP 503.")),
        "{error}"
    );

    Ok(())
}

/// The server was off, so Mothtrap did not try these closes before.
#[laravel::test]
async fn an_old_close_stays_after_its_first_failure(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    http.answer(status(429));
    let s = setup().await?;
    add_closes(&s.channel, "old", 2).await?;
    app.travel(72.hours());

    start_waiting_closes().await?;
    assert_eq!(waiting().await?, ["old-0", "old-1"]);
    let error = s.stored().await?.last_error.unwrap_or_default();
    assert!(error.starts_with(WAITS), "{error}");

    http.answer(status(202));
    app.travel(1.minutes());
    start_waiting_closes().await?;
    assert_eq!(closed(&http), ["old-0", "old-0", "old-1"]);
    assert_eq!(waiting().await?.len(), 0);
    assert_eq!(s.stored().await?.last_error, None);

    Ok(())
}

/// PagerDuty took a close, so the next failure is the start of a new problem.
#[laravel::test]
async fn a_success_starts_the_24_hours_again(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    http.answer(status(503));
    let s = setup().await?;
    let more = PER_MINUTE as usize + 1;
    add_closes(&s.channel, "k", more).await?;
    app.job(CloseIncidents {}).await.assert_succeeded();

    // The limit of a minute leaves one close.
    app.travel(23.hours());
    http.answer(status(202));
    app.job(CloseIncidents {}).await.assert_succeeded();
    let last = format!("k-{}", more - 1);
    assert_eq!(waiting().await?, std::slice::from_ref(&last));

    app.travel(2.hours());
    http.answer(status(503));
    app.job(CloseIncidents {}).await.assert_succeeded();
    assert_eq!(waiting().await?, [last]);

    app.travel(25.hours());
    app.job(CloseIncidents {}).await.assert_succeeded();
    assert_eq!(waiting().await?.len(), 0);

    Ok(())
}

/// A usual close does not write the start of the failures.
#[laravel::test]
async fn a_close_with_no_failure_writes_no_mark(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let s = setup().await?;
    add_closes(&s.channel, "k", 3).await?;
    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = Arc::clone(&log);
    db::listen(move |query| sink.lock().unwrap().push(query.sql.to_lowercase()));

    app.job(CloseIncidents {}).await.assert_succeeded();

    assert_eq!(waiting().await?.len(), 0);
    let queries = log.lock().unwrap();
    assert!(
        !queries
            .iter()
            .any(|sql| sql.starts_with("update alert_incident_closes"))
    );

    Ok(())
}

/// An old close still goes out when PagerDuty takes it.
#[laravel::test]
async fn an_old_close_goes_out_after_a_long_stop_of_the_server(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;
    add_closes(&s.channel, "old", 1).await?;
    app.travel(72.hours());

    start_waiting_closes().await?;

    assert_eq!(closed(&http), ["old-0"]);
    assert_eq!(s.stored().await?.last_error, None);

    Ok(())
}

// The second close after a send.

#[laravel::test]
async fn a_close_after_a_send_never_ends_a_live_incident(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;
    let key = alert_incidents::open(s.channel.id, s.issue.id)
        .await?
        .expect("an incident");

    alert_incidents::close_unless_open(s.channel.id, &key).await?;
    assert!(http.sent().is_empty());
    assert_eq!(waiting().await?.len(), 0);

    // Nobody knows if the incident is open, so the alert fails and the job tries it again.
    db::query!("ALTER TABLE alert_incident_closes RENAME TO closes_away")
        .statement()
        .await?;
    app.job(s.alert("issue.new")).await.assert_failed();
    db::query!("ALTER TABLE closes_away RENAME TO alert_incident_closes")
        .statement()
        .await?;
    assert_eq!(open_incidents().await?, 1);
    app.job(s.alert("issue.new")).await.assert_succeeded();
    assert_eq!(events(&http), vec![("trigger".to_owned(), key); 2]);

    Ok(())
}
