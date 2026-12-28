//! Shared setup of the alert tests: a workspace, issues, events, signals and channels.
#![allow(dead_code, reason = "each test binary uses only a part of these helpers")]

use app::actions::create_project::create_project;
use app::alerts::webhook_http::WebhookHttp;
use app::models::{
    AlertRule, AlertRuleChannel, Event, Issue, IssueSignal, IssueStatus, Level, NotificationChannel, Organization,
    OrganizationUser, Project, Role, SignalKind, User,
};
use laravel::model::create;
use laravel::str::Uuid;
use laravel::testing::prelude::*;
use serde_json::Value;

/// A user with a role in a new organization, and one project.
pub async fn workspace(role: Role) -> laravel::Result<(User, Project, Organization)> {
    let user = User::factory().create().await?;
    let organization = create!(Organization {
        name: "Acme",
        slug: laravel::str::random(8).to_lowercase(),
    })
    .await?;

    create!(OrganizationUser {
        organization_id: organization.id,
        user_id: user.id,
        role,
    })
    .await?;

    let project = create_project(&organization, "Checkout", None).await?;

    Ok((user, project, organization))
}

/// Another organization with nothing in it.
pub async fn other_organization() -> laravel::Result<Organization> {
    create!(Organization {
        name: "Other",
        slug: laravel::str::random(8).to_lowercase(),
    })
    .await
}

pub async fn channel(
    organization: &Organization,
    kind: &str,
    name: &str,
    config: Value,
) -> laravel::Result<NotificationChannel> {
    create!(NotificationChannel {
        organization_id: organization.id,
        channel_type: kind,
        name,
        config,
        is_active: true,
    })
    .await
}

pub async fn issue(project: &Project, title: &str, level: Level, status: IssueStatus) -> laravel::Result<Issue> {
    let now = laravel::now().timestamp();

    create!(Issue {
        project_id: project.id,
        fingerprint: laravel::str::random(32),
        secondary_hash: None::<String>,
        title,
        culprit: Some("app/Http/Controllers/CartController.php in store"),
        level,
        platform: None::<String>,
        status,
        regressed_at: None::<laravel::time::Timestamp>,
        resolved_at: None::<laravel::time::Timestamp>,
        resolved_in_release: None::<String>,
        muted_until: None::<laravel::time::Timestamp>,
        assigned_user_id: None::<app::models::UserId>,
        first_seen: now,
        last_seen: now,
        times_seen: 3,
        first_release: None::<String>,
        last_release: None::<String>,
    })
    .await
}

pub async fn event(issue: &Issue, environment: Option<&str>, release: Option<&str>) -> laravel::Result<Event> {
    create!(Event {
        project_id: issue.project_id,
        issue_id: issue.id,
        event_id: laravel::str::uuid(),
        received_at: laravel::now().timestamp(),
        occurred_at: None::<laravel::time::Timestamp>,
        environment: environment.map(str::to_owned),
        release: release.map(str::to_owned),
        level: issue.level,
        platform: None::<String>,
        user_id: None::<String>,
        payload: b"x".to_vec(),
        payload_size: 1,
    })
    .await
}

pub async fn signal(
    issue: &Issue,
    kind: SignalKind,
    event_id: Option<Uuid>,
    rule_id: Option<i64>,
    data: Option<Value>,
) -> laravel::Result<IssueSignal> {
    create!(IssueSignal {
        project_id: issue.project_id,
        issue_id: issue.id,
        kind,
        event_id,
        alert_rule_id: rule_id,
        data,
        created_at: laravel::now().timestamp(),
        processed_at: None::<laravel::time::Timestamp>,
        attempts: 0,
    })
    .await
}

/// A rule of the project, sending to the channels.
pub async fn rule(
    project: &Project,
    name: &str,
    trigger: SignalKind,
    channels: &[&NotificationChannel],
) -> laravel::Result<AlertRule> {
    let rule = create!(AlertRule {
        project_id: project.id,
        name,
        trigger,
        cooldown_minutes: 60,
        is_active: true,
    })
    .await?;

    for channel in channels {
        create!(AlertRuleChannel {
            alert_rule_id: rule.id,
            notification_channel_id: channel.id,
        })
        .await?;
    }

    Ok(rule)
}

/// The fake webhook client, with the DNS answers of the PHP tests.
pub fn fake_http(app: &Application) -> std::sync::Arc<WebhookHttp> {
    let http = app.swap(WebhookHttp::fake());
    http.dns("hooks.example.com", &["93.184.215.14"])
        .dns("hooks.slack.com", &["54.230.1.1"])
        .dns("default0a1b.c2.environment.api.powerplatform.com", &["20.42.0.1"])
        .dns("chat.googleapis.com", &["142.250.72.10"])
        .dns("discord.com", &["162.159.128.233"])
        .dns("api.telegram.org", &["149.154.167.220"])
        .dns("events.pagerduty.com", &["44.237.196.34"])
        .dns("events.eu.pagerduty.com", &["52.59.64.112"]);

    http
}

/// The Inertia flash of a redirect.
pub fn flash(response: &laravel::testing::TestResponse) -> Value {
    response.session("inertia.flash_data").cloned().unwrap_or(Value::Null)
}

/// Asserts that an invalid form flashed its old input without the secret field and without its
/// value. Use it after a form request with `from(..)`, so the error redirects back.
#[track_caller]
pub fn assert_secret_not_flashed(response: &laravel::testing::TestResponse, field: &str, secret: &str) {
    response.assert_session_missing_input(field);

    let old_input = response
        .session("_old_input")
        .expect("the invalid form flashes its old input");
    assert!(
        !old_input.to_string().contains(secret),
        "The old input holds the value of `{field}`: {old_input}"
    );
}
