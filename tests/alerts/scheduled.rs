//! The scheduled tasks: the event retention, the unmute job and the heartbeats. A port of
//! `tests/Feature/Commands/PruneEventsCommandTest.php` and of the unmute test of
//! `AlertDispatcherTest.php`.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::alerts_support::{issue, signal, workspace};
use app::actions::prune_events::BATCH;
use app::jobs::record_queue_heartbeat::RecordQueueHeartbeat;
use app::models::{Issue, IssueActivity, IssueStatus, Level, Project, Role, SignalKind};
use app::queries::issue_list;
use app::queries::issue_search::IssueFilters;
use app::services::heartbeats;
use app::support::utc;
use laravel::db::{self, Driver};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, civil, tz};
use serde_json::{Value, json};

/// An event with `received_at` in the ingest format, `days` days ago.
async fn old_event(issue: &Issue, days: i64) -> laravel::Result<i64> {
    let received: civil::DateTime = tz::Offset::UTC.to_datetime(Timestamp::from_second(
        laravel::now().timestamp().as_second() - days * 86_400,
    )?);
    let event_id = laravel::str::uuid();
    let project_id = issue.project_id;
    let issue_id = issue.id;
    let payload = b"x".to_vec();
    let level = "error";

    let id = db::query!(
        "INSERT INTO events (project_id, issue_id, event_id, received_at, level, payload, payload_size) \
         VALUES ({project_id}, {issue_id}, {event_id}, {received}, {level}, {payload}, 1) RETURNING id"
    )
    .insert_returning_id()
    .await?
    .expect("the event id");

    Ok(id)
}

async fn count(table: &str) -> i64 {
    db::table(table).count().await.unwrap() as i64
}

async fn retention(project: &Project, days: i16) -> laravel::Result<Project> {
    let mut project = project.clone();
    update!(project {
        event_retention_days: days
    })
    .await?;

    Ok(project)
}

async fn prune_json(app: &Application) -> Value {
    let run = app.command("events:prune --json").await;
    run.assert_successful();
    let output: Value = serde_json::from_str(run.output()).unwrap();
    assert_eq!(output["command"], "events:prune");

    output["data"].clone()
}

#[laravel::test]
async fn it_deletes_the_old_events_of_each_project_and_keeps_the_issues(app: Application) -> laravel::Result<()> {
    let (_, short, organization) = workspace(Role::Owner).await?;
    let short = retention(&short, 7).await?;
    let long = app::actions::create_project::create_project(&organization, "Long", None).await?;
    let issue = issue(&short, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    let old = old_event(&issue, 8).await?;
    let issue_id = issue.id;
    let project_id = short.id;
    db::query!(
        "INSERT INTO event_tags (event_id, project_id, issue_id, key, value) VALUES ({old}, {project_id}, {issue_id}, 'browser', 'Firefox')"
    )
    .insert()
    .await?;
    let recent = old_event(&issue, 6).await?;
    let hour: civil::DateTime = tz::Offset::UTC.to_datetime(Timestamp::from_second(
        (laravel::now().timestamp().as_second() - 8 * 86_400) / 3600 * 3600,
    )?);
    db::query!("INSERT INTO issue_hourly_counts (issue_id, project_id, hour, count) VALUES ({issue_id}, {project_id}, {hour}, 3)")
        .insert()
        .await?;
    let long_issue = crate::alerts_support::issue(&long, "Kept", Level::Error, IssueStatus::Unresolved).await?;
    let kept = old_event(&long_issue, 30).await?;

    let data = prune_json(&app).await;

    assert_eq!(data["deleted_events"], 1);
    assert_eq!(
        data["projects"],
        json!([{ "id": short.id, "name": "Checkout", "deleted": 1, "retention_days": 7 }])
    );

    let remaining: Vec<i64> = db::query!("SELECT id FROM events ORDER BY id")
        .select_as::<i64>()
        .await?;
    assert_eq!(remaining, [recent, kept]);
    assert_eq!(count("event_tags").await, 0);
    assert_eq!(issue.fresh().await?.unwrap().times_seen, 3);
    assert_eq!(count("issue_hourly_counts").await, 1);

    Ok(())
}

/// A pair of an issue stays for the retention of the project after its newest event.
#[laravel::test]
async fn it_deletes_the_browsers_that_no_event_has_now(app: Application) -> laravel::Result<()> {
    let (_, short, organization) = workspace(Role::Owner).await?;
    let short = retention(&short, 7).await?;
    let long = app::actions::create_project::create_project(&organization, "Long", None).await?;
    let ago = |days: i64| -> civil::DateTime {
        let time = Timestamp::from_second(laravel::now().timestamp().as_second() - days * 86_400).unwrap();
        tz::Offset::UTC
            .to_datetime(time)
            .date()
            .to_datetime(civil::Time::midnight())
    };
    for project in [&short, &long] {
        let project_id = project.id;
        let issue_id = issue(project, "Boom", Level::Error, IssueStatus::Unresolved).await?.id;
        for (value, day) in [("Old", ago(8)), ("Edge", ago(7)), ("New", ago(0))] {
            db::query!(
                "INSERT INTO issue_clients (project_id, issue_id, key, value, last_seen_day) \
                 VALUES ({project_id}, {issue_id}, 'browser', {value}, {day})"
            )
            .insert()
            .await?;
        }
    }

    prune_json(&app).await;

    let left: Vec<String> = db::query!("SELECT value FROM issue_clients ORDER BY project_id, value")
        .select_as::<String>()
        .await?;
    assert_eq!(left, ["Edge", "New", "Edge", "New", "Old"]);

    Ok(())
}

/// One delete has at most 1,000 events, so the ingest does not wait long for the write lock of
/// SQLite. On SQLite, a pause of 100 ms follows each delete, so a writer that waits gets the lock.
#[laravel::test]
async fn it_deletes_in_batches_of_1000_with_a_pause(app: Application) -> laravel::Result<()> {
    let (_, project, _) = workspace(Role::Owner).await?;
    let project = retention(&project, 1).await?;
    let issue = issue(&project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    assert_eq!(BATCH, 1_000);
    let total = 2 * BATCH + 500;

    db::transaction(async |_| {
        for _ in 0..total {
            old_event(&issue, 2).await?;
        }

        Ok(())
    })
    .await?;

    let deletes = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&deletes);
    db::listen(move |query| {
        let sql = query.sql.to_lowercase().replace(['`', '"'], "");
        if sql.starts_with("delete from events") {
            // One placeholder for each event: `?` on SQLite, `$1` on Postgres.
            sink.lock().expect("the log").push(sql.matches(['?', '$']).count());
        }
    });
    let started = Instant::now();

    let data = prune_json(&app).await;

    let took = started.elapsed();
    assert_eq!(data["deleted_events"], total);
    assert_eq!(count("events").await, 0);
    assert_eq!(*deletes.lock().expect("the log"), [1_000, 1_000, 500]);
    if db::default_connection()?.driver() == Driver::Sqlite {
        assert!(took >= Duration::from_millis(300), "three deletes took {took:?}");
    }

    Ok(())
}

/// A shorter retention can remove most rows of `issue_clients`. The prune deletes them in batches too,
/// and a run with no old row writes nothing.
#[laravel::test]
async fn it_deletes_the_old_browsers_in_batches(app: Application) -> laravel::Result<()> {
    let (_, project, _) = workspace(Role::Owner).await?;
    let project = retention(&project, 1).await?;
    let project_id = project.id;
    let issue_id = issue(&project, "Boom", Level::Error, IssueStatus::Unresolved).await?.id;
    let old = civil::date(2020, 1, 1).to_datetime(civil::Time::midnight());
    let new = utc::now();
    let total = 2 * BATCH + 500;

    db::transaction(async |_| {
        for n in 0..total {
            let (key, value) = (["os", "browser", "device"][n as usize % 3], format!("v{n}"));
            db::query!(
                "INSERT INTO issue_clients (project_id, issue_id, key, value, last_seen_day) \
                 VALUES ({project_id}, {issue_id}, {key}, {value}, {old})"
            )
            .insert()
            .await?;
        }
        db::query!(
            "INSERT INTO issue_clients (project_id, issue_id, key, value, last_seen_day) \
             VALUES ({project_id}, {issue_id}, 'browser', 'v1x', {new})"
        )
        .insert()
        .await?;

        Ok(())
    })
    .await?;

    // The reads of a batch, and the deletes.
    let sent = Arc::new(Mutex::new((0, 0)));
    let sink = Arc::clone(&sent);
    db::listen(move |query| {
        let sql = query.sql.to_lowercase();
        let mut sent = sink.lock().expect("the log");
        if sql.starts_with("delete from issue_clients") {
            sent.1 += 1;
        } else if sql.contains("from issue_clients") && sql.contains("limit") {
            sent.0 += 1;
        }
    });
    let started = Instant::now();

    prune_json(&app).await;

    let took = started.elapsed();
    assert_eq!(count("issue_clients").await, 1);
    assert_eq!(sent.lock().expect("the log").0, 3, "2,500 rows in batches of 1,000");
    if db::default_connection()?.driver() == Driver::Sqlite {
        assert!(took >= Duration::from_millis(300), "three batches took {took:?}");
    }

    *sent.lock().expect("the log") = (0, 0);
    prune_json(&app).await;
    assert_eq!(*sent.lock().expect("the log"), (1, 0));

    Ok(())
}

/// The counts of the events with no details stay for the longest window of a threshold rule, and the
/// lost events stay for 30 days.
#[laravel::test]
async fn it_deletes_the_old_counts_of_a_storm(app: Application) -> laravel::Result<()> {
    let (_, project, _) = workspace(Role::Owner).await?;
    let issue = issue(&project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    let now = laravel::now().timestamp().as_second();
    let days_ago = |days: i64| utc::civil(Timestamp::from_second(now - days * 86_400).unwrap());
    for days in [7, 9] {
        db::table("issue_sampled_counts")
            .insert(db::values! {
                issue_id: issue.id, bucket: days_ago(days), level: "error", environment: "", count: 5,
            })
            .await?;
    }
    for days in [29, 31] {
        db::table("project_event_losses")
            .insert(db::values! {
                project_id: project.id, hour: days_ago(days), reason: "invalid", count: 5, last_at: days_ago(days),
            })
            .await?;
    }

    prune_json(&app).await;

    assert_eq!(count("issue_sampled_counts").await, 1);
    assert_eq!(count("project_event_losses").await, 1);

    Ok(())
}

#[laravel::test]
async fn it_deletes_old_processed_signals_only(app: Application) -> laravel::Result<()> {
    let (_, project, _) = workspace(Role::Owner).await?;
    let issue = issue(&project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    let old_processed = signal(&issue, SignalKind::NewIssue, None, None, None).await?;
    let waiting = signal(&issue, SignalKind::NewIssue, None, None, None).await?;
    let recent = signal(&issue, SignalKind::NewIssue, None, None, None).await?;
    let now = laravel::now().timestamp().as_second();
    processed(&old_processed, now - 31 * 86_400).await?;
    processed(&recent, now - 86_400).await?;

    let data = prune_json(&app).await;

    assert_eq!(data["deleted_signals"], 1);
    assert!(old_processed.fresh().await?.is_none());
    assert!(waiting.fresh().await?.is_some());
    assert!(recent.fresh().await?.is_some());

    Ok(())
}

#[laravel::test]
async fn the_prune_command_prints_the_counts(app: Application) {
    app.command("events:prune")
        .await
        .assert_successful()
        .assert_error_output_contains("Deleted 0 events and 0 processed signals.");
}

/// Sets `processed_at` in the format of the dispatcher.
async fn processed(signal: &app::models::IssueSignal, second: i64) -> laravel::Result<()> {
    let at = utc::civil(Timestamp::from_second(second)?);
    let id = signal.id;

    db::query!("UPDATE issue_signals SET processed_at = {at} WHERE id = {id}")
        .update()
        .await?;

    Ok(())
}

/// Sets `muted_until` in the format of the issues slice.
async fn mute_until(issue: &Issue, second: i64) -> laravel::Result<()> {
    let until = utc::civil(Timestamp::from_second(second)?);
    let id = issue.id;

    db::query!("UPDATE issues SET muted_until = {until} WHERE id = {id}")
        .update()
        .await?;

    Ok(())
}

#[laravel::test]
async fn unmute_opens_the_issues_whose_mute_ended(app: Application) -> laravel::Result<()> {
    let (_, project, _) = workspace(Role::Owner).await?;
    let now = laravel::now().timestamp().as_second();
    let ended = issue(&project, "Ended", Level::Error, IssueStatus::Muted).await?;
    mute_until(&ended, now - 60).await?;
    let later = issue(&project, "Later", Level::Error, IssueStatus::Muted).await?;
    mute_until(&later, now + 3600).await?;
    let forever = issue(&project, "Forever", Level::Error, IssueStatus::Muted).await?;
    // The issue list caches its total. The unmute makes the cached total of the project old.
    let filters = IssueFilters::default();
    let before = issue_list::total(project.id, &filters).await?;

    let run = app.command("issues:unmute --json").await;
    run.assert_successful();
    let output: Value = serde_json::from_str(run.output()).unwrap();
    assert_eq!(output["data"], json!({ "unmuted": 1 }));
    assert_eq!(issue_list::total(project.id, &filters).await?, before + 1);

    let ended = ended.fresh().await?.unwrap();
    assert_eq!(ended.status, IssueStatus::Unresolved);
    assert_eq!(ended.muted_until, None);

    let activity = IssueActivity::query()
        .filter(IssueActivity::issue_id.eq(ended.id))
        .get()
        .await?;
    assert_eq!(activity.len(), 1);
    assert_eq!(activity[0].activity_type, "unmuted");
    assert_eq!(activity[0].user_id, None);

    assert_eq!(later.fresh().await?.unwrap().status, IssueStatus::Muted);
    assert_eq!(forever.fresh().await?.unwrap().status, IssueStatus::Muted);

    app.command("issues:unmute")
        .await
        .assert_successful()
        .assert_error_output_contains("Unmuted 0 issues.");

    Ok(())
}

#[laravel::test]
async fn the_scheduler_runs_the_jobs(app: Application) {
    let run = app.command("schedule:list -v").await;
    run.assert_successful();
    let listing = format!("{}{}", run.output(), run.error_output());

    for task in [
        "events:prune",
        "issues:unmute",
        "mothtrap:incident-closes",
        "mothtrap:scheduler-heartbeat",
        "mothtrap:queue-heartbeat",
    ] {
        assert!(listing.contains(task), "{task} is not in the schedule:\n{listing}");
    }

    assert!(listing.contains("15 3 * * *"), "{listing}");
}

#[laravel::test]
async fn the_heartbeats_write_the_time(app: Application) -> laravel::Result<()> {
    assert_eq!(heartbeats::last(heartbeats::QUEUE).await, None);
    assert!(!heartbeats::is_fresh(None));

    app.job(RecordQueueHeartbeat).await.assert_succeeded();
    app::console::scheduler_heartbeat().await?;

    let queue = heartbeats::last(heartbeats::QUEUE).await;
    assert!(heartbeats::is_fresh(queue));
    assert!(heartbeats::is_fresh(heartbeats::last(heartbeats::SCHEDULER).await));

    app.travel(301.seconds());
    assert!(!heartbeats::is_fresh(queue));

    Ok(())
}
