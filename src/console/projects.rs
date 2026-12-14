//! `rustybar:project:create`, `rustybar:project:list` and `rustybar:project:keys`: the projects and
//! the values that an SDK needs. The CLI sees the Rollbar server token in full.

use laravel::console::{Console, command};
use serde_json::{Value, json};

use crate::console::envelope::{EXIT_BAD_INPUT, EXIT_OK, Output};
use crate::models::Project;
use crate::services::{instance_projects, project_urls, projects};

/// Create a project and print its DSN and Rollbar token.
#[command("rustybar:project:create")]
pub async fn project_create(
    /// The name of the project.
    #[arg(long)]
    name: Option<String>,
    /// The Sentry platform, for example php, javascript, node or python.
    #[arg(long)]
    platform: Option<String>,
    /// The id or slug of the organization. The default is the organization of the first owner.
    #[arg(long)]
    organization: Option<String>,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "rustybar:project:create", json);
    let name = name.unwrap_or_default().trim().to_owned();

    if name.is_empty() {
        return output.fail(
            EXIT_BAD_INPUT,
            "missing_option",
            "Give the project a name with --name.",
            "Run the command again with --name=\"My app\".",
        );
    }

    let Some(found) = projects::organization(organization.as_deref()).await? else {
        return match organization {
            Some(reference) => output.fail(
                EXIT_BAD_INPUT,
                "organization_not_found",
                &format!("No organization has the id or slug {reference}."),
                "Run php artisan rustybar:project:list to see the organizations.",
            ),
            None => output.fail(
                EXIT_BAD_INPUT,
                "no_organization",
                "This instance has no organization.",
                "Run php artisan rustybar:install first.",
            ),
        };
    };

    let project = match instance_projects::create(&found, &name, platform.as_deref()).await? {
        Ok(project) => project,
        Err(message) => {
            return output.fail(
                EXIT_BAD_INPUT,
                "invalid_project",
                &message,
                "Correct the option and run the command again.",
            );
        }
    };
    let described = projects::describe(&project, None).await?;

    if !output.wants_json() {
        output.note(format!("Created the project \"{}\" in {}.", project.name, found.name));
        output.line(format!("  Sentry DSN: {}", text(&described["dsn"])));
        output.line(format!(
            "  Rollbar access token: {}",
            text(&described["rollbar"]["access_token"])
        ));
        output.line(format!(
            "  Rollbar endpoint (rollbar-php, rollbar-laravel, pyrollbar): {}",
            text(&described["rollbar"]["endpoint"])
        ));
        output.line(format!(
            "  Rollbar endpoint (rollbar.js): {}",
            text(&described["rollbar"]["item_url"])
        ));
    }

    output.ok(&json!({ "project": described }))
}

/// List the projects with their DSN and Rollbar token.
#[command("rustybar:project:list")]
pub async fn project_list(
    /// Show only the projects of the organization with this id or slug.
    #[arg(long)]
    organization: Option<String>,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "rustybar:project:list", json);
    let mut query = Project::query().filter(Project::is_live());

    if let Some(reference) = &organization {
        let Some(found) = projects::organization(Some(reference)).await? else {
            return output.fail(
                EXIT_BAD_INPUT,
                "organization_not_found",
                &format!("No organization has the id or slug {reference}."),
                "Run php artisan rustybar:project:list without --organization to see the organizations.",
            );
        };

        query = query.filter(Project::organization_id.eq(found.id));
    }

    let list = describe_all(query.order_by(Project::id.asc()).get().await?).await?;

    if output.wants_json() {
        return output.ok(&json!({ "projects": list }));
    }

    if list.is_empty() {
        output.note("No project matches.");

        return Ok(EXIT_OK);
    }

    let rows: Vec<[String; 6]> = list
        .iter()
        .map(|project| {
            [
                project["id"].to_string(),
                text(&project["slug"]),
                text(&project["organization"]["slug"]),
                text(&project["platform"]),
                project["unresolved_issues"].to_string(),
                text(&project["dsn"]),
            ]
        })
        .collect();

    output
        .console
        .table(["ID", "Project", "Organization", "Platform", "Unresolved", "DSN"], rows);

    Ok(EXIT_OK)
}

/// The description of each project, unmasked.
pub async fn describe_all(list: Vec<Project>) -> laravel::Result<Vec<Value>> {
    let mut described = Vec::with_capacity(list.len());

    for project in &list {
        described.push(projects::describe(project, None).await?);
    }

    Ok(described)
}

/// List the Sentry keys and Rollbar tokens of a project.
#[command("rustybar:project:keys")]
pub async fn project_keys(
    /// The id or slug of the project, or organization-slug/project-slug.
    project: String,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "rustybar:project:keys", json);
    let Some(found) = projects::find(&project).await? else {
        return output.fail(
            EXIT_BAD_INPUT,
            "project_not_found",
            &format!("No project has the id or slug {project}."),
            "Run php artisan rustybar:project:list to find the project.",
        );
    };
    let keys = projects::keys(&found).await?;
    let rollbar = project_urls::rollbar();

    if output.wants_json() {
        return output.ok(&json!({
            "project": { "id": found.id, "name": found.name, "slug": found.slug },
            "rollbar": rollbar,
            "keys": keys,
        }));
    }

    let rows: Vec<[String; 6]> = keys
        .iter()
        .map(|key| {
            let kind = match key["scope"].as_str() {
                Some(scope) => format!("{} ({scope})", text(&key["kind"])),
                None => text(&key["kind"]),
            };

            [
                key["id"].to_string(),
                text(&key["name"]),
                kind,
                if key["is_active"] == Value::Bool(true) {
                    "yes"
                } else {
                    "no"
                }
                .to_owned(),
                text(&key["public_key"]),
                text(&key["dsn"]),
            ]
        })
        .collect();

    output
        .console
        .table(["ID", "Name", "Kind", "Active", "Key", "DSN"], rows);
    output.line(format!(
        "  Rollbar endpoint (rollbar-php, rollbar-laravel, pyrollbar): {}",
        rollbar.endpoint
    ));
    output.line(format!("  Rollbar endpoint (rollbar.js): {}", rollbar.item_url));

    Ok(EXIT_OK)
}

/// The text of a JSON value. Null is empty.
pub fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}
