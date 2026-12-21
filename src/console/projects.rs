//! `project:create`, `project:list` and `project:keys`: the projects and
//! the values that an SDK needs. The CLI sees the hint of the Mothtrap server
//! key, and the full key only in the answer of `project:create`.

use laravel::console::{Console, command};
use serde_json::{Value, json};

use crate::console::envelope::{EXIT_BAD_INPUT, EXIT_OK, Output};
use crate::models::Project;
use crate::services::{instance_projects, projects};

/// Create a project and print its Mothtrap URL and keys.
#[command("project:create")]
pub async fn project_create(
    /// The name of the project.
    #[arg(long)]
    name: Option<String>,
    /// The platform, for example php, javascript, node or python.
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
    let mut output = Output::new(console, "project:create", json);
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
                "Run mothtrap project:list to see the organizations.",
            ),
            None => output.fail(
                EXIT_BAD_INPUT,
                "no_organization",
                "This instance has no organization.",
                "Run mothtrap install first.",
            ),
        };
    };

    let created = match instance_projects::create(&found, &name, platform.as_deref()).await? {
        Ok(created) => created,
        Err(invalid) => {
            return output.fail(
                EXIT_BAD_INPUT,
                "invalid_project",
                &invalid.to_string(),
                "Correct the option and run the command again.",
            );
        }
    };
    let project = created.project;

    // The full server key shows only here, one time.
    let mut described = projects::describe(&project).await?;
    projects::with_server_key(&mut described, &created.server_key.value);

    if !output.wants_json() {
        output.note(format!("Created the project \"{}\" in {}.", project.name, found.name));
        output.line(format!("  Mothtrap URL: {}", text(&described["mothtrap"]["url"])));
        output.line(format!(
            "  Mothtrap server key (keep it secret, it shows only now): {}",
            text(&described["mothtrap"]["server_key"])
        ));
        output.line(format!(
            "  Mothtrap browser key: {}",
            text(&described["mothtrap"]["browser_key"])
        ));
    }

    output.ok(&json!({ "project": described }))
}

/// List the projects with their Mothtrap keys.
#[command("project:list")]
pub async fn project_list(
    /// Show only the projects of the organization with this id or slug.
    #[arg(long)]
    organization: Option<String>,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "project:list", json);
    let mut query = Project::query().filter(Project::is_live());

    if let Some(reference) = &organization {
        let Some(found) = projects::organization(Some(reference)).await? else {
            return output.fail(
                EXIT_BAD_INPUT,
                "organization_not_found",
                &format!("No organization has the id or slug {reference}."),
                "Run mothtrap project:list without --organization to see the organizations.",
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
                text(&project["mothtrap"]["browser_key"]),
            ]
        })
        .collect();

    output.console.table(
        ["ID", "Project", "Organization", "Platform", "Unresolved", "Browser key"],
        rows,
    );

    Ok(EXIT_OK)
}

/// The description of each project, unmasked.
pub async fn describe_all(list: Vec<Project>) -> laravel::Result<Vec<Value>> {
    projects::describe_many(&list).await
}

/// List the Mothtrap keys of a project.
#[command("project:keys")]
pub async fn project_keys(
    /// The id or slug of the project, or organization-slug/project-slug.
    project: String,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "project:keys", json);
    let Some(found) = projects::find(&project).await? else {
        return output.fail(
            EXIT_BAD_INPUT,
            "project_not_found",
            &format!("No project has the id or slug {project}."),
            "Run mothtrap project:list to find the project.",
        );
    };
    let keys = projects::keys(&found).await?;
    let connection = projects::connection(&found).await?;
    let mothtrap = &connection["mothtrap"];

    if output.wants_json() {
        return output.ok(&json!({
            "project": { "id": found.id, "name": found.name, "slug": found.slug },
            "rustybar": mothtrap,
            "mothtrap": mothtrap,
            "keys": keys,
        }));
    }

    let rows: Vec<[String; 5]> = keys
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
            ]
        })
        .collect();

    output.console.table(["ID", "Name", "Kind", "Active", "Key"], rows);
    output.line(format!("  Mothtrap URL (MOTHTRAP_URL): {}", text(&mothtrap["url"])));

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
