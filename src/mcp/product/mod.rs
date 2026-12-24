//! The tools of the product MCP server at `/mcp`.
//!
//! - Each tool needs one token ability. A token without it does not see the tool in
//!   `tools/list`, and a call gets `missing_ability`.
//! - A user sees only the projects of the organizations where the user is a member. An issue of
//!   another organization gets the same `issue_not_found` error as an id that does not exist.
//! - A success is structured content. An error is `{"error": {code, message, fix}}` as text.

use serde_json::{Map, Value, json};

use super::{Caller, ToolOutput, protocol};
use crate::models::IssueId;
use crate::services::api_tokens::{ISSUES_READ, ISSUES_WRITE, PROJECTS_READ, RELEASES_READ};

mod tools;

/// The ability of each tool.
pub fn ability(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "list-projects" => PROJECTS_READ,
        "list-issues" | "get-issue" | "list-events" | "get-event" | "list-discarded-groups" => ISSUES_READ,
        "resolve-issue" | "unresolve-issue" | "mute-issue" | "assign-issue" | "comment-issue" | "delete-issue"
        | "stop-discard" => ISSUES_WRITE,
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
        return error(
            "missing_ability",
            &format!("The token does not have the {ability} ability."),
            &format!("Create a token with this ability: mothtrap token:create --abilities={ability}."),
        );
    }

    match tools::run(token, name, arguments).await {
        Ok(output) => output,
        Err(error) => {
            tracing::error!(tool = name, error = %format_args!("{error:#}"), "A product MCP tool failed.");
            ToolOutput::Error("An internal server error occurred.".to_owned())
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

pub fn forbidden() -> ToolOutput {
    error(
        "forbidden",
        "You cannot change this issue.",
        "Ask an owner of the organization to add you as a member.",
    )
}

/// The refusal of `delete-issue` and `stop-discard` for a role below admin.
pub fn needs_admin() -> ToolOutput {
    error(
        "forbidden",
        "Only an admin or an owner of the organization can delete an issue or stop a discard.",
        "Ask an admin or an owner to do it, or use `mute-issue`.",
    )
}

pub fn project_not_found(reference: &str) -> ToolOutput {
    error(
        "project_not_found",
        &format!("No project of your organizations has the id or slug `{reference}`."),
        "Call `list-projects` to read the projects. Then call this tool again.",
    )
}

pub fn issue_not_found(id: IssueId) -> ToolOutput {
    error(
        "issue_not_found",
        &format!("No issue of your projects has the id {id}."),
        "Call `list-issues` to read the issue ids. Then call this tool again.",
    )
}
