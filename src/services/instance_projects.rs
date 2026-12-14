//! A new project from the CLI or the instance-admin MCP server, with the checks of
//! `Projects::create` in the PHP app. The platform is a Sentry platform name, so it is not one of
//! the platforms of the dashboard form.

use crate::actions::create_project::create_project;
use crate::models::{Organization, Project};
use crate::services::projects::is_platform_name;

/// Creates the project, or returns the message of the rule that the input breaks.
pub async fn create(
    organization: &Organization,
    name: &str,
    platform: Option<&str>,
) -> laravel::Result<Result<Project, String>> {
    let name = name.trim();
    let platform = platform
        .map(|platform| platform.trim().to_lowercase())
        .filter(|platform| !platform.is_empty());

    if name.is_empty() || name.chars().count() > 255 {
        return Ok(Err("The project name must have 1 to 255 characters.".to_owned()));
    }

    if let Some(platform) = &platform
        && !is_platform_name(platform)
    {
        return Ok(Err(format!(
            "The platform \"{platform}\" is not valid. Use a Sentry platform name, for example php, javascript, node or python."
        )));
    }

    Ok(Ok(create_project(organization, name, platform.as_deref()).await?))
}
