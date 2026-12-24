//! Creates a project with a Mothtrap server key (`rbs_`) and a Mothtrap browser key (`rbp_`), so a
//! Mothtrap SDK can send events at once.
//!
//! A new project also gets a "New issues" alert rule with no channel. The project, the keys and
//! the rule are one transaction, so a failed insert leaves no project.
//!
//! A browser key is public by design, so a new project accepts at most 1,000 events each minute.
//! The keys get no own limit, so a higher project limit applies to every key.

use ingest_core::grouping::Version;
use laravel::model::create;
use laravel::prelude::*;

use crate::actions::project_keys::CreatedKey;
use crate::actions::{last_owner, project_keys};
use crate::models::{AlertRule, Organization, OrganizationId, Project, SignalKind};
use crate::support::transaction;

pub const DEFAULT_RATE_LIMIT_PER_MINUTE: i32 = 1000;

/// The events of one issue each minute that keep their details. 100 examples of one error are more
/// than a person reads, and ten loops at the same time still fit in the project limit. The
/// migration gives the same value to the older projects.
pub const DEFAULT_ISSUE_LIMIT_PER_MINUTE: i32 = 100;

/// The rules that put the events of a new project into issues. The column default is 1, so the
/// projects from before version 2 keep their rules and their issues.
pub const GROUPING_VERSION: i16 = Version::LATEST.number() as i16;

pub const DEFAULT_ALERT_RULE: &str = "New issues";

/// A new project and its server key. The database holds only the digest of the server key, so
/// `server_key` is the only copy of the full key. Show it one time.
#[derive(Debug, Clone)]
pub struct NewProject {
    pub project: Project,
    pub server_key: CreatedKey,
}

/// Creates the project. Use `create_project_with_keys` when the caller shows the server key.
pub async fn create_project(
    organization: &Organization,
    name: &str,
    platform: Option<&str>,
) -> laravel::Result<Project> {
    Ok(create_project_with_keys(organization, name, platform).await?.project)
}

/// Creates the project and returns its server key one time.
pub async fn create_project_with_keys(
    organization: &Organization,
    name: &str,
    platform: Option<&str>,
) -> laravel::Result<NewProject> {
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
            issue_limit_per_minute: DEFAULT_ISSUE_LIMIT_PER_MINUTE,
            grouping_version: GROUPING_VERSION,
        })
        .await?;

        let server_key = project_keys::create_mothtrap_keys(project.id).await?;

        create!(AlertRule {
            project_id: project.id,
            name: DEFAULT_ALERT_RULE,
            trigger: SignalKind::NewIssue,
        })
        .await?;

        Ok(NewProject { project, server_key })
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
