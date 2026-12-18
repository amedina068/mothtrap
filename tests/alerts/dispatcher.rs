//! The alert loop: the signals of the ingest, the rules, the jobs and the senders. A port of
//! `tests/Feature/Alerts/AlertDispatcherTest.php`.

use crate::alerts_support::{channel, event, fake_http, issue, rule, signal, workspace};
use app::alerts::dispatcher::{self, DispatchResult, LOCK};
use app::alerts::webhook_http::FakeAnswer;
use app::jobs::send_alert_notification::SendAlertNotification;
use app::mail::alert_mail::AlertMail;
use app::models::{
    AlertRule, IssueSignal, IssueStatus, Level, NotificationChannel, Organization, Project, Role, SignalKind,
};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::{cache, db, mail, queue};
use serde_json::{Value, json};

struct Setup {
    project: Project,
    organization: Organization,
    email: NotificationChannel,
    webhook: NotificationChannel,
}

async fn setup() -> laravel::Result<Setup> {
    let (_, project, organization) = workspace(Role::Owner).await?;
    // Remove the default rule, so each test sets its own rules.
    AlertRule::query()
        .filter(AlertRule::project_id.eq(project.id))
        .delete()
        .await?;

    let email = channel(
        &organization,
        "email",
        "Email",
        json!({ "address": "oncall@example.com" }),
    )
    .await?;
    let webhook = channel(
        &organization,
        "webhook",
        "Hook",
        json!({ "url": "https://hooks.example.com/rustybar", "secret": "whsec_test" }),
    )
    .await?;

    Ok(Setup {
        project,
        organization,
        email,
        webhook,
    })
}

async fn dispatch_json(app: &Application) -> Value {
    let run = app.command("alerts:dispatch --json").await;
    run.assert_successful();
    let output: Value = serde_json::from_str(run.output()).expect("the output is JSON");

    assert_eq!(output["ok"], true);
    assert_eq!(output["command"], "alerts:dispatch");
    assert_eq!(output["schema"], 1);
    assert_eq!(output["errors"], json!([]));

    output["data"].clone()
}

async fn fresh(signal: &IssueSignal) -> IssueSignal {
    signal.fresh().await.unwrap().unwrap()
}

#[laravel::test]
async fn a_new_issue_sends_to_each_channel_once_and_marks_the_signal(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let mail = mail::fake();
    let s = setup().await?;
    rule(&s.project, "All", SignalKind::NewIssue, &[&s.email, &s.webhook]).await?;
    rule(&s.project, "Email too", SignalKind::NewIssue, &[&s.email]).await?;
    let issue = issue(
        &s.project,
        "RuntimeException: boom",
        Level::Error,
        IssueStatus::Unresolved,
    )
    .await?;
    let event = event(&issue, Some("production"), Some("1.2.0")).await?;
    let signal = signal(&issue, SignalKind::NewIssue, Some(event.event_id), None, None).await?;

    assert_eq!(
        dispatch_json(&app).await,
        json!({ "signals": 1, "notifications": 2, "skipped": 0, "failed": 0 })
    );

    let marked = fresh(&signal).await;
    assert!(marked.processed_at.is_some());
    assert_eq!(marked.attempts, 1);

    mail.assert_sent_times::<AlertMail>(1);
    mail.assert_sent_where::<AlertMail>(|sent| {
        sent.has_to("oncall@example.com") && sent.subject().contains("New issue in Checkout")
    });

    let sent = http.sent();
    assert_eq!(sent.len(), 1);
    let body: Value = serde_json::from_str(&sent[0].body).unwrap();
    assert_eq!(sent[0].header("X-Mothtrap-Event"), Some("issue.new"));
    assert!(app::alerts::signature::verify(
        sent[0].header("X-Mothtrap-Signature").unwrap(),
        sent[0].header("X-Mothtrap-Timestamp").unwrap(),
        &sent[0].body,
        "whsec_test"
    ));
    assert_eq!(body["issue"]["id"], issue.id.get());
    assert_eq!(body["event"]["event_id"], event.event_id.to_string());
    assert_eq!(body["event"]["environment"], "production");
    assert_eq!(body["event"]["release"], "1.2.0");
    assert_eq!(body["rule"]["name"], "All, Email too");
    assert!(
        body["issue"]["url"]
            .as_str()
            .unwrap()
            .ends_with(&format!("/projects/{}/issues/{}", issue.project_id, issue.id))
    );

    // A second run finds nothing.
    assert_eq!(dispatch_json(&app).await["signals"], 0);

    Ok(())
}

#[laravel::test]
async fn a_rule_matches_only_its_trigger(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    rule(&s.project, "Regressions", SignalKind::Regression, &[&s.email]).await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    signal(&issue, SignalKind::NewIssue, None, None, None).await?;
    let regression = signal(&issue, SignalKind::Regression, None, None, None).await?;

    app.command("alerts:dispatch").await.assert_successful();

    queue.assert_pushed_times::<SendAlertNotification>(1);
    queue.assert_pushed_where::<SendAlertNotification>(|job| job.message.kind == "issue.regression");
    assert_eq!(
        IssueSignal::query()
            .filter(IssueSignal::processed_at.is_null())
            .count()
            .await?,
        0
    );
    assert!(fresh(&regression).await.processed_at.is_some());

    Ok(())
}

#[laravel::test]
async fn the_environment_and_level_filters(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    let filtered = rule(&s.project, "Prod errors", SignalKind::NewIssue, &[&s.email]).await?;
    let mut filtered = filtered;
    update!(filtered {
        environment: Some("production"),
        min_level: Some(Level::Error),
    })
    .await?;

    let warning = issue(&s.project, "Warn", Level::Warning, IssueStatus::Unresolved).await?;
    let fatal = issue(&s.project, "Fatal", Level::Fatal, IssueStatus::Unresolved).await?;
    let staging_event = event(&fatal, Some("staging"), None).await?;
    let production_event = event(&fatal, Some("production"), None).await?;
    let warning_event = event(&warning, Some("production"), None).await?;
    signal(&warning, SignalKind::NewIssue, Some(warning_event.event_id), None, None).await?;
    signal(&fatal, SignalKind::NewIssue, Some(staging_event.event_id), None, None).await?;
    signal(
        &fatal,
        SignalKind::NewIssue,
        Some(production_event.event_id),
        None,
        None,
    )
    .await?;

    assert_eq!(
        dispatch_json(&app).await,
        json!({ "signals": 3, "notifications": 1, "skipped": 2, "failed": 0 })
    );
    let expected = production_event.event_id.to_string();
    queue.assert_pushed_where::<SendAlertNotification>(|job| {
        job.message.event.as_ref().and_then(|event| event.event_id.as_deref()) == Some(expected.as_str())
    });

    Ok(())
}

#[laravel::test]
async fn a_rule_with_an_environment_does_not_match_a_deleted_event(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    let mut filtered = rule(&s.project, "Prod", SignalKind::NewIssue, &[&s.email]).await?;
    update!(filtered {
        environment: Some("production")
    })
    .await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    // The retention job deleted the event, so the environment is unknown.
    signal(&issue, SignalKind::NewIssue, Some(laravel::str::uuid()), None, None).await?;

    assert_eq!(dispatch_json(&app).await["skipped"], 1);
    queue.assert_nothing_pushed();

    Ok(())
}

#[laravel::test]
async fn a_muted_issue_sends_nothing(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    rule(&s.project, "All", SignalKind::NewIssue, &[&s.email]).await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Muted).await?;
    let signal = signal(&issue, SignalKind::NewIssue, None, None, None).await?;

    app.command("alerts:dispatch").await.assert_successful();

    queue.assert_nothing_pushed();
    assert!(fresh(&signal).await.processed_at.is_some());

    Ok(())
}

#[laravel::test]
async fn a_deleted_project_sends_nothing(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    rule(&s.project, "All", SignalKind::NewIssue, &[&s.email]).await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    let signal = signal(&issue, SignalKind::NewIssue, None, None, None).await?;
    let (project_id, now) = (s.project.id, laravel::now());
    db::query!("UPDATE projects SET deleted_at = {now} WHERE id = {project_id}")
        .update()
        .await?;

    app.command("alerts:dispatch").await.assert_successful();

    queue.assert_nothing_pushed();
    assert!(fresh(&signal).await.processed_at.is_some());

    Ok(())
}

#[laravel::test]
async fn inactive_rules_and_channels_send_nothing(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    let mut inactive = rule(&s.project, "Off", SignalKind::NewIssue, &[&s.email]).await?;
    update!(inactive { is_active: false }).await?;
    let mut webhook = s.webhook.clone();
    update!(webhook { is_active: false }).await?;
    rule(&s.project, "Hook", SignalKind::NewIssue, &[&s.webhook]).await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    signal(&issue, SignalKind::NewIssue, None, None, None).await?;

    app.command("alerts:dispatch").await.assert_successful();

    queue.assert_nothing_pushed();

    Ok(())
}

#[laravel::test]
async fn a_rule_with_no_channel_sends_nothing_and_has_no_last_alert(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    // The default "New issues" rule of a new project has no channel.
    let lonely = rule(&s.project, "New issues", SignalKind::NewIssue, &[]).await?;
    let hook_only = rule(&s.project, "Hook", SignalKind::NewIssue, &[&s.webhook]).await?;
    let mut webhook = s.webhook.clone();
    update!(webhook { is_active: false }).await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    let signal = signal(&issue, SignalKind::NewIssue, None, None, None).await?;

    app.command("alerts:dispatch").await.assert_successful();

    queue.assert_nothing_pushed();
    assert!(fresh(&signal).await.processed_at.is_some());
    assert!(lonely.fresh().await?.unwrap().last_fired_at.is_none());
    assert!(hook_only.fresh().await?.unwrap().last_fired_at.is_none());

    Ok(())
}

#[laravel::test]
async fn a_threshold_signal_uses_its_rule_and_the_cooldown(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    let mut spike = rule(&s.project, "Spike", SignalKind::Threshold, &[&s.email]).await?;
    update!(spike {
        threshold_count: Some(100),
        threshold_window_minutes: Some(60),
        cooldown_minutes: 30,
    })
    .await?;
    let other = rule(&s.project, "Other", SignalKind::Threshold, &[&s.webhook]).await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;

    signal(
        &issue,
        SignalKind::Threshold,
        None,
        Some(spike.id),
        Some(json!({ "count": 120, "window_minutes": 60 })),
    )
    .await?;
    app.command("alerts:dispatch").await.assert_successful();

    queue.assert_pushed_times::<SendAlertNotification>(1);
    let email_id = s.email.id;
    queue.assert_pushed_where::<SendAlertNotification>(|job| {
        job.channel_id == email_id && job.message.data == json!({ "count": 120, "window_minutes": 60 })
    });
    assert!(spike.fresh().await?.unwrap().last_fired_at.is_some());
    assert!(other.fresh().await?.unwrap().last_fired_at.is_none());

    // The cooldown stops a second alert of the same rule.
    signal(
        &issue,
        SignalKind::Threshold,
        None,
        Some(spike.id),
        Some(json!({ "count": 130, "window_minutes": 60 })),
    )
    .await?;
    app.command("alerts:dispatch").await.assert_successful();
    queue.assert_pushed_times::<SendAlertNotification>(1);

    app.travel(31.minutes());
    signal(
        &issue,
        SignalKind::Threshold,
        None,
        Some(spike.id),
        Some(json!({ "count": 140, "window_minutes": 60 })),
    )
    .await?;
    app.command("alerts:dispatch").await.assert_successful();
    queue.assert_pushed_times::<SendAlertNotification>(2);

    Ok(())
}

#[laravel::test]
async fn two_signals_of_one_threshold_rule_in_one_pass_send_one_alert(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    let mut spike = rule(&s.project, "Spike", SignalKind::Threshold, &[&s.email]).await?;
    update!(spike {
        threshold_count: Some(100),
        threshold_window_minutes: Some(60),
        cooldown_minutes: 30,
    })
    .await?;
    let first = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    let second = issue(&s.project, "Bang", Level::Error, IssueStatus::Unresolved).await?;
    for issue in [&first, &second] {
        signal(
            issue,
            SignalKind::Threshold,
            None,
            Some(spike.id),
            Some(json!({ "count": 120, "window_minutes": 60 })),
        )
        .await?;
    }

    // Both signals are in one pass, so the cooldown must use the alert of the first signal.
    assert_eq!(
        dispatch_json(&app).await,
        json!({ "signals": 2, "notifications": 1, "skipped": 1, "failed": 0 })
    );
    queue.assert_pushed_times::<SendAlertNotification>(1);
    let first_id = first.id;
    queue.assert_pushed_where::<SendAlertNotification>(|job| {
        job.message.issue.as_ref().is_some_and(|issue| issue.id == first_id)
    });

    Ok(())
}

#[laravel::test]
async fn a_push_failure_after_the_commit_sends_no_duplicate(app: Application) -> laravel::Result<()> {
    // The sync queue runs each job when the queue gets it. The webhook job fails, so the queue
    // refuses the second job after the commit, when the email job already sent.
    fake_http(&app).answer(FakeAnswer::Status(500, String::new()));
    let mail = mail::fake();
    let s = setup().await?;
    let all = rule(&s.project, "All", SignalKind::NewIssue, &[&s.email, &s.webhook]).await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    let signal = signal(&issue, SignalKind::NewIssue, None, None, None).await?;
    assert!(s.email.id < s.webhook.id, "the email job runs first");

    let result = dispatcher::run(500).await?;
    assert_eq!(result.signals, 1);
    assert_eq!(result.failed, 1);
    mail.assert_sent_times::<AlertMail>(1);

    let marked = fresh(&signal).await;
    assert!(marked.processed_at.is_some());
    assert_eq!(marked.attempts, 1);
    assert!(all.fresh().await?.unwrap().last_fired_at.is_some());

    // The next pass does not read the signal again, so the email does not go out two times.
    assert_eq!(dispatcher::run(500).await?, DispatchResult::default());
    mail.assert_sent_times::<AlertMail>(1);

    Ok(())
}

#[laravel::test]
async fn a_pass_stops_when_it_loses_the_lock(_app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    rule(&s.project, "All", SignalKind::NewIssue, &[&s.email]).await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    let signal = signal(&issue, SignalKind::NewIssue, None, None, None).await?;

    let held = cache::lock(LOCK, 120.seconds())?;
    assert!(held.acquire().await?);
    // The lock expired, and another dispatcher took it.
    held.force_release().await?;
    let other = cache::lock(LOCK, 120.seconds())?;
    assert!(other.acquire().await?);

    assert_eq!(dispatcher::run_holding(&held, 500).await?, DispatchResult::default());
    queue.assert_nothing_pushed();
    assert!(fresh(&signal).await.processed_at.is_none());

    assert_eq!(dispatcher::run_holding(&other, 500).await?.notifications, 1);
    other.release().await?;

    Ok(())
}

#[laravel::test]
async fn the_slack_and_discord_messages(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;
    let slack = channel(
        &s.organization,
        "slack",
        "Slack",
        json!({ "url": "https://hooks.slack.com/services/T/B/x" }),
    )
    .await?;
    let discord = channel(
        &s.organization,
        "discord",
        "Discord",
        json!({ "url": "https://discord.com/api/webhooks/1/x" }),
    )
    .await?;
    rule(&s.project, "Regressions", SignalKind::Regression, &[&slack, &discord]).await?;
    let issue = issue(
        &s.project,
        "TypeError: x is undefined",
        Level::Error,
        IssueStatus::Unresolved,
    )
    .await?;
    signal(&issue, SignalKind::Regression, None, None, None).await?;

    app.command("alerts:dispatch").await.assert_successful();

    let sent = http.sent();
    let slack_body: Value = serde_json::from_str(
        &sent
            .iter()
            .find(|request| request.url.as_str() == "https://hooks.slack.com/services/T/B/x")
            .unwrap()
            .body,
    )
    .unwrap();
    assert!(slack_body["text"].as_str().unwrap().contains("Regression in Checkout"));
    assert!(
        slack_body["blocks"][0]["text"]["text"]
            .as_str()
            .unwrap()
            .contains("TypeError: x is undefined")
    );

    let discord_body: Value = serde_json::from_str(
        &sent
            .iter()
            .find(|request| request.url.as_str() == "https://discord.com/api/webhooks/1/x")
            .unwrap()
            .body,
    )
    .unwrap();
    assert_eq!(discord_body["content"], "Regression in Checkout");
    assert_eq!(discord_body["embeds"][0]["title"], "TypeError: x is undefined");
    assert_eq!(discord_body["allowed_mentions"], json!({ "parse": [] }));

    Ok(())
}

#[laravel::test]
async fn a_failed_send_keeps_the_error_on_the_channel(app: Application) -> laravel::Result<()> {
    fake_http(&app).answer(FakeAnswer::Status(410, "gone".to_owned()));
    let s = setup().await?;
    rule(&s.project, "Hook", SignalKind::NewIssue, &[&s.webhook]).await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    signal(&issue, SignalKind::NewIssue, None, None, None).await?;

    // The sync queue runs the job at once, and the job fails, so the queue can try again.
    app.command("alerts:dispatch").await;

    let stored = s.webhook.fresh().await?.unwrap();
    assert!(stored.last_error.unwrap_or_default().contains("410"));

    Ok(())
}

#[laravel::test]
async fn the_job_retries_a_failed_send(app: Application) -> laravel::Result<()> {
    fake_http(&app).answer(FakeAnswer::Status(500, String::new()));
    let s = setup().await?;
    let message = app::alerts::message::AlertMessage::test(&s.webhook);

    app.job(SendAlertNotification {
        channel_id: s.webhook.id,
        message,
    })
    .await
    .assert_failed();

    Ok(())
}

#[laravel::test]
async fn the_job_skips_a_deleted_or_inactive_channel(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;
    let message = app::alerts::message::AlertMessage::test(&s.webhook);
    let mut webhook = s.webhook.clone();
    update!(webhook { is_active: false }).await?;

    app.job(SendAlertNotification {
        channel_id: s.webhook.id,
        message: message.clone(),
    })
    .await
    .assert_succeeded();
    app.job(SendAlertNotification {
        channel_id: 999_999,
        message,
    })
    .await
    .assert_succeeded();

    assert!(http.sent().is_empty());

    Ok(())
}

#[laravel::test]
async fn a_signal_that_fails_five_times_stops(_app: Application) -> laravel::Result<()> {
    let s = setup().await?;
    rule(&s.project, "All", SignalKind::NewIssue, &[&s.email]).await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    let signal = signal(&issue, SignalKind::NewIssue, None, None, None).await?;
    let id = signal.id;
    // A broken kind value makes each pass fail for this signal.
    db::query!("UPDATE issue_signals SET kind = 'unknown_kind' WHERE id = {id}")
        .update()
        .await?;

    for attempt in 1..=5 {
        let result = dispatcher::run(500).await?;
        assert_eq!(result.failed, 1);

        let attempts = db::query!("SELECT attempts FROM issue_signals WHERE id = {id}")
            .scalar::<i64>()
            .await?
            .unwrap();
        assert_eq!(attempts, attempt);
    }

    let processed: i64 = db::query!("SELECT COUNT(*) FROM issue_signals WHERE id = {id} AND processed_at IS NOT NULL")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert_eq!(processed, 1);
    assert_eq!(dispatcher::run(500).await?, DispatchResult::default());

    Ok(())
}

#[laravel::test]
async fn a_second_dispatcher_waits_for_the_lock(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    rule(&s.project, "All", SignalKind::NewIssue, &[&s.email]).await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    let signal = signal(&issue, SignalKind::NewIssue, None, None, None).await?;

    let lock = cache::lock(LOCK, 120.seconds())?;
    assert!(lock.acquire().await?);

    assert_eq!(dispatcher::run(500).await?, DispatchResult::default());
    assert!(fresh(&signal).await.processed_at.is_none());

    lock.release().await?;
    assert_eq!(dispatcher::run(500).await?.notifications, 1);
    queue.assert_pushed_times::<SendAlertNotification>(1);

    let _ = app;
    Ok(())
}

#[laravel::test]
async fn the_loop_option_stops_at_the_max_time(app: Application) -> laravel::Result<()> {
    let s = setup().await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    signal(&issue, SignalKind::NewIssue, None, None, None).await?;

    let start = std::time::Instant::now();
    let run = app
        .command("alerts:dispatch --loop --max-time=1 --sleep=0.2 --json")
        .await;
    run.assert_successful();
    let output: Value = serde_json::from_str(run.output()).unwrap();

    assert_eq!(output["data"]["signals"], 1);
    // A loop that ignores --max-time never ends. The bound is wide, so a slow CI machine does not
    // fail it.
    assert!(start.elapsed().as_secs_f64() < 10.0, "{:?}", start.elapsed());

    Ok(())
}

#[laravel::test]
async fn one_pass_prints_the_counts(app: Application) {
    app.command("alerts:dispatch")
        .await
        .assert_successful()
        .assert_error_output_contains("Read 0 signals. Queued 0 notifications.");
}
