//! The tools of the product MCP server at `/mcp`.
//!
//! - Each tool needs one token ability. A token without it does not see the tool in
//!   `tools/list`, and a call gets `missing_ability`. The call changes nothing.
//! - A user sees only the projects of the organizations where the user is a member. An issue of
//!   another organization gets the same `issue_not_found` error as an id that does not exist.
//! - A success is structured content. An error is `{"error": {code, message, fix}}` as text.
//! - An answer with text from the monitored app has a `notice` as its first key.

use serde_json::{Map, Value, json};

use super::{Caller, ToolOutput, protocol};
use crate::models::IssueId;
use crate::services::api_tokens::{
    ApiToken, ISSUES_READ, ISSUES_WRITE, PRODUCT, PROJECTS_READ, PROJECTS_WRITE, RELEASES_READ,
};
use crate::services::project_access;

mod compact;
mod locations;
pub mod notice;
mod project;
mod safe_path;
mod tools;

/// The ability of each tool.
pub fn ability(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "list-projects" | "get-project" => PROJECTS_READ,
        "create-alert-rule" => PROJECTS_WRITE,
        "list-issues" | "get-issue" | "list-events" | "get-event" => ISSUES_READ,
        "resolve-issue" | "unresolve-issue" | "mute-issue" | "assign-issue" | "comment-issue" => ISSUES_WRITE,
        "list-releases" | "list-deploys" => RELEASES_READ,
        _ => return None,
    })
}

/// A caller with no token (a test or stdio) sees each tool. A token sees the tools of its
/// abilities.
pub fn is_visible(caller: &Caller, tool: &str) -> bool {
    match (&caller.token, ability(tool)) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(token), Some(ability)) => token.allows(ability),
    }
}

/// Runs one tool. A failure of the code is an internal error, as `laravel/mcp` answers it.
pub async fn call(caller: &Caller, name: &str, arguments: &Map<String, Value>) -> ToolOutput {
    let Some(token) = &caller.token else {
        return error(
            "unauthenticated",
            "This tool needs a user.",
            "Send a Mothtrap API token in the Authorization: Bearer header.",
        );
    };

    if let Some(ability) = ability(name).filter(|ability| !token.allows(ability)) {
        return missing_ability(token, ability);
    }

    match tools::run(token, name, arguments).await {
        Ok(ToolOutput::Structured(answer)) => ToolOutput::Structured(notice::add(name, answer)),
        Ok(output) => output,
        Err(error) => {
            tracing::error!(tool = name, error = %format_args!("{error:#}"), "A product MCP tool failed.");
            internal_error()
        }
    }
}

/// The success result.
pub fn ok(data: Value) -> ToolOutput {
    ToolOutput::Structured(data)
}

/// The error result: pretty JSON text.
pub fn error(code: &str, message: &str, fix: &str) -> ToolOutput {
    ToolOutput::Error(protocol::pretty(&json!({
        "error": { "code": code, "message": message, "fix": fix },
    })))
}

/// The fix keeps the abilities that the token has, so the new token does not lose the other tools.
fn missing_ability(token: &ApiToken, ability: &str) -> ToolOutput {
    let abilities: Vec<&str> = PRODUCT
        .into_iter()
        .filter(|item| *item == ability || token.allows(item))
        .collect();

    error(
        "missing_ability",
        &format!("The token does not have the {ability} ability."),
        &format!(
            "Ask the user for a token with these abilities: {0}. The user creates it on the API tokens page, or on the server with mothtrap token:create --abilities={0}.",
            abilities.join(",")
        ),
    )
}

/// The error when the code of a tool fails. The log of the server has the cause.
fn internal_error() -> ToolOutput {
    error(
        "internal_error",
        "An internal server error occurred.",
        "Call the tool again. If the tool changes data, read the issue first, because the change can be complete. If the error stays, tell the user to read the log of the server.",
    )
}

pub fn forbidden() -> ToolOutput {
    error(
        "forbidden",
        "Your role in the organization is too low for this change.",
        "Ask an owner or an admin of the organization to change your role.",
    )
}

pub fn project_not_found(reference: &str) -> ToolOutput {
    error(
        "project_not_found",
        &format!("No project of your organizations has the id or slug `{reference}`."),
        "Call `list-projects` to read the projects. Then call this tool again.",
    )
}

/// The project slug is in more than one organization of the user. Each choice is an
/// `organization-slug/project-slug`.
pub fn ambiguous_project(reference: &str, choices: &[String]) -> ToolOutput {
    error(
        "ambiguous_project",
        &project_access::ambiguous_message(reference, choices),
        "Call the tool again with one of these values as `project`.",
    )
}

pub fn issue_not_found(id: IssueId) -> ToolOutput {
    error(
        "issue_not_found",
        &format!("No issue of your projects has the id {id}."),
        "Call `list-issues` to read the issue ids. Then call this tool again.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_internal_error_has_a_code_and_a_fix() {
        let ToolOutput::Error(text) = internal_error() else {
            panic!("an error");
        };
        let error: Value = serde_json::from_str(&text).expect("JSON");

        assert_eq!(error["error"]["code"], "internal_error");
        assert!(error["error"]["fix"].as_str().is_some_and(|fix| !fix.is_empty()));
    }
}
