//! Creates a project with a Sentry key, a Rollbar server token and a Rollbar browser token, so an
//! SDK can send events at once. The browser snippet uses the browser token, so the server token
//! never goes to a browser.
//!
//! A new project also gets a "New issues" alert rule with no channel. The project, the keys and
//! the rule are one transaction, so a failed insert leaves no project.
//!
//! A DSN is public by design, so a new project accepts at most 1,000 events each minute. The keys
//! get no own limit, so a higher project limit applies to every key.

use laravel::model::create;
use laravel::prelude::*;

use crate::actions::last_owner;
use crate::models::{
    AlertRule, KeyKind, KeyScope, KeyValue, Organization, OrganizationId, Project, ProjectKey, SignalKind,
};
use crate::services::random;
use crate::support::transaction;

pub const DEFAULT_RATE_LIMIT_PER_MINUTE: i32 = 1000;

pub const DEFAULT_ALERT_RULE: &str = "New issues";

pub async fn create_project(
    organization: &Organization,
    name: &str,
    platform: Option<&str>,
) -> laravel::Result<Project> {
    let organization_id = organization.id;
    let name = name.to_owned();
    let platform = platform.map(str::to_owned);

    // On SQLite, another process can write after this transaction read. Then the transaction runs
    // again. Inside the transaction of a caller, it runs one time. On Postgres, the organization
    // lock makes two creates of one organization run one after the other, so the second create
    // sees the slug of the first.
    transaction::write(async move |_| {
        last_owner::lock_organizations(&[organization_id]).await?;
        let slug = unique_slug(organization_id, &name).await?;

        let project = create!(Project {
            organization_id,
            name: &name,
            slug,
            platform: platform.clone(),
            rate_limit_per_minute: DEFAULT_RATE_LIMIT_PER_MINUTE,
        })
        .await?;

        create!(ProjectKey {
            project_id: project.id,
            name: "Default",
            kind: KeyKind::Sentry,
            public_key: KeyValue::from(random::hex(16)?),
        })
        .await?;

        create!(ProjectKey {
            project_id: project.id,
            name: "Default server token",
            kind: KeyKind::Rollbar,
            public_key: KeyValue::from(random::hex(16)?),
            scope: KeyScope::PostServerItem,
        })
        .await?;

        create!(ProjectKey {
            project_id: project.id,
            name: "Default browser token",
            kind: KeyKind::Rollbar,
            public_key: KeyValue::from(random::hex(16)?),
            scope: KeyScope::PostClientItem,
        })
        .await?;

        create!(AlertRule {
            project_id: project.id,
            name: DEFAULT_ALERT_RULE,
            trigger: SignalKind::NewIssue,
        })
        .await?;

        Ok(project)
    })
    .await
}

/// A slug from the name that no other project of the organization uses.
async fn unique_slug(organization_id: OrganizationId, name: &str) -> laravel::Result<String> {
    let base = Some(name.ascii().slug())
        .filter(|slug| !slug.is_empty())
        .unwrap_or_else(|| "project".to_owned());
    let mut slug = base.clone();

    for suffix in 2.. {
        let taken = Project::query()
            .filter(Project::organization_id.eq(organization_id) & Project::slug.eq(&slug))
            .exists()
            .await?;

        if !taken {
            break;
        }

        slug = format!("{base}-{suffix}");
    }

    Ok(slug)
}
