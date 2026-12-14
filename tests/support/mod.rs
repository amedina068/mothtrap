//! Shared setup of the project tests: an organization with one project and a user of a role, and
//! rows in the shape that the ingest writes.

#![allow(dead_code)]

use app::actions::project_keys::new_public_key;
use app::models::{
    Event, Issue, KeyKind, KeyScope, Level, Organization, OrganizationUser, Project, ProjectKey, Role, User,
};
use laravel::db;
use laravel::model::create;
use laravel::time::civil;

/// An organization "Acme" with the project "Checkout" and a user of the role.
pub async fn workspace(role: Role) -> laravel::Result<(User, Project, Organization)> {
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

    Ok((user, project, organization))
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
        public_key: new_public_key()?,
        scope,
    })
    .await
}

/// A UTC time in the `YYYY-MM-DD HH:MM:SS` form that the ingest writes.
pub fn utc(year: i16, month: i8, day: i8, hour: i8) -> civil::DateTime {
    civil::date(year, month, day).at(hour, 0, 0, 0)
}

/// An issue of the project. Returns the id.
pub async fn issue(project: &Project, title: &str, first_release: Option<&str>) -> laravel::Result<i64> {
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
    issue_id: i64,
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
