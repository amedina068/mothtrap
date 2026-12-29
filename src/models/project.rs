use laravel::db;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{Organization, OrganizationId, ProjectId};

#[model]
pub struct Project {
    pub id: ProjectId,
    pub organization_id: OrganizationId,
    /// Not used. `project_team` has the teams of the project.
    pub team_id: Option<i64>,
    pub name: String,
    pub slug: String,
    pub platform: Option<String>,
    #[default]
    pub scrub_defaults: bool,
    pub scrub_rules: Option<serde_json::Value>,
    /// The key names that the default PII rules do not filter.
    pub scrub_allow: Option<serde_json::Value>,
    /// The default PII rules also filter each email address.
    #[default]
    pub hide_emails: bool,
    /// Only the teams of `project_team`, the admins and the owners can open the project
    /// (`project_access::visible_to`).
    #[default]
    pub is_restricted: bool,
    pub rate_limit_per_minute: Option<i32>,
    /// The events of one issue each minute that keep their details. The other events of the issue
    /// only count. `None` means no limit.
    pub issue_limit_per_minute: Option<i32>,
    #[default]
    pub event_retention_days: i16,
    /// Set by a delete. The dashboard hides the project, and the `PurgeProject` job removes it.
    pub deleted_at: Option<Timestamp>,
    /// The first delete of an issue. A project with no issue left is then not a new project.
    pub issues_deleted_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
}

impl Project {
    /// The projects that no delete has started on. Each dashboard list of projects uses it.
    pub fn is_live() -> db::Condition {
        Project::deleted_at.is_null()
    }
}

#[factory(Project)]
pub struct ProjectFactory;

impl ProjectFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Project> {
        let name = fake.unique().word();

        create!(Project {
            organization_id: OrganizationId::new(0),
            team_id: None::<i64>,
            slug: name.clone(),
            name,
            platform: None::<String>,
            scrub_rules: None::<serde_json::Value>,
            scrub_allow: None::<serde_json::Value>,
            rate_limit_per_minute: 1000,
            issue_limit_per_minute: 100,
        })
    }
}
