//! The alert loop: the signals of the ingest, the rules, the jobs and the senders. A port of
//! `tests/Feature/Alerts/AlertDispatcherTest.php`.

use crate::alerts_support::{channel, event, fake_http, issue, rule, signal, workspace};
use app::alerts::dispatcher::{self, DispatchResult, LOCK};
use app::alerts::message::AlertMessage;
use app::alerts::senders::{discord, slack, telegram};
use app::alerts::webhook_http::FakeAnswer;
use app::jobs::send_alert_notification::SendAlertNotification;
use app::mail::alert_mail::AlertMail;
use app::models::{
    AlertRule, Issue, IssueSignal, IssueStatus, Level, NotificationChannel, Organization, Project, Role, SignalKind,
    User,
};
use laravel::model::update;
use laravel::queue::QueueFake;
use laravel::testing::prelude::*;
use laravel::{cache, db, mail, queue};
use serde_json::{Value, json};

struct Setup {
    user: User,
    project: Project,
    organization: Organization,
    email: NotificationChannel,
    webhook: NotificationChannel,
}

async fn setup() -> laravel::Result<Setup> {
    let (user, project, organization) = workspace(Role::Owner).await?;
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
        json!({ "url": "https://hooks.example.com/mothtrap", "secret": "whsec_test" }),
    )
    .await?;

    Ok(Setup {
        user,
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

/// A threshold rule with a cooldown of 60 minutes that sends to the email channel.
async fn spike_rule(s: &Setup) -> laravel::Result<AlertRule> {
    let mut spike = rule(&s.project, "Spike", SignalKind::Threshold, &[&s.email]).await?;
    update!(spike {
        threshold_count: Some(20),
        threshold_window_minutes: Some(60),
        cooldown_minutes: 60,
    })
    .await?;

    Ok(spike)
}

/// The signal that the ingest writes when `issue` passes the threshold of `rule`.
async fn threshold_signal(issue: &Issue, rule: &AlertRule) -> laravel::Result<IssueSignal> {
    signal(
        issue,
        SignalKind::Threshold,
        None,
        Some(rule.id),
        Some(json!({ "count": 20, "window_minutes": 60 })),
    )
    .await
}

#[laravel::test]
async fn the_cooldown_of_one_issue_does_not_stop_the_alert_of_another_issue(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    let spike = spike_rule(&s).await?;
    let noisy = issue(&s.project, "Small loop", Level::Error, IssueStatus::Unresolved).await?;
    let payment = issue(&s.project, "Payment failed", Level::Error, IssueStatus::Unresolved).await?;

    threshold_signal(&noisy, &spike).await?;
    assert_eq!(dispatch_json(&app).await["notifications"], 1);

    app.travel(75.seconds());
    threshold_signal(&payment, &spike).await?;
    assert_eq!(dispatch_json(&app).await["notifications"], 1);
    let payment_id = payment.id;
    queue.assert_pushed_where::<SendAlertNotification>(|job| {
        job.message.issue.as_ref().is_some_and(|issue| issue.id == payment_id)
    });

    // Each issue has a cooldown of its own.
    for issue in [&noisy, &payment] {
        threshold_signal(issue, &spike).await?;
    }
    assert_eq!(
        dispatch_json(&app).await,
        json!({ "signals": 2, "notifications": 0, "skipped": 2, "failed": 0 })
    );

    // The cooldown of the first issue ends 75 seconds before the cooldown of the second issue.
    app.travel(59.minutes());
    for issue in [&noisy, &payment] {
        threshold_signal(issue, &spike).await?;
    }
    assert_eq!(
        dispatch_json(&app).await,
        json!({ "signals": 2, "notifications": 1, "skipped": 1, "failed": 0 })
    );

    Ok(())
}

#[laravel::test]
async fn two_signals_of_one_issue_in_one_pass_send_one_threshold_alert(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    let spike = spike_rule(&s).await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    threshold_signal(&issue, &spike).await?;
    threshold_signal(&issue, &spike).await?;

    // Both signals are in one pass, so the cooldown must use the alert of the first signal.
    assert_eq!(
        dispatch_json(&app).await,
        json!({ "signals": 2, "notifications": 1, "skipped": 1, "failed": 0 })
    );
    queue.assert_pushed_times::<SendAlertNotification>(1);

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

/// The messages with the count of the held alerts.
fn held_messages(queue: &QueueFake) -> Vec<AlertMessage> {
    queue
        .pushed::<SendAlertNotification>()
        .into_iter()
        .map(|job| job.message.clone())
        .filter(|message| message.kind == "alert.held")
        .collect()
}

/// `count` new issues, each with its signal.
async fn new_issues(s: &Setup, count: usize) -> laravel::Result<()> {
    for number in 1..=count {
        let issue = issue(
            &s.project,
            &format!("New {number}"),
            Level::Error,
            IssueStatus::Unresolved,
        )
        .await?;
        signal(&issue, SignalKind::NewIssue, None, None, None).await?;
    }

    Ok(())
}

#[laravel::test]
async fn a_storm_of_300_new_issues_sends_11_messages(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    rule(&s.project, "New issues", SignalKind::NewIssue, &[&s.email]).await?;
    new_issues(&s, 300).await?;

    assert_eq!(
        dispatch_json(&app).await,
        json!({ "signals": 300, "notifications": 10, "skipped": 290, "failed": 0 })
    );
    // The window is open, so the count waits.
    app.travel(4.minutes());
    assert_eq!(dispatch_json(&app).await["notifications"], 0);
    assert_eq!(held_messages(&queue).len(), 0);

    app.travel(2.minutes());
    assert_eq!(dispatch_json(&app).await["notifications"], 1);
    let held = held_messages(&queue);
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].headline(), "290 more alerts in Checkout");
    assert_eq!(held[0].rule.as_ref().unwrap().name, "New issues");
    assert!(
        held[0]
            .url()
            .unwrap()
            .ends_with(&format!("/projects/{}/issues?sort=first_seen", s.project.id))
    );
    queue.assert_pushed_times::<SendAlertNotification>(11);

    // The count goes out one time, and the next alert goes out on its own.
    assert_eq!(dispatch_json(&app).await["notifications"], 0);
    new_issues(&s, 1).await?;
    assert_eq!(dispatch_json(&app).await["notifications"], 1);
    assert_eq!(held_messages(&queue).len(), 1);

    Ok(())
}

/// The levels and the titles of the issues that a message of the held alerts names.
fn named(message: &AlertMessage) -> Vec<(String, String)> {
    message
        .held_issues()
        .into_iter()
        .map(|issue| (issue.level, issue.title))
        .collect()
}

/// A real error comes after many small ones. The message names it first, with a link.
#[laravel::test]
async fn the_message_of_the_held_alerts_names_the_issues_with_the_highest_level(
    app: Application,
) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    let mut rule = rule(&s.project, "New issues", SignalKind::NewIssue, &[&s.email]).await?;
    update!(rule {
        environment: Some("production & eu".to_owned())
    })
    .await?;
    let new = async |title: &str, level: Level| {
        let issue = issue(&s.project, title, level, IssueStatus::Unresolved).await?;
        let event = event(&issue, Some("production & eu"), None).await?;
        signal(&issue, SignalKind::NewIssue, Some(event.event_id), None, None).await?;
        Ok::<_, laravel::Error>(issue)
    };
    for number in 1..=17 {
        new(&format!("Junk {number}"), Level::Info).await?;
    }
    let pay = new("The payment failed", Level::Fatal).await?;
    new("The page failed", Level::Error).await?;
    let mut muted = new("Muted later", Level::Fatal).await?;

    assert_eq!(dispatch_json(&app).await["notifications"], 10);
    update!(muted {
        status: IssueStatus::Muted
    })
    .await?;
    app.travel(6.minutes());
    assert_eq!(dispatch_json(&app).await["notifications"], 1);

    let held = held_messages(&queue);
    let held = &held[0];
    assert_eq!(
        named(held),
        [
            ("fatal", "The payment failed"),
            ("error", "The page failed"),
            ("info", "Junk 11"),
            ("info", "Junk 12"),
        ]
        .map(|(level, title)| (level.to_owned(), title.to_owned()))
    );
    assert_eq!(
        held.held_issues()[0].url,
        app::alerts::message::issue_url(s.project.id, pay.id)
    );
    assert!(
        held.url()
            .unwrap()
            .ends_with("/issues?sort=first_seen&environment=production+%26+eu")
    );
    assert_eq!(
        AlertMail::new(held.clone()).subject(),
        "10 more alerts in Checkout: New issues"
    );

    Ok(())
}

/// Each person can copy the key of a page and make new issues. The error of the server still sends
/// its own alert.
#[laravel::test]
async fn the_events_of_a_browser_key_do_not_hold_the_alert_of_a_server_error(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    rule(&s.project, "New issues", SignalKind::NewIssue, &[&s.email]).await?;
    for number in 1..=30 {
        let issue = issue(
            &s.project,
            &format!("Junk {number}"),
            Level::Fatal,
            IssueStatus::Unresolved,
        )
        .await?;
        let data = Some(json!({ "level": "fatal", "browser_key": true }));
        signal(&issue, SignalKind::NewIssue, None, None, data).await?;
    }
    let real = issue(&s.project, "The payment failed", Level::Error, IssueStatus::Unresolved).await?;
    signal(
        &real,
        SignalKind::NewIssue,
        None,
        None,
        Some(json!({ "level": "error" })),
    )
    .await?;

    assert_eq!(dispatch_json(&app).await["notifications"], 11);
    queue.assert_pushed_where::<SendAlertNotification>(|job| {
        job.message.issue.as_ref().is_some_and(|issue| issue.id == real.id)
    });
    app.travel(6.minutes());
    assert_eq!(dispatch_json(&app).await["notifications"], 1);
    assert_eq!(held_messages(&queue)[0].data["count"], 20);

    Ok(())
}

/// The field for the dispatcher does not go to a channel.
#[laravel::test]
async fn the_alert_of_a_browser_key_does_not_show_its_marker(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    rule(&s.project, "Regressions", SignalKind::Regression, &[&s.email]).await?;
    let spike = spike_rule(&s).await?;
    let issue = issue(&s.project, "Boom", Level::Fatal, IssueStatus::Unresolved).await?;
    let raise = json!({ "level": "fatal", "previous_level": "error", "browser_key": true });
    let count = json!({ "count": 20, "window_minutes": 60, "level": "fatal", "browser_key": true });
    signal(&issue, SignalKind::Regression, None, None, Some(raise)).await?;
    signal(&issue, SignalKind::Threshold, None, Some(spike.id), Some(count)).await?;

    assert_eq!(dispatch_json(&app).await["notifications"], 2);
    let data: Vec<Value> = queue
        .pushed::<SendAlertNotification>()
        .iter()
        .map(|job| job.message.data.clone())
        .collect();
    assert_eq!(
        data,
        [
            json!({ "level": "fatal", "previous_level": "error" }),
            json!({ "count": 20, "window_minutes": 60 }),
        ]
    );

    Ok(())
}

/// A bulk resolve of issues that are not corrected brings them all back. The rule sends 10 alerts and
/// one message with the count, and its link shows the issues.
#[laravel::test]
async fn a_rule_holds_the_regressions_after_the_limit(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    rule(&s.project, "Regressions", SignalKind::Regression, &[&s.email]).await?;
    for number in 1..=15 {
        let issue = issue(
            &s.project,
            &format!("Back {number}"),
            Level::Error,
            IssueStatus::Unresolved,
        )
        .await?;
        signal(&issue, SignalKind::Regression, None, None, None).await?;
    }

    assert_eq!(dispatch_json(&app).await["notifications"], 10);
    assert_eq!(held_messages(&queue).len(), 0);
    app.travel(6.minutes());
    assert_eq!(dispatch_json(&app).await["notifications"], 1);

    let held = held_messages(&queue).remove(0);
    assert_eq!(held.data["count"], 5);
    assert_eq!(held.headline(), "5 more alerts in Checkout");
    assert_eq!(
        named(&held),
        (11..=15)
            .map(|number| ("error".to_owned(), format!("Back {number}")))
            .collect::<Vec<_>>()
    );
    for text in [
        slack::payload(&held).to_string(),
        discord::payload(&held).to_string(),
        telegram::text(&held),
        AlertMail::new(held.clone()).subject(),
    ] {
        assert!(text.contains("Regressions"), "{text}");
        assert!(!text.to_lowercase().contains("new issue"), "{text}");
    }

    // The list has the unresolved issues with the last event first, so it starts with these issues.
    let url = held.url().expect("the link").to_owned();
    assert!(url.ends_with(&format!("/projects/{}/issues", s.project.id)), "{url}");
    let page = app
        .get(format!("/projects/{}/issues", s.project.id))
        .acting_as(&s.user)
        .await;
    for number in 11..=15 {
        assert!(page.text().contains(&format!("Back {number}")));
    }

    Ok(())
}

fn database_queue_app() -> Application {
    app::testing::configure()
        .with_env("QUEUE_CONNECTION", "database")
        .create()
}

/// The queue refuses the message. The count stays, and the next pass sends it.
#[laravel::test(app = database_queue_app)]
async fn a_failed_push_does_not_lose_the_count_of_the_held_alerts(app: Application) -> laravel::Result<()> {
    let s = setup().await?;
    rule(&s.project, "New issues", SignalKind::NewIssue, &[&s.email]).await?;
    new_issues(&s, 12).await?;
    assert_eq!(dispatch_json(&app).await["notifications"], 10);
    app.travel(6.minutes());

    db::query!("ALTER TABLE jobs RENAME TO jobs_away").statement().await?;
    let result = dispatch_json(&app).await;
    assert_eq!((&result["notifications"], &result["failed"]), (&json!(0), &json!(1)));

    db::query!("ALTER TABLE jobs_away RENAME TO jobs").statement().await?;
    assert_eq!(dispatch_json(&app).await["notifications"], 1);
    let last: String = db::query!("SELECT payload FROM jobs ORDER BY id DESC LIMIT 1")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(last.contains("alert.held"), "{last}");
    assert_eq!(dispatch_json(&app).await["notifications"], 0);

    Ok(())
}

/// The alerts of a slow day never wait: each window starts with the first alert after the last one.
#[laravel::test]
async fn a_window_with_no_held_alert_ends_with_no_message(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    rule(&s.project, "New issues", SignalKind::NewIssue, &[&s.email]).await?;

    for _ in 0..3 {
        new_issues(&s, 10).await?;
        assert_eq!(dispatch_json(&app).await["notifications"], 10);
        app.travel(6.minutes());
    }
    assert_eq!(dispatch_json(&app).await["notifications"], 0);
    assert_eq!(held_messages(&queue).len(), 0);

    Ok(())
}

/// The alerts that come between the end of the window and the next pass are in the count too.
#[laravel::test]
async fn a_long_storm_sends_a_count_for_each_window_and_loses_no_alert(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    rule(&s.project, "New issues", SignalKind::NewIssue, &[&s.email]).await?;

    for _ in 0..3 {
        new_issues(&s, 40).await?;
        dispatch_json(&app).await;
        app.travel(6.minutes());
    }
    dispatch_json(&app).await;

    let held = held_messages(&queue);
    let counts: Vec<i64> = held
        .iter()
        .filter_map(|message| message.data["count"].as_i64())
        .collect();
    let alone = queue.pushed::<SendAlertNotification>().len() - held.len();
    assert_eq!(alone, 30);
    assert_eq!(counts, [30, 30, 30]);

    Ok(())
}

#[laravel::test]
async fn each_rule_has_its_own_window(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    rule(&s.project, "All", SignalKind::NewIssue, &[&s.email]).await?;
    new_issues(&s, 12).await?;
    dispatch_json(&app).await;

    // The second rule did not send yet, so its alert goes out, with only its name.
    rule(&s.project, "Second", SignalKind::NewIssue, &[&s.webhook]).await?;
    new_issues(&s, 1).await?;
    assert_eq!(dispatch_json(&app).await["notifications"], 1);
    let jobs = queue.pushed::<SendAlertNotification>();
    let last = jobs.last().unwrap();
    assert_eq!(last.channel_id, s.webhook.id);
    assert_eq!(last.message.rule.as_ref().unwrap().name, "Second");

    app.travel(6.minutes());
    assert_eq!(dispatch_json(&app).await["notifications"], 1);
    assert_eq!(held_messages(&queue)[0].data["count"], 3);

    Ok(())
}

/// A person turned off the rule, so its count goes to nobody, and it does not come back later.
#[laravel::test]
async fn a_rule_that_is_off_sends_no_count(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    let mut rule = rule(&s.project, "New issues", SignalKind::NewIssue, &[&s.email]).await?;
    new_issues(&s, 12).await?;
    dispatch_json(&app).await;
    update!(rule { is_active: false }).await?;

    app.travel(6.minutes());
    assert_eq!(dispatch_json(&app).await["notifications"], 0);
    update!(rule { is_active: true }).await?;
    assert_eq!(dispatch_json(&app).await["notifications"], 0);
    assert_eq!(held_messages(&queue).len(), 0);

    Ok(())
}

/// A held alert starts the cooldown of its issue: the count told the person about it.
#[laravel::test]
async fn a_burst_of_a_threshold_rule_sends_the_count_and_keeps_the_cooldown_of_each_issue(
    app: Application,
) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    let spike = spike_rule(&s).await?;
    let mut issues = Vec::new();
    for number in 1..=13 {
        let issue = issue(
            &s.project,
            &format!("Burst {number}"),
            Level::Error,
            IssueStatus::Unresolved,
        )
        .await?;
        threshold_signal(&issue, &spike).await?;
        issues.push(issue);
    }

    assert_eq!(
        dispatch_json(&app).await,
        json!({ "signals": 13, "notifications": 10, "skipped": 3, "failed": 0 })
    );
    app.travel(6.minutes());
    assert_eq!(dispatch_json(&app).await["notifications"], 1);
    assert_eq!(held_messages(&queue)[0].data["count"], 3);

    app.travel(50.minutes());
    threshold_signal(&issues[10], &spike).await?;
    assert_eq!(dispatch_json(&app).await["notifications"], 0);

    app.travel(6.minutes());
    threshold_signal(&issues[10], &spike).await?;
    assert_eq!(dispatch_json(&app).await["notifications"], 1);

    Ok(())
}

#[laravel::test]
async fn each_threshold_rule_has_its_own_cooldown_and_zero_minutes_has_none(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let s = setup().await?;
    let spike = spike_rule(&s).await?;
    let other = spike_rule(&s).await?;
    let mut open = spike_rule(&s).await?;
    update!(open { cooldown_minutes: 0 }).await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;

    // The alert of the first rule does not start the cooldown of the second rule.
    threshold_signal(&issue, &spike).await?;
    threshold_signal(&issue, &other).await?;
    assert_eq!(dispatch_json(&app).await["notifications"], 2);

    for _ in 0..8 {
        threshold_signal(&issue, &open).await?;
    }
    assert_eq!(dispatch_json(&app).await["notifications"], 8);

    Ok(())
}

/// The ingest writes an escalation signal for each rise. `raise` is the levels before and after.
async fn escalation(issue: &Issue, raise: (&str, &str)) -> laravel::Result<IssueSignal> {
    signal(
        issue,
        SignalKind::Escalation,
        None,
        None,
        Some(json!({ "level": raise.1, "previous_level": raise.0 })),
    )
    .await
}

#[laravel::test]
async fn an_escalation_alerts_only_the_rules_whose_level_it_reaches(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    for (name, trigger, min_level) in [
        ("All levels", SignalKind::NewIssue, None),
        ("Info", SignalKind::NewIssue, Some(Level::Info)),
        ("Error", SignalKind::NewIssue, Some(Level::Error)),
        ("Fatal", SignalKind::NewIssue, Some(Level::Fatal)),
        ("Regression", SignalKind::Regression, Some(Level::Error)),
        ("Spike", SignalKind::Threshold, Some(Level::Error)),
    ] {
        let mut rule = rule(&s.project, name, trigger, &[&s.email]).await?;
        update!(rule { min_level }).await?;
    }
    let mut issue = issue(&s.project, "Boom", Level::Fatal, IssueStatus::Unresolved).await?;

    // Both signals wait when the issue is `fatal` already. Each rule matches one of them.
    escalation(&issue, ("warning", "error")).await?;
    escalation(&issue, ("error", "fatal")).await?;
    assert_eq!(dispatch_json(&app).await["notifications"], 2);
    for (rule, headline) in [
        ("Error", "Level raised from warning to error in Checkout"),
        ("Fatal", "Level raised from error to fatal in Checkout"),
    ] {
        queue.assert_pushed_where::<SendAlertNotification>(|job| {
            job.message.kind == "issue.escalation"
                && job.message.headline() == headline
                && job.message.rule.as_ref().is_some_and(|matched| matched.name == rule)
        });
    }

    // A resolved issue came back as a warning, and then it got worse.
    update!(issue { is_regression: true }).await?;
    escalation(&issue, ("warning", "error")).await?;
    dispatch_json(&app).await;
    queue.assert_pushed_where::<SendAlertNotification>(|job| {
        job.message
            .rule
            .as_ref()
            .is_some_and(|matched| matched.name == "Error, Regression")
    });

    // A muted issue and a resolved issue send nothing.
    for status in [IssueStatus::Muted, IssueStatus::Resolved] {
        update!(issue { status }).await?;
        escalation(&issue, ("warning", "fatal")).await?;
        assert_eq!(dispatch_json(&app).await["notifications"], 0);
    }

    Ok(())
}

/// The issue page opens on the newest event, which can be a `warning`. An alert for a rise or for a
/// threshold opens the event of the signal.
#[laravel::test]
async fn an_alert_about_one_event_links_to_that_event(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    let mut new_issues = rule(&s.project, "New issues", SignalKind::NewIssue, &[&s.email]).await?;
    update!(new_issues {
        min_level: Some(Level::Error)
    })
    .await?;
    rule(&s.project, "Regressions", SignalKind::Regression, &[&s.email]).await?;
    let spike = spike_rule(&s).await?;
    let issue = issue(&s.project, "Boom", Level::Fatal, IssueStatus::Unresolved).await?;
    let event = event(&issue, None, None).await?;
    let page = app::alerts::message::issue_url(issue.project_id, issue.id);
    let event_page = format!("{page}?event={}", event.event_id);
    let raise = json!({ "level": "fatal", "previous_level": "warning" });
    let count = json!({ "count": 20, "window_minutes": 60, "level": "fatal" });
    let known = Some(event.event_id);
    let deleted = Some(laravel::str::uuid());

    for (kind, event_id, rule_id, data, link) in [
        (SignalKind::Escalation, known, None, Some(&raise), &event_page),
        (SignalKind::Regression, known, None, Some(&raise), &event_page),
        (SignalKind::Threshold, known, Some(spike.id), Some(&count), &event_page),
        // No page shows a deleted event, so the alert links to the issue.
        (SignalKind::Escalation, deleted, None, Some(&raise), &page),
        (SignalKind::Regression, known, None, None, &page),
        (SignalKind::NewIssue, known, None, None, &page),
    ] {
        signal(&issue, kind, event_id, rule_id, data.cloned()).await?;
        assert_eq!(dispatch_json(&app).await["notifications"], 1, "{kind:?}");
        let jobs = queue.pushed::<SendAlertNotification>();
        let message = &jobs.last().unwrap().message;
        assert_eq!(message.url(), Some(link.as_str()), "{kind:?}");
        // The webhook receivers can use `issue.url` as a key, so it does not change.
        assert_eq!(message.issue.as_ref().unwrap().url, page);
        if kind == SignalKind::Threshold {
            assert_eq!(message.data, json!({ "count": 20, "window_minutes": 60 }));
        }
    }

    Ok(())
}

#[laravel::test]
async fn a_regression_that_raised_the_level_says_so(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    let mut new_issues = rule(&s.project, "New issues", SignalKind::NewIssue, &[&s.email]).await?;
    update!(new_issues {
        min_level: Some(Level::Error)
    })
    .await?;
    let issue = issue(&s.project, "Boom", Level::Fatal, IssueStatus::Unresolved).await?;
    let raise = json!({ "level": "fatal", "previous_level": "warning" });
    signal(&issue, SignalKind::Regression, None, None, Some(raise.clone())).await?;
    // The level did not increase, so a rule for new issues has nothing to say.
    signal(
        &issue,
        SignalKind::Regression,
        None,
        None,
        Some(json!({ "level": "fatal" })),
    )
    .await?;

    assert_eq!(dispatch_json(&app).await["notifications"], 1);
    queue.assert_pushed_where::<SendAlertNotification>(|job| {
        job.message.kind == "issue.regression"
            && job.message.data == raise
            && job.message.headline() == "Regression in Checkout, level raised from warning to fatal"
    });

    Ok(())
}

/// The alert says that the issue was muted, and why it is back.
#[laravel::test]
async fn an_issue_whose_mute_ended_says_why_it_is_back(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    rule(&s.project, "Regressions", SignalKind::Regression, &[&s.email]).await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    let worse = "12 times more frequent, 480 events in one hour";
    for (mute, reason) in [
        (json!({ "condition": "worse", "count": 480, "usual": 40 }), worse),
        (
            json!({ "condition": "worse", "count": 50, "usual": 0 }),
            "50 events in one hour",
        ),
        (json!({ "condition": "events", "count": 100 }), "100 more events"),
        (
            json!({ "condition": "date", "count": 37 }),
            "the time of the mute ended, 37 events while muted",
        ),
        (
            json!({ "condition": "date", "count": 0 }),
            "the time of the mute ended, no event while muted",
        ),
        (json!({ "condition": "date" }), "the time of the mute ended"),
    ] {
        let data = json!({ "mute": mute });
        signal(&issue, SignalKind::Regression, None, None, Some(data.clone())).await?;

        assert_eq!(dispatch_json(&app).await["notifications"], 1, "{reason}");
        queue.assert_pushed_where::<SendAlertNotification>(|job| {
            job.message.kind == "issue.regression"
                && job.message.data == data
                && job.message.headline() == format!("Muted issue came back in Checkout: {reason}")
        });
    }

    Ok(())
}

/// After the upgrade from v0.9.2, many old issues can get worse in the same minute.
#[laravel::test]
async fn the_alerts_for_a_rise_use_the_window_of_the_rule(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    let mut new_issues = rule(&s.project, "New issues", SignalKind::NewIssue, &[&s.email]).await?;
    update!(new_issues {
        min_level: Some(Level::Error)
    })
    .await?;
    for number in 1..=13 {
        let issue = issue(
            &s.project,
            &format!("Old {number}"),
            Level::Fatal,
            IssueStatus::Unresolved,
        )
        .await?;
        escalation(&issue, ("warning", "fatal")).await?;
    }

    assert_eq!(
        dispatch_json(&app).await,
        json!({ "signals": 13, "notifications": 10, "skipped": 3, "failed": 0 })
    );
    app.travel(6.minutes());
    assert_eq!(dispatch_json(&app).await["notifications"], 1);
    assert_eq!(held_messages(&queue)[0].data["count"], 3);

    Ok(())
}

/// An issue rises to the level of a regression rule one time for each resolve, so each issue gives
/// one alert.
#[laravel::test]
async fn a_regression_rule_alerts_for_each_issue_that_came_back_and_got_worse(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    let mut regressions = rule(&s.project, "Regressions", SignalKind::Regression, &[&s.email]).await?;
    update!(regressions {
        min_level: Some(Level::Fatal)
    })
    .await?;
    for number in 1..=9 {
        let mut issue = issue(
            &s.project,
            &format!("Back {number}"),
            Level::Fatal,
            IssueStatus::Unresolved,
        )
        .await?;
        update!(issue { is_regression: true }).await?;
        signal(
            &issue,
            SignalKind::Regression,
            None,
            None,
            Some(json!({ "level": "warning" })),
        )
        .await?;
        escalation(&issue, ("warning", "fatal")).await?;
    }

    assert_eq!(
        dispatch_json(&app).await,
        json!({ "signals": 18, "notifications": 9, "skipped": 9, "failed": 0 })
    );
    assert_eq!(held_messages(&queue).len(), 0);

    Ok(())
}

/// A pass read the signal, then another dispatcher sent it. A late mark of the first pass must not
/// open the signal again.
#[laravel::test]
async fn a_late_mark_does_not_change_a_processed_signal(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let s = setup().await?;
    rule(&s.project, "All", SignalKind::NewIssue, &[&s.email]).await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    let read = signal(&issue, SignalKind::NewIssue, None, None, None).await?;
    assert_eq!(dispatch_json(&app).await["notifications"], 1);

    dispatcher::write_mark(read.id, read.attempts, false).await?;

    assert!(fresh(&read).await.processed_at.is_some());
    assert_eq!(dispatch_json(&app).await["signals"], 0);

    Ok(())
}

/// A dispatcher that stops for more than 2 minutes loses its lock, but it still has the signals that
/// it read. Both passes here read the signal before one of them sends it.
#[laravel::test]
async fn two_dispatchers_with_the_same_signal_send_one_alert(_app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    rule(&s.project, "All", SignalKind::NewIssue, &[&s.email]).await?;
    let issue = issue(&s.project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    let signal = signal(&issue, SignalKind::NewIssue, None, None, None).await?;
    let lock = cache::lock(LOCK, 120.seconds())?;
    assert!(lock.acquire().await?);

    let (first, second) = tokio::join!(dispatcher::run_holding(&lock, 500), dispatcher::run_holding(&lock, 500));
    let (first, second) = (first?, second?);

    assert_eq!(first.signals + second.signals, 2, "both passes read the signal");
    assert_eq!(first.notifications + second.notifications, 1);
    assert_eq!(first.failed + second.failed, 0);
    queue.assert_pushed_times::<SendAlertNotification>(1);
    let marked = fresh(&signal).await;
    assert!(marked.processed_at.is_some());
    assert_eq!(marked.attempts, 1);
    lock.release().await?;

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
    let message = AlertMessage::test(&s.webhook);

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
    let message = AlertMessage::test(&s.webhook);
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
