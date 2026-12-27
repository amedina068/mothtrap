//! The project settings that the MCP `set-setting` tool can change, and the check of each value.

use serde_json::{Value, json};

use crate::models::Project;

/// The settings that `set-setting` can change, with their allowed values.
pub const ALLOWED: [(&str, &str); 5] = [
    ("event_retention_days", "An integer from 1 to 3650."),
    (
        "rate_limit_per_minute",
        "An integer from 1 to 1000000, or none for the default limit of the server.",
    ),
    (
        "issue_limit_per_minute",
        "An integer from 1 to 1000000, or none for no limit for each issue.",
    ),
    ("scrub_defaults", "true or false."),
    ("hide_emails", "true or false."),
];

/// The current values of the settings of `ALLOWED`.
pub fn setting_values(project: &Project) -> Value {
    json!({
        "event_retention_days": project.event_retention_days,
        "rate_limit_per_minute": project.rate_limit_per_minute,
        "issue_limit_per_minute": project.issue_limit_per_minute,
        "scrub_defaults": project.scrub_defaults,
        "hide_emails": project.hide_emails,
    })
}

/// The words of `scrub_rules` or `scrub_allow`. A project with no list has an empty list.
pub fn words(stored: Option<&Value>) -> Value {
    stored.cloned().filter(Value::is_array).unwrap_or_else(|| json!([]))
}

/// A setting value from the text of the argument: `Some(value)` when it is allowed for the key.
pub fn parse_setting(key: &str, raw: &Value) -> Option<Value> {
    let text = match raw {
        Value::Bool(flag) => flag.to_string(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
    .trim()
    .to_lowercase();
    let integer = |low: i64, high: i64| {
        text.bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| text.parse::<i64>().ok())
            .flatten()
            .filter(|number| (low..=high).contains(number))
    };

    match key {
        "event_retention_days" => integer(1, 3650).map(Value::from),
        "rate_limit_per_minute" | "issue_limit_per_minute" => match text.as_str() {
            "none" | "null" | "" => Some(Value::Null),
            _ => integer(1, 1_000_000).map(Value::from),
        },
        "scrub_defaults" | "hide_emails" => match text.as_str() {
            "true" | "1" => Some(Value::Bool(true)),
            "false" | "0" => Some(Value::Bool(false)),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::parse_setting;

    #[test]
    fn a_setting_value_is_checked() {
        assert_eq!(parse_setting("event_retention_days", &json!("30")), Some(json!(30)));
        assert_eq!(parse_setting("event_retention_days", &json!("0")), None);
        assert_eq!(
            parse_setting("rate_limit_per_minute", &json!("none")),
            Some(json!(null))
        );
        assert_eq!(
            parse_setting("issue_limit_per_minute", &json!("none")),
            Some(json!(null))
        );
        assert_eq!(parse_setting("issue_limit_per_minute", &json!(25)), Some(json!(25)));
        assert_eq!(parse_setting("issue_limit_per_minute", &json!(1_000_001)), None);
        assert_eq!(parse_setting("scrub_defaults", &json!(false)), Some(json!(false)));
        assert_eq!(parse_setting("scrub_defaults", &json!("maybe")), None);
    }
}
