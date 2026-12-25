//! A new project from the CLI or the instance-admin MCP server, with the checks of
//! `Projects::create` in the PHP app. The platform is a free platform name, so it is not one of
//! the platforms of the dashboard form.

use crate::actions::create_project::{NewProject, create_project_with_keys};
use crate::models::Organization;
use crate::services::projects::is_platform_name;
use crate::support::names;

/// A rule of a new project that the input breaks. The text is the message for the caller.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvalidProject {
    #[error("The project name must have 1 to 255 characters.")]
    Name,
    #[error("The platform \"{0}\" is not valid. Use a platform name, for example php, javascript, node or python.")]
    Platform(String),
}

/// Creates the project, or returns the rule that the input breaks. The answer has the server key
/// one time.
pub async fn create(
    organization: &Organization,
    name: &str,
    platform: Option<&str>,
) -> laravel::Result<Result<NewProject, InvalidProject>> {
    let name = names::clean(name);
    let platform = platform
        .map(|platform| platform.trim().to_lowercase())
        .filter(|platform| !platform.is_empty());

    if name.is_empty() || name.chars().count() > 255 {
        return Ok(Err(InvalidProject::Name));
    }

    if let Some(platform) = &platform
        && !is_platform_name(platform)
    {
        return Ok(Err(InvalidProject::Platform(platform.clone())));
    }

    Ok(Ok(
        create_project_with_keys(organization, &name, platform.as_deref()).await?
    ))
}

#[cfg(test)]
mod tests {
    use super::InvalidProject;

    /// The CLI and the MCP tool show these texts, so they stay the same.
    #[test]
    fn the_messages_are_the_messages_of_the_php_app() {
        assert_eq!(
            InvalidProject::Name.to_string(),
            "The project name must have 1 to 255 characters."
        );
        assert_eq!(
            InvalidProject::Platform("Cobol".to_owned()).to_string(),
            "The platform \"Cobol\" is not valid. Use a platform name, for example php, javascript, node or python."
        );
    }
}
