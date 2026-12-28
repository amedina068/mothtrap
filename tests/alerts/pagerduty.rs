//! The PagerDuty channel: the form, the stored config, the events, the errors, the "Send a test" button,
//! and the incidents that open with an alert and close with the issue.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::alerts_support::{
    assert_secret_not_flashed, channel, event, fake_http, flash, issue, rule, signal, workspace,
};
use app::actions::issues::{IssueStateChange, change_many, change_one};
use app::actions::{alert_incidents, unmute_issues};
use app::alerts::dispatcher;
use app::alerts::message::{AlertMessage, EventPart, HeldAlerts, IssuePart, ProjectPart, RulePart};
use app::alerts::senders::{pagerduty, webhook};
use app::alerts::webhook_http::{FakeAnswer, WebhookHttp};
use app::jobs::CloseIncidents;
use app::jobs::send_alert_notification::SendAlertNotification;
use app::models::{
    AlertRule, Issue, IssueId, IssueStatus, Level, NotificationChannel, Organization, Project, ProjectId, Role,
    SignalKind, User,
};
use laravel::db;
use laravel::model::update;
use laravel::queue;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tokio::sync::Notify;

const KEY: &str = "e93facc04764012d7bfb002500d5d1a6";
const NEW_KEY: &str = "0123456789abcdef0123456789abcdef";

const WRONG_KEY: &str = "PagerDuty refused the event (HTTP 400). Copy the integration key from the Events API v2 integration of your service again, and check the service region.";

pub struct Setup {
    pub user: User,
    pub organization: Organization,
    pub project: Project,
    pub channel: NotificationChannel,
    pub issue: Issue,
}

pub async fn pagerduty_channel(organization: &Organization, name: &str) -> laravel::Result<NotificationChannel> {
    channel(
        organization,
        "pagerduty",
        name,
        json!({ "routing_key": KEY, "region": "us" }),
    )
    .await
}

pub async fn setup() -> laravel::Result<Setup> {
    let (user, project, organization) = workspace(Role::Owner).await?;
    // Remove the default rule, so each test sets its own rules.
    AlertRule::query()
        .filter(AlertRule::project_id.eq(project.id))
        .delete()
        .await?;
    let channel = pagerduty_channel(&organization, "On call").await?;
    let issue = issue(&project, "The payment failed", Level::Error, IssueStatus::Unresolved).await?;

    Ok(Setup {
        user,
        organization,
        project,
        channel,
        issue,
    })
}

impl Setup {
    /// The job of an alert of the first issue.
    pub fn alert(&self, kind: &str) -> SendAlertNotification {
        self.alert_of(&self.issue, kind)
    }

    pub fn alert_of(&self, issue: &Issue, kind: &str) -> SendAlertNotification {
        SendAlertNotification {
            channel_id: self.channel.id,
            message: message_of(&self.project, issue, kind),
        }
    }

    pub async fn set_status(&self, issue: &Issue, status: IssueStatus) -> laravel::Result<()> {
        change_one(&self.project, issue.id, &self.user, &status_change(status)).await?;

        Ok(())
    }

    pub async fn stored(&self) -> laravel::Result<NotificationChannel> {
        Ok(self.channel.fresh().await?.expect("the channel exists"))
    }
}

fn message_of(project: &Project, issue: &Issue, kind: &str) -> AlertMessage {
    let mut message = message(&issue.title, "prod");
    message.kind = kind.to_owned();
    message.delivery_id = laravel::str::uuid().to_string();
    message.project = Some(ProjectPart {
        id: project.id,
        name: project.name.clone(),
    });
    message.issue.as_mut().unwrap().id = issue.id;

    message
}

fn message(title: &str, environment: &str) -> AlertMessage {
    AlertMessage {
        kind: "issue.new".to_owned(),
        delivery_id: "d-1".to_owned(),
        created_at: "2026-12-11T10:00:00Z".to_owned(),
        project: Some(ProjectPart {
            id: ProjectId::new(1),
            name: "Checkout".to_owned(),
        }),
        issue: Some(IssuePart {
            id: IssueId::new(7),
            title: title.to_owned(),
            culprit: Some("app/Billing/Charge.php in charge".to_owned()),
            level: "error".to_owned(),
            status: "unresolved".to_owned(),
            times_seen: 1234,
            first_seen: Some("2026-12-11T09:00:00Z".to_owned()),
            last_seen: Some("2026-12-11T10:00:00Z".to_owned()),
            url: "http://localhost:8080/projects/1/issues/7".to_owned(),
        }),
        event: Some(EventPart {
            event_id: Some("e-1".to_owned()),
            environment: Some(environment.to_owned()),
            release: Some("v1.2.3".to_owned()),
            url: None,
        }),
        rule: Some(RulePart {
            name: "New issues".to_owned(),
        }),
        data: json!([]),
    }
}

fn bodies(http: &WebhookHttp) -> Vec<Value> {
    http.sent()
        .iter()
        .map(|request| serde_json::from_str(&request.body).unwrap())
        .collect()
}

/// The events that PagerDuty got: the action and the key of each.
pub fn events(http: &WebhookHttp) -> Vec<(String, String)> {
    let text = |value: &Value| value.as_str().unwrap().to_owned();

    bodies(http)
        .iter()
        .map(|body| (text(&body["event_action"]), text(&body["dedup_key"])))
        .collect()
}

pub async fn open_incidents() -> laravel::Result<u64> {
    db::table("alert_incidents").count().await
}

/// The keys of the closes that wait, the oldest first.
pub async fn waiting() -> laravel::Result<Vec<String>> {
    db::query!("SELECT dedup_key FROM alert_incident_closes ORDER BY id")
        .select_as::<String>()
        .await
}

pub fn status_change(status: IssueStatus) -> IssueStateChange {
    IssueStateChange {
        status: Some(status),
        in_release: None,
        in_next_release: false,
        muted_until: None,
        mute_end: None,
        changes_assignee: false,
        assignee_id: None,
    }
}

// The form and the config.

#[laravel::test]
async fn an_admin_pastes_one_key(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, _, organization) = workspace(Role::Admin).await?;

    app.post("/channels")
        .acting_as(&user)
        .json(json!({ "type": "pagerduty", "name": "On call", "routing_key": format!(" {KEY} ") }))
        .await
        .assert_redirect()
        .assert_valid(&["type", "name", "routing_key", "region"]);

    let saved = NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(organization.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(saved.channel_type, "pagerduty");
    assert_eq!(*saved.config, json!({ "routing_key": KEY, "region": "us" }));

    let response = app.get("/channels").acting_as(&user).await;
    response
        .assert_inertia()
        .equals("channels.0.type", "pagerduty")
        .equals("channels.0.target", "events.pagerduty.com")
        .equals(
            "channels.0.editable",
            json!({ "routing_key": { "value": null, "set": true }, "region": { "value": "us", "set": true } }),
        )
        .equals("fields.pagerduty.0.name", "routing_key")
        .equals("fields.pagerduty.0.secret", true)
        .equals("fields.pagerduty.1.name", "region")
        .equals("fields.pagerduty.1.input", "select")
        .equals("fields.pagerduty.1.options.0.value", "us")
        .equals("fields.pagerduty.1.options.1.value", "eu");
    assert!(!response.text().contains(KEY));

    Ok(())
}

#[laravel::test]
async fn the_key_and_the_region_are_checked(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, _, _) = workspace(Role::Owner).await?;

    for (key, region, field) in [
        ("", "us", "routing_key"),
        ("short", "us", "routing_key"),
        ("e93facc04764012d7bfb002500d5d1a", "us", "routing_key"),
        ("e93facc04764012d7bfb002500d5d1a66", "us", "routing_key"),
        ("e93facc04764012d7bfb 02500d5d1a6", "us", "routing_key"),
        ("https://events.pagerduty.com/abc", "us", "routing_key"),
        (KEY, "mars", "region"),
    ] {
        app.post("/channels")
            .acting_as(&user)
            .json(json!({ "type": "pagerduty", "name": "P", "routing_key": key, "region": region }))
            .await
            .assert_invalid(&[field]);
    }

    assert_eq!(NotificationChannel::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn an_invalid_form_does_not_flash_the_key(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let s = setup().await?;

    let response = app
        .patch(format!("/channels/{}", s.channel.id))
        .acting_as(&s.user)
        .from("/channels")
        .form([("name", ""), ("routing_key", NEW_KEY), ("region", "eu")])
        .await;

    response.assert_invalid(&["name"]);
    assert_secret_not_flashed(&response, "routing_key", NEW_KEY);

    Ok(())
}

#[laravel::test]
async fn an_update_keeps_the_values_that_the_form_leaves_empty(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let s = setup().await?;

    for form in [
        json!({ "name": "Renamed", "routing_key": "", "region": "eu" }),
        json!({ "name": "Renamed" }),
    ] {
        app.patch(format!("/channels/{}", s.channel.id))
            .acting_as(&s.user)
            .json(form)
            .await
            .assert_redirect()
            .assert_valid(&["routing_key", "region"]);

        assert_eq!(*s.stored().await?.config, json!({ "routing_key": KEY, "region": "eu" }));
    }

    Ok(())
}

/// PagerDuty ignores a close with another key, so the person must know about the open incidents.
#[laravel::test]
async fn a_new_key_tells_the_person_about_the_open_incidents(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;
    let save = async |key: &str| {
        let response = app
            .patch(format!("/channels/{}", s.channel.id))
            .acting_as(&s.user)
            .json(json!({ "name": "On call", "routing_key": key }))
            .await;

        flash(&response)["toast"]["type"].clone()
    };

    assert_eq!(save(NEW_KEY).await, "success");
    app.job(s.alert("issue.new")).await.assert_succeeded();
    assert_eq!(save(NEW_KEY).await, "success");
    assert_eq!(save(KEY).await, "warning");

    // PagerDuty did not take the close, so the incident is still open there.
    http.answer(FakeAnswer::Status(503, String::new()));
    s.set_status(&s.issue, IssueStatus::Resolved).await?;
    assert_eq!(open_incidents().await?, 0);
    assert_eq!(save(NEW_KEY).await, "warning");

    Ok(())
}

// The events.

#[laravel::test]
fn the_event_has_the_documented_shape() {
    let body = pagerduty::trigger(&message("RuntimeException: The payment failed", "prod"), KEY, "k-1");

    assert_eq!(
        body,
        json!({
            "routing_key": KEY,
            "event_action": "trigger",
            "dedup_key": "k-1",
            "payload": {
                "summary": "New issue in Checkout: RuntimeException: The payment failed",
                "source": "Checkout (prod)",
                "severity": "error",
                "timestamp": "2026-12-11T10:00:00Z",
                "class": "issue.new",
                "group": "Checkout",
                "custom_details": {
                    "Level": "error",
                    "Culprit": "app/Billing/Charge.php in charge",
                    "Environment": "prod",
                    "Release": "v1.2.3",
                    "Events": "1,234",
                    "Rule": "New issues",
                },
            },
            "links": [{ "href": "http://localhost:8080/projects/1/issues/7", "text": "Open the issue" }],
            "client": "Mothtrap",
            "client_url": "http://localhost:8080/projects/1/issues/7",
        })
    );
    assert_eq!(
        pagerduty::close(KEY, "k-1"),
        json!({ "routing_key": KEY, "event_action": "resolve", "dedup_key": "k-1" })
    );
}

#[laravel::test]
fn each_level_has_a_severity_of_pagerduty() {
    for (level, severity) in [
        ("fatal", "critical"),
        ("critical", "critical"),
        ("error", "error"),
        ("warning", "warning"),
        ("info", "info"),
        ("debug", "info"),
    ] {
        let mut alert = message("Boom", "prod");
        alert.issue.as_mut().unwrap().level = level.to_owned();

        assert_eq!(pagerduty::trigger(&alert, KEY, "k")["payload"]["severity"], severity);
    }
}

#[laravel::test]
fn a_very_long_event_is_cut_and_stays_small() {
    for unit in ["x", "日", "😀", "\"", "\u{1}", "&"] {
        let long = unit.repeat(200_000);
        let mut alert = message(&long, &long);
        alert.project.as_mut().unwrap().name = long.clone();
        alert.issue.as_mut().unwrap().culprit = Some(long.clone());
        alert.event.as_mut().unwrap().release = Some(long.clone());
        alert.rule = Some(RulePart { name: long });

        let body = pagerduty::trigger(&alert, KEY, "k");
        let summary = body["payload"]["summary"].as_str().unwrap();
        let bytes = body.to_string().len();

        assert!(summary.chars().count() <= 1024, "{unit}");
        assert!(!summary.is_empty(), "{unit}");
        assert!(!body["payload"]["source"].as_str().unwrap().is_empty(), "{unit}");
        assert!(bytes < 64 * 1024, "{unit}: {bytes}");
        assert_eq!(body["links"][0]["href"], "http://localhost:8080/projects/1/issues/7");
    }
}

#[laravel::test]
fn an_event_with_a_very_long_url_has_no_link() {
    let mut alert = message("Boom", "prod");
    alert.issue.as_mut().unwrap().url = format!("http://localhost:8080/{}", "x".repeat(600_000));

    let body = pagerduty::trigger(&alert, KEY, "k");

    assert_eq!(body["links"], json!([]));
    assert_eq!(body.get("client_url"), None);
}

#[laravel::test]
async fn the_send_uses_the_host_of_the_region_and_hides_the_key(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;
    app.job(s.alert("issue.new")).await.assert_succeeded();
    let mut channel = s.stored().await?;
    update!(channel {
        config: json!({ "routing_key": KEY, "region": "eu" })
    })
    .await?;
    app.job(s.alert("issue.regressed")).await.assert_succeeded();

    let sent = http.sent();
    assert_eq!(sent[0].url.as_str(), "https://events.pagerduty.com/v2/enqueue");
    assert_eq!(sent[1].url.as_str(), "https://events.eu.pagerduty.com/v2/enqueue");
    assert_eq!(
        sent[1].pin.as_ref().map(|pin| pin.host.as_str()),
        Some("events.eu.pagerduty.com")
    );
    assert!(sent[0].body.contains(KEY));
    assert!(!format!("{:?}", sent[0]).contains(KEY));

    Ok(())
}

// The errors.

#[laravel::test]
async fn each_error_says_what_to_do(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let http = fake_http(&app);

    for (answer, message) in [
        (
            FakeAnswer::Status(400, format!(r#"{{"status":"invalid event","errors":["{KEY}"]}}"#)),
            WRONG_KEY,
        ),
        (
            FakeAnswer::Status(429, String::new()),
            "PagerDuty returned HTTP 429. It limits the rate of events. Try again in a minute.",
        ),
        (
            FakeAnswer::Status(503, String::new()),
            "PagerDuty returned HTTP 503. The destination has a problem. Try again later.",
        ),
        (
            FakeAnswer::Status(403, String::new()),
            "PagerDuty returned HTTP 403. Check the integration key and the service region.",
        ),
        (
            FakeAnswer::ConnectionError,
            "PagerDuty did not answer in time, or Mothtrap could not connect to it. Check the network of this server, then try again.",
        ),
    ] {
        http.answer(answer);
        let s = setup().await?;

        let response = app
            .post(format!("/channels/{}/test", s.channel.id))
            .acting_as(&s.user)
            .await;

        assert_eq!(
            flash(&response)["toast"],
            json!({ "type": "error", "message": message })
        );
        assert_eq!(s.stored().await?.last_error.as_deref(), Some(message));
    }

    Ok(())
}

#[laravel::test]
async fn a_wrong_key_fails_with_no_retry_and_a_server_error_retries(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;

    for (status, retry) in [(400, "retry: false"), (500, "retry: true"), (503, "retry: true")] {
        http.answer(FakeAnswer::Status(status, String::new()));

        let result = app.job(s.alert("issue.new")).await;
        result.assert_failed();
        assert!(format!("{result:?}").contains(retry), "{status}: {result:?}");
        assert!(!format!("{result:?}").contains(KEY), "{result:?}");
    }

    Ok(())
}

#[laravel::test]
async fn a_rate_limit_releases_the_alert_for_a_minute(app: Application) -> laravel::Result<()> {
    fake_http(&app).answer(FakeAnswer::Status(429, String::new()));
    let s = setup().await?;

    app.job(s.alert("issue.new"))
        .await
        .assert_released_after(Duration::from_secs(60));

    Ok(())
}

// The "Send a test" button.

#[laravel::test]
async fn a_test_opens_an_incident_and_closes_it(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;

    let response = app
        .post(format!("/channels/{}/test", s.channel.id))
        .acting_as(&s.user)
        .await;

    assert_eq!(
        flash(&response)["toast"],
        json!({ "type": "success", "message": "PagerDuty accepted the test of On call and closes the test incident." })
    );
    let events = events(&http);
    assert_eq!(events.len(), 2);
    assert_eq!((events[0].0.as_str(), events[1].0.as_str()), ("trigger", "resolve"));
    assert_eq!(events[0].1, events[1].1);
    let payload = &bodies(&http)[0]["payload"];
    assert_eq!(payload["severity"], "info");
    assert_eq!(payload["source"], "Mothtrap");
    let summary = payload["summary"].as_str().unwrap();
    assert!(summary.ends_with("Mothtrap closes this incident now."), "{summary}");
    assert_eq!(open_incidents().await?, 0);

    Ok(())
}

/// PagerDuty can have the event when only its answer is lost.
#[laravel::test]
async fn a_test_with_no_answer_adds_a_close(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let http = fake_http(&app);
    http.answer(FakeAnswer::ConnectionError);
    let s = setup().await?;

    app.post(format!("/channels/{}/test", s.channel.id))
        .acting_as(&s.user)
        .await;

    assert_eq!(waiting().await?, [events(&http)[0].1.clone()]);
    queue.assert_pushed_times::<CloseIncidents>(1);

    Ok(())
}

// The incident of an issue.

#[laravel::test]
async fn each_alert_of_an_open_issue_goes_to_one_incident(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;
    let second = pagerduty_channel(&s.organization, "Second").await?;
    let other = issue(&s.project, "Another", Level::Error, IssueStatus::Unresolved).await?;

    for kind in ["issue.new", "issue.regressed", "issue.threshold", "issue.escalated"] {
        app.job(s.alert(kind)).await.assert_succeeded();
    }
    let keys: Vec<String> = events(&http).into_iter().map(|(_, key)| key).collect();
    assert_eq!(keys.len(), 4);
    assert!(keys.iter().all(|key| *key == keys[0]), "{keys:?}");
    assert!(keys[0].len() <= 255);
    assert_eq!(open_incidents().await?, 1);

    app.job(SendAlertNotification {
        channel_id: second.id,
        ..s.alert("issue.new")
    })
    .await
    .assert_succeeded();
    app.job(s.alert_of(&other, "issue.new")).await.assert_succeeded();

    let events = events(&http);
    assert_ne!(events[4].1, keys[0]);
    assert_ne!(events[5].1, keys[0]);
    assert_eq!(open_incidents().await?, 3);

    Ok(())
}

#[laravel::test]
async fn the_dispatcher_opens_the_incident_of_a_new_issue(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;
    rule(&s.project, "New issues", SignalKind::NewIssue, &[&s.channel]).await?;
    let event = event(&s.issue, Some("prod"), None).await?;
    signal(&s.issue, SignalKind::NewIssue, Some(event.event_id), None, None).await?;

    dispatcher::run(500).await?;

    assert_eq!(events(&http).len(), 1);
    assert_eq!(bodies(&http)[0]["payload"]["source"], "Checkout (prod)");
    assert_eq!(open_incidents().await?, 1);

    Ok(())
}

#[laravel::test]
async fn each_change_that_ends_the_work_closes_the_incident(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;
    let abilities = ["issues:write".to_owned(), "issues:delete".to_owned()];
    let token = app::services::api_tokens::create_token(&s.user, "agent", &abilities, None)
        .await?
        .expect("the token request is valid")
        .plain_text;
    let list = format!("/projects/{}/issues", s.project.id);
    let bulk = format!("{list}/bulk");

    for case in [
        "resolve",
        "mute",
        "bulk resolve",
        "API resolve",
        "delete",
        "bulk delete",
        "discard",
        "API delete",
    ] {
        let issue = issue(&s.project, case, Level::Error, IssueStatus::Unresolved).await?;
        app.job(s.alert_of(&issue, "issue.new")).await.assert_succeeded();
        assert_eq!(open_incidents().await?, 1, "{case}");

        let page = format!("{list}/{}", issue.id);
        let status = format!("{page}/status");
        let api = format!("/api/v1/issues/{}", issue.id);
        let request = match case {
            "resolve" => app.post(status).json(json!({ "status": "resolved" })),
            "mute" => app.post(status).json(json!({ "status": "muted" })),
            "bulk resolve" => app.post(&bulk).json(json!({ "ids": [issue.id], "status": "resolved" })),
            "API resolve" => app.patch(api).json(json!({ "status": "resolved" })),
            "delete" => app.delete(page).json(json!({})),
            "bulk delete" => app.delete(&bulk).json(json!({ "ids": [issue.id] })),
            "discard" => app.delete(page).json(json!({ "discard": true })),
            _ => app.delete(api),
        };
        if case.starts_with("API") {
            request.token(&token).await;
        } else {
            request.acting_as(&s.user).await;
        }

        let events = events(&http);
        let (trigger, resolve) = (&events[events.len() - 2], &events[events.len() - 1]);
        assert_eq!(
            (trigger.0.as_str(), resolve.0.as_str()),
            ("trigger", "resolve"),
            "{case}"
        );
        assert_eq!(trigger.1, resolve.1, "{case}");
        assert_eq!(open_incidents().await?, 0, "{case}");
    }

    Ok(())
}

/// An assignment does not end the work, and a new incident after a close has a new key.
#[laravel::test]
async fn a_new_incident_after_a_close_has_a_new_key(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;
    app.job(s.alert("issue.new")).await.assert_succeeded();

    let assign = IssueStateChange {
        status: None,
        changes_assignee: true,
        assignee_id: Some(s.user.id),
        ..status_change(IssueStatus::Unresolved)
    };
    change_one(&s.project, s.issue.id, &s.user, &assign).await?;
    assert_eq!(open_incidents().await?, 1);

    s.set_status(&s.issue, IssueStatus::Resolved).await?;
    s.set_status(&s.issue, IssueStatus::Unresolved).await?;
    app.job(s.alert("issue.regressed")).await.assert_succeeded();

    let events = events(&http);
    assert_eq!(events.len(), 3);
    assert_ne!(events[0].1, events[2].1);

    Ok(())
}

/// The rules decide what comes after the end of a mute. The alert of the regression opens an incident.
#[laravel::test]
async fn the_end_of_a_mute_opens_an_incident_through_the_rules(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;
    rule(&s.project, "Regressions", SignalKind::Regression, &[&s.channel]).await?;
    let mute = IssueStateChange {
        muted_until: Some(laravel::now().timestamp() + 1.hours()),
        ..status_change(IssueStatus::Muted)
    };
    change_one(&s.project, s.issue.id, &s.user, &mute).await?;
    app.job(s.alert("issue.new")).await.assert_succeeded();
    assert!(http.sent().is_empty());

    app.travel(2.hours());
    assert_eq!(unmute_issues::unmute_issues().await?, 1);
    dispatcher::run(500).await?;

    assert_eq!(events(&http).len(), 1);
    assert_eq!(open_incidents().await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_bulk_change_does_the_same_statements_for_each_count_of_incidents(_app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let s = setup().await?;
    let mut ids = Vec::new();
    for number in 0..51 {
        let issue = issue(&s.project, &format!("I{number}"), Level::Error, IssueStatus::Unresolved).await?;
        alert_incidents::open(s.channel.id, issue.id)
            .await?
            .expect("an incident");
        ids.push(issue.id);
    }

    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = Arc::clone(&log);
    db::listen(move |query| sink.lock().unwrap().push(query.sql.to_lowercase()));
    let statements = || {
        let queries = std::mem::take(&mut *log.lock().unwrap());

        queries.iter().filter(|sql| sql.contains("alert_incident")).count()
    };

    let resolve = status_change(IssueStatus::Resolved);
    change_many(&s.project, &ids[..1], &s.user, &resolve).await?;
    assert_eq!(statements(), 2);
    change_many(&s.project, &ids[1..], &s.user, &resolve).await?;
    assert_eq!(statements(), 2);
    // One run sends all the closes, so the second change adds no job.
    queue.assert_pushed_times::<CloseIncidents>(1);

    // With no open incident, the cost is one statement and no job.
    change_many(&s.project, &ids, &s.user, &status_change(IssueStatus::Muted)).await?;
    assert_eq!(statements(), 1);
    queue.assert_pushed_times::<CloseIncidents>(1);
    assert_eq!(waiting().await?.len(), 51);

    Ok(())
}

// The paused and the deleted channel.

#[laravel::test]
async fn a_paused_channel_opens_no_incident_and_still_closes_one(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;
    app.job(s.alert("issue.new")).await.assert_succeeded();
    let mut channel = s.stored().await?;
    update!(channel { is_active: false }).await?;

    app.job(s.alert("issue.threshold")).await.assert_succeeded();
    assert_eq!(events(&http).len(), 1);

    s.set_status(&s.issue, IssueStatus::Resolved).await?;
    assert_eq!(events(&http)[1].0, "resolve");

    Ok(())
}

#[laravel::test]
async fn a_deleted_channel_leaves_its_incidents(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;
    app.job(s.alert("issue.new")).await.assert_succeeded();
    alert_incidents::close_unless_open(s.channel.id, "k").await?;
    assert_eq!(events(&http).len(), 2);

    app.delete(format!("/channels/{}", s.channel.id))
        .acting_as(&s.user)
        .await
        .assert_redirect();

    assert_eq!(open_incidents().await?, 0);
    alert_incidents::close_unless_open(s.channel.id, "k").await?;
    app.job(CloseIncidents {}).await.assert_succeeded();
    assert_eq!(waiting().await?.len(), 0);
    assert_eq!(events(&http).len(), 2);

    Ok(())
}

// The races.

/// The retry of an alert can wait 5 minutes. A person can take care of the issue in that time.
#[laravel::test]
async fn a_late_alert_of_a_closed_issue_opens_no_incident(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;

    for case in ["resolved", "muted", "deleted"] {
        let issue = issue(&s.project, case, Level::Error, IssueStatus::Unresolved).await?;
        http.answer(FakeAnswer::Status(503, String::new()));
        app.job(s.alert_of(&issue, "issue.new")).await.assert_failed();
        let error = s.stored().await?.last_error;
        assert!(error.is_some());

        let _queue = queue::fake();
        match case {
            "resolved" => s.set_status(&issue, IssueStatus::Resolved).await?,
            "muted" => s.set_status(&issue, IssueStatus::Muted).await?,
            _ => {
                app.delete(format!("/projects/{}/issues/{}", s.project.id, issue.id))
                    .acting_as(&s.user)
                    .json(json!({}))
                    .await;
            }
        }
        // PagerDuty can have the event of the failed send, so the close goes out.
        assert_eq!(waiting().await?, [events(&http).last().unwrap().1.clone()]);
        db::table("alert_incident_closes").delete().await?;

        http.answer(FakeAnswer::Status(202, String::new()));
        let before = http.sent().len();
        app.job(s.alert_of(&issue, "issue.new")).await.assert_succeeded();
        assert_eq!(http.sent().len(), before, "{case}");
        assert_eq!(open_incidents().await?, 0, "{case}");
        // Nothing went out, so the old failure stays.
        assert_eq!(s.stored().await?.last_error, error, "{case}");
    }

    Ok(())
}

/// The close reaches PagerDuty while the alert is on its way. The alert closes the incident again.
#[laravel::test]
async fn a_close_during_the_send_closes_again_after_the_send(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let http = fake_http(&app);
    let s = setup().await?;
    let answer = Arc::new(Notify::new());
    http.answer(FakeAnswer::AcceptedAfter(Arc::clone(&answer)));

    let resolve = async {
        while http.sent().is_empty() {
            tokio::task::yield_now().await;
        }
        s.set_status(&s.issue, IssueStatus::Resolved).await?;
        assert_eq!(waiting().await?.len(), 1);
        answer.notify_one();

        laravel::Result::<()>::Ok(())
    };
    let send = async { app.job(s.alert("issue.new")).await };
    let (sent, resolved) = tokio::join!(send, resolve);
    sent.assert_succeeded();
    resolved?;

    let key = events(&http)[0].1.clone();
    assert_eq!(waiting().await?, [key.clone(), key]);
    assert_eq!(open_incidents().await?, 0);

    Ok(())
}

// The held alerts.

#[laravel::test]
async fn the_held_alerts_of_a_rule_go_to_one_incident(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let s = setup().await?;
    let first = rule(&s.project, "First", SignalKind::NewIssue, &[&s.channel]).await?;
    let second = rule(&s.project, "Second", SignalKind::NewIssue, &[&s.channel]).await?;
    let held = |rule: &AlertRule| {
        let alerts = HeldAlerts {
            count: 290,
            window_minutes: 5,
            issues: &[],
        };

        AlertMessage::held(&s.project, rule, &alerts)
    };

    for rule in [&first, &first, &second] {
        app.job(SendAlertNotification {
            channel_id: s.channel.id,
            message: held(rule),
        })
        .await
        .assert_succeeded();
    }

    let events = events(&http);
    assert_eq!(events[0].1, events[1].1);
    assert_ne!(events[0].1, events[2].1);
    assert!(events[0].1.len() <= 255);
    assert_eq!(
        bodies(&http)[0]["payload"]["summary"],
        "290 more alerts in Checkout. Mothtrap cannot close this incident. Close it in PagerDuty."
    );
    assert_eq!(open_incidents().await?, 0);

    // The webhook body keeps its shape.
    let body: Value = serde_json::from_str(&webhook::body(&held(&first)).unwrap()).unwrap();
    assert_eq!(body["data"].get("rule_id"), None);
    assert_eq!(body["data"]["count"], 290);

    Ok(())
}
