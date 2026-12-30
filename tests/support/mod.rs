//! Shared setup of the integration tests: an organization with a project and a user of a role,
//! and issue, event, tag and count rows in the shape that the ingest writes. Each `workspace`
//! function returns (User, Organization, Project).

#![allow(dead_code, reason = "each test binary uses only a part of these helpers")]

use app::actions::create_project::create_project;
use app::models::{
    Event, Issue, IssueId, KeyKind, KeyScope, KeyValue, Level, Organization, OrganizationUser, Project, ProjectId,
    ProjectKey, Role, User, UserId,
};
use app::services::random;
use app::support::{event_payload, utc as app_utc};
use laravel::db::{self, col, values};
use laravel::model::create;
use laravel::str::Uuid;
use laravel::time::civil;
use serde_json::Value;

/// The password of `taylor()`.
pub const TAYLOR_PASSWORD: &str = "secret-password";

/// The user taylor@example.com with the password `TAYLOR_PASSWORD`. The login and password tests
/// use it.
pub async fn taylor() -> laravel::Result<User> {
    create!(User::factory() {
        email: "taylor@example.com",
        password: TAYLOR_PASSWORD,
    })
    .await
}

/// A user with the role in a new organization, and a project of that organization.
pub async fn workspace(role: Role) -> laravel::Result<(User, Organization, Project)> {
    let organization = create!(Organization {
        name: "Acme",
        slug: format!("acme-{}", random_suffix()),
    })
    .await?;
    let user = member_of(&organization, role).await?;
    let project = create_project(&organization, "Backend", Some("laravel")).await?;

    Ok((user, organization, project))
}

pub async fn member_of(organization: &Organization, role: Role) -> laravel::Result<User> {
    let user = User::factory().create().await?;

    create!(OrganizationUser {
        organization_id: organization.id,
        user_id: user.id,
        role,
    })
    .await?;

    Ok(user)
}

/// A wall-clock UTC time from `YYYY-MM-DD HH:MM:SS`.
pub fn at(text: &str) -> civil::DateTime {
    civil::DateTime::strptime("%Y-%m-%d %H:%M:%S", text).expect("a test time")
}

/// The fields of a new issue. `Default` is an unresolved error seen now.
#[derive(Clone)]
pub struct NewIssue {
    pub title: String,
    pub culprit: Option<String>,
    pub level: &'static str,
    pub status: &'static str,
    pub first_seen: Option<civil::DateTime>,
    pub last_seen: Option<civil::DateTime>,
    pub times_seen: i64,
    pub users_seen: i32,
    pub last_release: Option<String>,
    pub resolved_in_release: Option<String>,
    pub muted_until: Option<civil::DateTime>,
    pub assigned_user_id: Option<UserId>,
}

impl Default for NewIssue {
    fn default() -> Self {
        Self {
            title: "RuntimeException: Invoice 1042 has no customer email.".to_owned(),
            culprit: Some("App\\Services\\InvoiceMailer::send".to_owned()),
            level: "error",
            status: "unresolved",
            first_seen: None,
            last_seen: None,
            times_seen: 1,
            users_seen: 0,
            last_release: Some("2026.12.1".to_owned()),
            resolved_in_release: None,
            muted_until: None,
            assigned_user_id: None,
        }
    }
}

impl NewIssue {
    pub fn titled(title: &str) -> Self {
        Self {
            title: title.to_owned(),
            ..Self::default()
        }
    }
}

pub async fn create_discarded_group(project_id: ProjectId, title: &str) -> laravel::Result<i64> {
    db::table("discarded_groups")
        .insert_get_id(
            values! {
                project_id: project_id,
                fingerprint: format!("{:x}", random_suffix()),
                title: title,
                level: "error",
                created_at: app_utc::now(),
            },
            "id",
        )
        .await
}

pub async fn create_issue(project_id: ProjectId, issue: NewIssue) -> laravel::Result<IssueId> {
    let now = app_utc::now();
    let last_seen = issue.last_seen.unwrap_or(now);
    let first_seen = issue.first_seen.unwrap_or(last_seen);
    let resolved_at = (issue.status == "resolved").then_some(now);

    db::table("issues")
        .insert_get_id(
            values! {
                project_id: project_id,
                fingerprint: format!("{:x}", random_suffix()),
                grouping_version: 1,
                title: issue.title,
                culprit: issue.culprit,
                level: issue.level,
                platform: "php",
                status: issue.status,
                is_regression: false,
                resolved_at: resolved_at,
                resolved_in_release: issue.resolved_in_release,
                muted_until: issue.muted_until,
                assigned_user_id: issue.assigned_user_id,
                first_seen: first_seen,
                last_seen: last_seen,
                times_seen: issue.times_seen,
                users_seen: issue.users_seen,
                first_release: "2026.12.1",
                last_release: issue.last_release,
                created_at: now,
                updated_at: now,
            },
            "id",
        )
        .await
        .map(IssueId::new)
}

pub fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/events/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).expect("the fixture exists");

    serde_json::from_str(&text).expect("the fixture is JSON")
}

/// An event of the issue with the payload, and its pair rows, as the ingest writes them. It
/// returns the row id and the event id.
pub async fn create_event(issue_id: IssueId, payload: Value) -> laravel::Result<(i64, String)> {
    create_event_in(issue_id, payload, Some("production"), Some("2026.12.1")).await
}

pub async fn create_event_in(
    issue_id: IssueId,
    mut payload: Value,
    environment: Option<&str>,
    release: Option<&str>,
) -> laravel::Result<(i64, String)> {
    let project_id: ProjectId = db::table("issues")
        .filter(col("id").eq(issue_id))
        .value("project_id")
        .await?
        .expect("the issue exists");
    let event_id: Uuid = laravel::str::uuid();
    payload["event_id"] = Value::String(event_id.to_string());
    let now = app_utc::now();

    let id = db::table("events")
        .insert_get_id(
            values! {
                project_id: project_id,
                issue_id: issue_id,
                event_id: event_id,
                received_at: now,
                occurred_at: now,
                environment: environment,
                release: release,
                level: "error",
                platform: "php",
                user_id: None::<String>,
                payload: event_payload::encode(&payload),
                payload_size: event_payload::json(&payload).len() as i64,
            },
            "id",
        )
        .await?;

    if let Some(environment) = environment {
        db::table("issue_environments")
            .insert_or_ignore(values! { project_id: project_id, issue_id: issue_id, environment: environment })
            .await?;
    }

    if let Some(release) = release {
        db::table("issue_releases")
            .insert_or_ignore(values! { project_id: project_id, issue_id: issue_id, release: release })
            .await?;
    }

    Ok((id, event_id.to_string()))
}

pub async fn add_tag(event_id: i64, key: &str, value: &str) -> laravel::Result<()> {
    let (project_id, issue_id): (ProjectId, IssueId) = db::table("events")
        .select(["project_id", "issue_id"])
        .filter(col("id").eq(event_id))
        .first()
        .await?
        .expect("the event exists");

    db::table("event_tags")
        .insert(values! { event_id: event_id, project_id: project_id, issue_id: issue_id, key: key, value: value })
        .await?;
    db::table("issue_terms")
        .insert_or_ignore(values! {
            project_id: project_id,
            issue_id: issue_id,
            kind: format!("t:{key}"),
            value: value,
            last_seen_day: app_utc::now(),
        })
        .await?;

    Ok(())
}

/// The browser, the system or the device of an event, as the ingest writes it: the column of the
/// event and the pair of the issue. `key` is the name of the column.
pub async fn add_client(event_id: i64, key: &str, value: &str) -> laravel::Result<()> {
    let (project_id, issue_id): (ProjectId, IssueId) = db::table("events")
        .select(["project_id", "issue_id"])
        .filter(col("id").eq(event_id))
        .first()
        .await?
        .expect("the event exists");

    db::table("events")
        .filter(col("id").eq(event_id))
        .update(db::Values::new().set(key, value))
        .await?;
    db::query!(
        "INSERT INTO issue_clients (project_id, issue_id, key, value, last_seen_day) \
         VALUES ({project_id}, {issue_id}, {key}, {value}, '2026-12-11 00:00:00') \
         ON CONFLICT (issue_id, key, value) DO NOTHING"
    )
    .insert()
    .await?;

    Ok(())
}

pub async fn add_environment(project_id: ProjectId, name: &str, hidden: bool) -> laravel::Result<()> {
    let now = app_utc::now();

    db::table("environments")
        .insert(values! { project_id: project_id, name: name, is_hidden: hidden, created_at: now, updated_at: now })
        .await?;

    Ok(())
}

pub async fn add_release(project_id: ProjectId, version: &str) -> laravel::Result<()> {
    let now = app_utc::now();

    db::table("releases")
        .insert(values! { project_id: project_id, version: version, created_at: now, updated_at: now })
        .await?;

    Ok(())
}

/// A group that a user discarded, with the number of the events that the ingest did not store.
pub async fn discarded_group(project_id: ProjectId, fingerprint: &str, events: i64) -> laravel::Result<()> {
    db::table("discarded_groups")
        .insert(values! {
            project_id: project_id,
            fingerprint: fingerprint,
            title: "Discarded title",
            level: "error",
            events: events,
            created_at: app_utc::now(),
        })
        .await?;

    Ok(())
}

pub async fn add_hourly_count(issue_id: IssueId, hour: civil::DateTime, count: i32) -> laravel::Result<()> {
    let project_id: ProjectId = db::table("issues")
        .filter(col("id").eq(issue_id))
        .value("project_id")
        .await?
        .expect("the issue exists");

    db::table("issue_hourly_counts")
        .insert(values! { issue_id: issue_id, project_id: project_id, hour: hour, count: count })
        .await?;

    Ok(())
}

/// The activity types of the issue, oldest first.
pub async fn activity_types(issue_id: IssueId) -> laravel::Result<Vec<String>> {
    db::table("issue_activity")
        .filter(col("issue_id").eq(issue_id))
        .order_by("id")
        .pluck("type")
        .await
}

pub async fn status_of(issue_id: IssueId) -> laravel::Result<String> {
    Ok(db::table("issues")
        .filter(col("id").eq(issue_id))
        .value("status")
        .await?
        .expect("the issue exists"))
}

fn random_suffix() -> u64 {
    let mut bytes = [0_u8; 8];
    getrandom::fill(&mut bytes).expect("random bytes");

    u64::from_le_bytes(bytes)
}

/// An organization "Acme" with the project "Checkout" and a user of the role. The project tests use
/// it.
pub async fn project_workspace(role: Role) -> laravel::Result<(User, Organization, Project)> {
    let organization = create!(Organization {
        name: "Acme",
        slug: "acme"
    })
    .await?;
    let user = member_of(&organization, role).await?;
    let project = create!(Project::factory() {
        organization_id: organization.id,
        name: "Checkout",
        slug: "checkout",
    })
    .await?;

    Ok((user, organization, project))
}

/// A project of a new organization that the user is not a member of.
pub async fn other_project() -> laravel::Result<Project> {
    let organization = create!(Organization {
        name: "Other",
        slug: "other"
    })
    .await?;

    create!(Project::factory() {
        organization_id: organization.id,
        name: "Elsewhere",
        slug: "elsewhere",
    })
    .await
}

pub async fn key(project: &Project, name: &str, kind: KeyKind, scope: Option<KeyScope>) -> laravel::Result<ProjectKey> {
    create!(ProjectKey {
        project_id: project.id,
        name,
        kind,
        public_key: KeyValue::from(random::hex(16)?),
        scope,
    })
    .await
}

/// A UTC time in the `YYYY-MM-DD HH:MM:SS` form that the ingest writes.
pub fn utc(year: i16, month: i8, day: i8, hour: i8) -> civil::DateTime {
    civil::date(year, month, day).at(hour, 0, 0, 0)
}

/// An issue of the project. Returns the id.
pub async fn issue(project: &Project, title: &str, first_release: Option<&str>) -> laravel::Result<IssueId> {
    let issue = create!(Issue {
        project_id: project.id,
        fingerprint: laravel::str::uuid().simple().to_string().repeat(2),
        title,
        level: Level::Error,
        first_seen: laravel::now(),
        last_seen: laravel::now(),
        first_release: first_release.map(str::to_owned),
    })
    .await?;

    Ok(issue.id)
}

/// An event with one tag. `received_at` gets the text form of the ingest. Returns the id.
pub async fn event(
    project: &Project,
    issue_id: IssueId,
    release: Option<&str>,
    received_at: civil::DateTime,
) -> laravel::Result<i64> {
    let project_id = project.id;
    let event = create!(Event {
        project_id,
        issue_id,
        event_id: laravel::str::uuid(),
        received_at: laravel::now(),
        release: release.map(str::to_owned),
        level: Level::Error,
        payload: b"x".to_vec(),
        payload_size: 1,
    })
    .await?;
    let id = event.id;

    db::query!("UPDATE events SET received_at = {received_at} WHERE id = {id}")
        .update()
        .await?;
    db::query!(
        "INSERT INTO event_tags (event_id, project_id, issue_id, key, value) \
         VALUES ({id}, {project_id}, {issue_id}, 'browser', 'Firefox')"
    )
    .insert()
    .await?;

    Ok(id)
}

pub async fn count(table: &str) -> laravel::Result<u64> {
    db::table(table).count().await
}

/// A Mothtrap key: the prefix (`mts_` or `mtp_`) and 32 lowercase hex characters.
pub fn is_mothtrap_key(key: &str, prefix: &str) -> bool {
    key.strip_prefix(prefix)
        .is_some_and(|rest| rest.len() == 32 && rest.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
}

/// The hint of a server key: `mts_`, 28 dots and the last 4 hex characters of the key.
pub fn is_server_key_hint(hint: &Value) -> bool {
    hint.as_str()
        .and_then(|hint| hint.strip_prefix(&format!("mts_{}", "•".repeat(28))))
        .is_some_and(|last| last.len() == 4 && last.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
}

/// Opens an incident of the issue in a new PagerDuty channel. The answer is the `dedup_key`.
pub async fn open_incident(organization: &Organization, issue: IssueId) -> laravel::Result<String> {
    let channel = create!(app::models::NotificationChannel {
        organization_id: organization.id,
        channel_type: "pagerduty",
        name: "On call",
        config: serde_json::json!({ "routing_key": "e93facc04764012d7bfb002500d5d1a6", "region": "us" }),
        is_active: true,
    })
    .await?;

    Ok(app::actions::alert_incidents::open(channel.id, issue)
        .await?
        .expect("the issue is unresolved"))
}

/// The keys of the PagerDuty closes that wait, the oldest first.
pub async fn waiting_closes() -> laravel::Result<Vec<String>> {
    laravel::db::query!("SELECT dedup_key FROM alert_incident_closes ORDER BY id")
        .select_as::<String>()
        .await
}
