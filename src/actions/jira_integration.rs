//! The writes of the Jira connection of an organization. An owner or an admin of the organization
//! calls them. Each save checks the token with Jira first, so a token that Jira refuses is never
//! saved.

use laravel::validation::invalid;

use crate::actions::tracker_connection::{self, Connection, last4};
use crate::integrations::jira::client::{self, JiraError, Site};
use crate::integrations::jira::tickets::token_error_text;
use crate::models::{
    JiraConfig, JiraIssueType, JiraSettings, OrganizationId, OrganizationIntegration, TicketProvider, UserId,
};

/// The text when the project is not in the projects of the account.
pub const UNKNOWN_PROJECT: &str =
    "This Jira account cannot create issues in this project. Pick a project from the list.";

/// The text when the account can create no issue in any project.
pub const NO_PROJECT: &str = "This Jira account cannot create issues in any project. Give it the permission to create issues, or use \
     another account.";

/// The names of a bug in Jira. Jira gives the names in the language of the account.
const BUG_NAMES: [&str; 2] = ["bug", "error"];

/// Connects a Jira site, or replaces the connection. The project is the project that the connection
/// had on the same site, or the only project of the account. With more projects, an admin must pick
/// one before the first ticket.
pub async fn connect(
    organization_id: OrganizationId,
    user_id: UserId,
    config: JiraConfig,
) -> laravel::Result<OrganizationIntegration> {
    let site = match client::site(&config).await {
        Ok(site) => site,
        Err(JiraError::Status(404)) => {
            invalid!(site => format!("Atlassian has no Jira site at {}.", config.site));
        }
        Err(error) => invalid!(api_token => token_error_text(&error)),
    };

    if site.projects.is_empty() {
        invalid!(api_token => NO_PROJECT);
    }

    let existing = OrganizationIntegration::for_provider(organization_id, TicketProvider::Jira).await?;
    let old: Option<JiraSettings> = existing.as_ref().map(OrganizationIntegration::read_settings);
    let old = old.filter(|old| old.site == config.site);
    let kept = old
        .as_ref()
        .and_then(|old| old.project_id.clone())
        .filter(|id| has_project(&site, id));
    let project_id = kept.or_else(|| match site.projects.as_slice() {
        [project] => Some(project.id.clone()),
        _ => None,
    });
    let types = match &project_id {
        Some(id) => read_issue_types(&config, id).await?,
        None => Vec::new(),
    };
    let issue_type_id = pick_issue_type(&types, old.and_then(|old| old.issue_type_id).as_deref());
    let connection = connection(site, &config, project_id, types, issue_type_id)?;

    tracker_connection::save(existing, organization_id, user_id, TicketProvider::Jira, connection).await
}

/// Saves the project and the issue type of new issues. An empty token keeps the stored token. A type
/// that the project does not have gives the default type, because each project has its own types.
pub async fn update(
    mut row: OrganizationIntegration,
    new_token: Option<String>,
    project_id: &str,
    issue_type_id: Option<&str>,
) -> laravel::Result<OrganizationIntegration> {
    let Ok(stored) = row.read_config::<JiraConfig>() else {
        invalid!(api_token => "Mothtrap cannot read the stored token. Remove Jira, then connect it again.");
    };
    let keeps_token = new_token.is_none();
    let config = JiraConfig {
        api_token: new_token.unwrap_or_else(|| stored.api_token.clone()),
        ..stored
    };
    let site = match client::site(&config).await {
        Ok(site) => site,
        Err(error) => {
            if keeps_token && error == JiraError::Unauthorized {
                tracker_connection::mark_refused(&mut row, TicketProvider::Jira).await?;
            }

            invalid!(api_token => token_error_text(&error));
        }
    };

    if !has_project(&site, project_id) {
        invalid!(project_id => UNKNOWN_PROJECT);
    }

    let types = read_issue_types(&config, project_id).await?;
    let issue_type_id = pick_issue_type(&types, issue_type_id);
    let connection = connection(site, &config, Some(project_id.to_owned()), types, issue_type_id)?;

    tracker_connection::replace(row, connection).await
}

async fn read_issue_types(config: &JiraConfig, project_id: &str) -> laravel::Result<Vec<JiraIssueType>> {
    let types = match client::issue_types(config, project_id).await {
        Ok(types) => types,
        Err(error) => invalid!(project_id => token_error_text(&error)),
    };

    if types.is_empty() {
        invalid!(project_id => "This Jira project has no issue type for a new issue. Pick another project.");
    }

    Ok(types)
}

/// The wanted type when the project has it, else the bug type, else the first type.
fn pick_issue_type(types: &[JiraIssueType], wanted: Option<&str>) -> Option<String> {
    types
        .iter()
        .find(|kind| Some(kind.id.as_str()) == wanted)
        .or_else(|| {
            types
                .iter()
                .find(|kind| BUG_NAMES.contains(&kind.name.to_lowercase().as_str()))
        })
        .or_else(|| types.first())
        .map(|kind| kind.id.clone())
}

fn has_project(site: &Site, id: &str) -> bool {
    site.projects.iter().any(|project| project.id == id)
}

fn connection(
    site: Site,
    config: &JiraConfig,
    project_id: Option<String>,
    issue_types: Vec<JiraIssueType>,
    issue_type_id: Option<String>,
) -> laravel::Result<Connection> {
    let settings = JiraSettings {
        site: config.site.clone(),
        member_name: site.member_name,
        token_last4: last4(&config.api_token),
        project_id,
        projects: site.projects,
        issue_type_id,
        issue_types,
    };

    Ok(Connection {
        config: OrganizationIntegration::encrypt_config(config)?,
        display_name: config.site.clone(),
        settings: serde_json::to_value(settings).unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_issue_is_a_bug_when_the_project_has_bugs() {
        let kind = |id: &str, name: &str| JiraIssueType {
            id: id.to_owned(),
            name: name.to_owned(),
        };
        let types = [kind("1", "Task"), kind("2", "Bug")];

        assert_eq!(pick_issue_type(&types, None).as_deref(), Some("2"));
        assert_eq!(pick_issue_type(&types, Some("1")).as_deref(), Some("1"));
        assert_eq!(pick_issue_type(&types, Some("9")).as_deref(), Some("2"));
        assert_eq!(
            pick_issue_type(&[kind("3", "Tarea"), kind("4", "Error")], None).as_deref(),
            Some("4")
        );
        assert_eq!(pick_issue_type(&[kind("5", "Task")], None).as_deref(), Some("5"));
        assert_eq!(pick_issue_type(&[], None), None);
    }
}
