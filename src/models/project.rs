use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::Organization;

/// The id of a project is the project id in the Sentry DSN.
#[model]
pub struct Project {
    pub id: i64,
    pub organization_id: i64,
    pub team_id: Option<i64>,
    pub name: String,
    pub slug: String,
    pub platform: Option<String>,
    #[default]
    pub grouping_version: i16,
    #[default]
    pub scrub_defaults: bool,
    pub scrub_rules: Option<serde_json::Value>,
    pub rate_limit_per_minute: Option<i32>,
    #[default]
    pub event_retention_days: i16,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
}

#[factory(Project)]
pub struct ProjectFactory;

impl ProjectFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Project> {
        let name = fake.unique().word();

        create!(Project {
            organization_id: 0,
            team_id: None::<i64>,
            slug: name.clone(),
            name,
            platform: None::<String>,
            scrub_rules: None::<serde_json::Value>,
            rate_limit_per_minute: 1000,
        })
    }
}
