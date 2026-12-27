//! `demo`: seeds a demo organization with 2 projects, about 30 issues and their events,
//! so a new instance has data to look at. Each name and address uses example.com.

use laravel::console::{Console, command};
use laravel::db::{self, col};
use serde_json::json;

use crate::console::demo_data::{self, ORGANIZATION_SLUG};
use crate::console::envelope::{EXIT_CONFLICT, Output};
use crate::models::{Organization, Project, ProjectId};
use crate::services::login_link;
use crate::services::two_factor::random_alphanumeric;
use crate::support::transaction;

/// Seed a demo organization with 2 projects, about 30 issues and their events.
#[command("demo")]
pub async fn demo(
    /// The email of the demo owner. An existing user is reused.
    #[arg(long, default_value = "ana@example.com")]
    email: String,
    /// The password of a new demo owner. Default: a random password.
    #[arg(long)]
    password: Option<String>,
    /// Delete the demo organization first, then seed it again.
    #[arg(long)]
    fresh: bool,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "demo", json);
    let existing = Organization::query()
        .filter(Organization::slug.eq(ORGANIZATION_SLUG))
        .first()
        .await?;

    if let Some(existing) = &existing {
        if !fresh {
            return output.fail_with(
                EXIT_CONFLICT,
                "demo_exists",
                "The demo organization exists.",
                "Run the command again with --fresh to seed it again.",
                &json!({ "status": "exists", "organization_id": existing.id }),
            );
        }

        delete_organization(existing).await?;
    }

    let password = match password.filter(|password| !password.is_empty()) {
        Some(password) => password,
        None => random_alphanumeric(20)?,
    };
    let seeded = demo_data::seed(&email, &password).await?;
    let data = json!({
        "status": "created",
        "organization_id": seeded.organization_id,
        "email": seeded.owner.email,
        "password": seeded.owner_created.then_some(password),
        "login_url": login_link::create(&seeded.owner).await?,
        "projects": seeded.projects,
        "issues": seeded.issues,
        "events": seeded.events,
    });

    if !output.wants_json() {
        output.note(format!(
            "Seeded {} projects, {} issues and {} events.",
            seeded.projects, seeded.issues, seeded.events
        ));
        output.line(format!("  {:<24} {}", "Email", seeded.owner.email));

        if let Some(password) = data["password"].as_str() {
            output.line(format!("  {:<24} {password}", "Password"));
        }

        output.line(format!(
            "  {:<24} {}",
            "Login URL (one time)",
            data["login_url"].as_str().unwrap_or_default()
        ));
    }

    output.ok(&data)
}

/// Deletes the demo organization with the rows of its projects that have no cascade.
async fn delete_organization(organization: &Organization) -> laravel::Result<()> {
    let organization_id = organization.id;

    transaction::write(async move |_| {
        let projects: Vec<ProjectId> = Project::query()
            .filter(Project::organization_id.eq(organization_id))
            .pluck(Project::id)
            .await?;

        for table in [
            "event_tags",
            "events",
            "issue_hourly_counts",
            "issue_environments",
            "issue_releases",
            "issue_clients",
            "issue_terms",
            "issue_signals",
        ] {
            db::table(table)
                .filter(col("project_id").is_in(projects.clone()))
                .delete()
                .await?;
        }

        db::table("organizations")
            .filter(col("id").eq(organization_id))
            .delete()
            .await?;

        Ok(())
    })
    .await
}
