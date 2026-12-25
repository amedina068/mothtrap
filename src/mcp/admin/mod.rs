//! The tools of the instance-admin MCP server.
//!
//! - Each tool acts on the whole instance. Over stdio, the caller is anyone with shell access.
//!   Over HTTP, the caller is an owner with an `instance_admin` token.
//! - A success is pretty JSON text. An error is `{"error": {code, message, fix, details?}}`.
//! - A tool that changes data or makes a secret returns a preview and changes nothing until the
//!   call has `confirm: true`.
//! - Each call writes one JSON line to `storage/logs/mcp-admin.log`: the time, the tool, the
//!   arguments with the secret values removed, the transport, the user and the result.

use std::io::Write as _;

use serde_json::{Map, Value, json};

use super::{Caller, ToolOutput, protocol};
use crate::models::User;

pub mod redact;
pub mod tools;

/// The audit file, under `storage/logs`.
pub const AUDIT_LOG: &str = "mcp-admin.log";

/// The deepest level of the arguments that the audit line keeps. A deeper value is redacted.
const MAX_REDACT_DEPTH: usize = 64;

/// Argument names whose values the audit line never stores.
const SECRET_KEYS: [&str; 8] = [
    "password",
    "secret",
    "token",
    "value_secret",
    "plain_text",
    "api_key",
    "access_key",
    "secret_key",
];

/// Runs one tool and writes its audit line.
pub async fn call(caller: &Caller, name: &str, arguments: &Map<String, Value>) -> ToolOutput {
    let output = match tools::run(caller, name, arguments).await {
        Ok(output) => output,
        Err(failure) => {
            tracing::error!(tool = name, error = %format_args!("{failure:#}"), "An instance-admin MCP tool failed.");
            error(
                "internal_error",
                "An internal server error occurred.",
                "Read the state before you call a tool that changes data again. If the error stays, read the log of the server.",
            )
        }
    };

    audit(caller, name, arguments, !output.is_error()).await;

    output
}

/// The success result: pretty JSON text.
pub fn ok(data: &Value) -> ToolOutput {
    ToolOutput::Text(protocol::pretty(data))
}

/// The error result.
pub fn error(code: &str, message: &str, fix: &str) -> ToolOutput {
    error_with(code, message, fix, None)
}

/// The error result with a `details` object.
pub fn error_with(code: &str, message: &str, fix: &str, details: Option<Value>) -> ToolOutput {
    let mut error = json!({ "code": code, "message": message, "fix": fix });

    if let Some(details) = details.filter(|details| details.as_object().is_some_and(|map| !map.is_empty())) {
        error["details"] = details;
    }

    ToolOutput::Error(protocol::pretty(&json!({ "error": error })))
}

/// The preview of a tool that needs `confirm: true`, or `None` when the call confirms.
pub fn preview(tool: &str, arguments: &Map<String, Value>, preview: &Value) -> Option<ToolOutput> {
    if arguments.get("confirm") == Some(&Value::Bool(true)) {
        return None;
    }

    Some(ok(&json!({
        "preview": preview,
        "confirm_required": true,
        "next": format!(
            "Nothing changed. Show this preview to the human. If the human agrees, call `{tool}` again with the same arguments and `confirm: true`."
        ),
    })))
}

/// The user with this email, or the first owner when the email is empty.
pub async fn user_or_owner(email: Option<&str>) -> laravel::Result<Option<User>> {
    match email.filter(|email| !email.is_empty()) {
        Some(email) => User::query().filter(User::email.eq(email)).first().await,
        None => {
            User::query()
                .filter(User::is_owner.eq(true))
                .order_by(User::id.asc())
                .first()
                .await
        }
    }
}

/// The error of `user_or_owner` when it finds nobody.
pub fn user_not_found(email: Option<&str>) -> ToolOutput {
    match email.filter(|email| !email.is_empty()) {
        Some(email) => error(
            "user_not_found",
            &format!("No user has the email `{email}`."),
            "Call `list-users` to read the emails. Then call this tool again.",
        ),
        None => error(
            "no_owner",
            "This instance has no owner.",
            "Run `mothtrap install` on the server. An MCP tool cannot create the owner.",
        ),
    }
}

/// Writes the audit line. A write that fails is logged, and the result still reaches the caller.
async fn audit(caller: &Caller, tool: &str, arguments: &Map<String, Value>, ok: bool) {
    let user = caller
        .token
        .as_ref()
        .map(|token| json!({ "id": token.user.id, "email": token.user.email }));
    let line = json!({
        "time": crate::support::utc::iso(laravel::now().timestamp()),
        "message": "mcp-admin call",
        "tool": tool,
        "arguments": redact(&Value::Object(arguments.clone())),
        "transport": caller.transport.as_str(),
        "user": user,
        "ok": ok,
    });

    let folder = laravel::config().app.base_path.join("storage/logs");
    let line = line.to_string();
    // The file calls block, so they run on the blocking pool.
    let written = laravel::task::spawn_blocking(move || append(&folder, &line)).await;

    match written {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::error!(%error, "The instance-admin audit line could not be written."),
        Err(error) => tracing::error!(
            error = %format_args!("{error:#}"),
            "The instance-admin audit line could not be written."
        ),
    }
}

fn append(folder: &std::path::Path, line: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;

    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(folder.join(AUDIT_LOG))?;

    // One write call for the whole line, so the lines of two calls at the same time never mix.
    file.write_all(format!("{line}\n").as_bytes())
}

/// The arguments with the value of each secret key replaced, at each level. A value deeper than 64
/// levels is replaced too, so the recursion has a limit of its own.
pub fn redact(value: &Value) -> Value {
    redact_at(value, 0)
}

fn redact_at(value: &Value, depth: usize) -> Value {
    if depth >= MAX_REDACT_DEPTH {
        return json!("[redacted]");
    }

    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| {
                    let secret = SECRET_KEYS.iter().any(|name| name.eq_ignore_ascii_case(key));

                    (
                        key.clone(),
                        if secret {
                            json!("[redacted]")
                        } else {
                            redact_at(value, depth + 1)
                        },
                    )
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(|item| redact_at(item, depth + 1)).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use serde_json::Value;

    use super::{MAX_REDACT_DEPTH, redact};

    #[test]
    fn the_audit_line_has_no_secret_value() {
        assert_eq!(
            redact(
                &json!({ "name": "ci", "Token": "1|abc", "nested": { "password": "x" }, "list": [{ "secret": 1 }] })
            ),
            json!({ "name": "ci", "Token": "[redacted]", "nested": { "password": "[redacted]" }, "list": [{ "secret": "[redacted]" }] })
        );
    }

    #[test]
    fn a_value_deeper_than_the_limit_is_redacted() {
        let mut deep = json!({ "note": "the deepest value" });

        for _ in 0..(MAX_REDACT_DEPTH * 2) {
            deep = json!({ "next": [deep] });
        }

        let redacted = redact(&deep);
        let mut value = &redacted;
        let mut depth = 0;

        while let Some(next) = value.get("next").or_else(|| value.get(0)) {
            value = next;
            depth += 1;
        }

        assert_eq!(depth, MAX_REDACT_DEPTH);
        assert_eq!(value, &Value::String("[redacted]".to_owned()));
        assert!(!redacted.to_string().contains("the deepest value"));
    }

    #[test]
    fn a_shallow_value_keeps_its_shape() {
        let shallow = json!({ "a": { "b": [1, { "c": "d" }] } });

        assert_eq!(redact(&shallow), shallow);
    }
}
