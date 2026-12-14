//! Rows for the issue tests. The rows go in as the Rust ingest writes them: times as
//! `YYYY-MM-DD HH:MM:SS` in UTC, and the payload as gzip JSON.

#![allow(dead_code)]

use app::actions::create_project::create_project;
use app::models::{Organization, OrganizationUser, Project, Role, User};
use app::support::{event_payload, utc};
use laravel::db::{self, col, values};
use laravel::model::create;
use laravel::str::Uuid;
use laravel::time::civil;
use serde_json::Value;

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
    pub assigned_user_id: Option<i64>,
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

pub async fn create_issue(project_id: i64, issue: NewIssue) -> laravel::Result<i64> {
    let now = utc::now();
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
}

pub fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/events/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).expect("the fixture exists");

    serde_json::from_str(&text).expect("the fixture is JSON")
}

/// An event of the issue with the payload, and its pair rows, as the ingest writes them. It
/// returns the row id and the event id.
pub async fn create_event(issue_id: i64, payload: Value) -> laravel::Result<(i64, String)> {
    create_event_in(issue_id, payload, Some("production"), Some("2026.12.1")).await
}

pub async fn create_event_in(
    issue_id: i64,
    mut payload: Value,
    environment: Option<&str>,
    release: Option<&str>,
) -> laravel::Result<(i64, String)> {
    let project_id: i64 = db::table("issues")
        .filter(col("id").eq(issue_id))
        .value("project_id")
        .await?
        .expect("the issue exists");
    let event_id: Uuid = laravel::str::uuid();
    payload["event_id"] = Value::String(event_id.to_string());
    let now = utc::now();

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
    let (project_id, issue_id): (i64, i64) = db::table("events")
        .select(["project_id", "issue_id"])
        .filter(col("id").eq(event_id))
        .first()
        .await?
        .expect("the event exists");

    db::table("event_tags")
        .insert(values! { event_id: event_id, project_id: project_id, issue_id: issue_id, key: key, value: value })
        .await?;

    Ok(())
}

pub async fn add_environment(project_id: i64, name: &str, hidden: bool) -> laravel::Result<()> {
    let now = utc::now();

    db::table("environments")
        .insert(values! { project_id: project_id, name: name, is_hidden: hidden, created_at: now, updated_at: now })
        .await?;

    Ok(())
}

pub async fn add_release(project_id: i64, version: &str) -> laravel::Result<()> {
    let now = utc::now();

    db::table("releases")
        .insert(values! { project_id: project_id, version: version, created_at: now, updated_at: now })
        .await?;

    Ok(())
}

pub async fn add_hourly_count(issue_id: i64, hour: civil::DateTime, count: i32) -> laravel::Result<()> {
    let project_id: i64 = db::table("issues")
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
pub async fn activity_types(issue_id: i64) -> laravel::Result<Vec<String>> {
    db::table("issue_activity")
        .filter(col("issue_id").eq(issue_id))
        .order_by("id")
        .pluck("type")
        .await
}

pub async fn status_of(issue_id: i64) -> laravel::Result<String> {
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
