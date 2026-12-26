//! The checks of the arguments of a tool call, with the rules and the English messages of the
//! Laravel validator that the PHP tools used. A message names the argument as the caller wrote
//! it, for example `for_hours`, not "for hours".
//!
//! Each argument checks all of its rules and keeps each failed message, in the order of the
//! rules. An argument that is missing or null checks only `Required` and `Prohibited`.

use laravel::time::Timestamp;
use serde_json::{Map, Value, json};

use crate::actions::issues::state_change::parse_time;
use crate::mcp::{ToolOutput, protocol};

const NO_PROJECT: &str = "The project field is required.";

/// The error result of arguments that are not valid, for the product and the admin tools.
pub fn invalid_arguments(message: &str) -> ToolOutput {
    // A person often names no project, for example "show the last releases".
    let fix = if message.contains(NO_PROJECT) {
        "Call `list-projects` to read the projects. Then call this tool again with the project. If the user named no project, call it for each project."
    } else {
        "Correct the arguments and call the tool again."
    };

    ToolOutput::Error(protocol::pretty(&json!({
        "error": {
            "code": "invalid_arguments",
            "message": message,
            "fix": fix,
        },
    })))
}

/// One rule of an argument.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Rule {
    /// Present, not null, not blank text and not an empty list.
    Required,
    /// Fails when the argument is present at all.
    Prohibited,
    /// Text.
    Str,
    /// An integer, or text that is an integer.
    Integer,
    /// `true`, `false`, `0`, `1`, `"0"` or `"1"`.
    Boolean,
    /// A JSON list or object.
    Array,
    /// The size is at most N: characters of text, the value of a number, the items of a list.
    Max(i64),
    /// The size is at least N.
    Min(i64),
    /// One of the values.
    In(&'static [&'static str]),
    Email,
    /// The other argument must be missing or empty when this one is present.
    Prohibits(&'static str),
    /// A time that PHP can read.
    Date,
    /// A time in the future.
    AfterNow,
    /// The rules of each item of a list, as `name.*` in PHP.
    Each(&'static [Rule]),
}

/// The arguments of one call.
pub struct Args<'a> {
    map: &'a Map<String, Value>,
}

impl<'a> Args<'a> {
    pub fn new(map: &'a Map<String, Value>) -> Self {
        Self { map }
    }

    /// Checks each argument against its rules. The error is all failed messages, joined with a
    /// space.
    /// Checks the rules. The error is the `invalid_arguments` result of the tool.
    pub fn check(&self, rules: &[(&str, &[Rule])]) -> Result<(), ToolOutput> {
        self.validate(rules).map_err(|message| invalid_arguments(&message))
    }

    pub fn validate(&self, rules: &[(&str, &[Rule])]) -> Result<(), String> {
        self.validate_with(rules, &[])
    }

    /// Like `validate`, with custom messages by `argument.rule`, for example `until.prohibited`.
    pub fn validate_with(&self, rules: &[(&str, &[Rule])], messages: &[(&str, &str)]) -> Result<(), String> {
        let mut failed = Vec::new();

        for (name, list) in rules {
            let checker = Checker {
                name,
                map: self.map,
                messages,
            };
            checker.check(self.map.get(*name), list, &mut failed);
        }

        if failed.is_empty() {
            Ok(())
        } else {
            Err(failed.join(" "))
        }
    }

    /// The value, when present and not null.
    pub fn get(&self, name: &str) -> Option<&'a Value> {
        self.map.get(name).filter(|value| !value.is_null())
    }

    /// True when the key is in the arguments, even with null.
    pub fn has(&self, name: &str) -> bool {
        self.map.contains_key(name)
    }

    /// Text of an argument that passed `Str`.
    pub fn str(&self, name: &str) -> Option<&'a str> {
        self.get(name).and_then(Value::as_str)
    }

    /// An argument that passed `Integer`.
    pub fn i64(&self, name: &str) -> Option<i64> {
        self.get(name).and_then(integer)
    }

    /// An argument that passed `Boolean`.
    pub fn bool(&self, name: &str) -> Option<bool> {
        self.get(name).and_then(boolean)
    }

    /// The text items of a list argument.
    pub fn strings(&self, name: &str) -> Option<Vec<String>> {
        Some(
            items(self.get(name)?)
                .into_iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect(),
        )
    }
}

struct Checker<'a> {
    name: &'a str,
    map: &'a Map<String, Value>,
    messages: &'a [(&'a str, &'a str)],
}

impl Checker<'_> {
    fn message(&self, rule: &str, default: String) -> String {
        let key = format!("{}.{rule}", self.name);

        self.messages
            .iter()
            .find(|(name, _)| *name == key)
            .map_or(default, |(_, message)| (*message).to_owned())
    }

    fn check(&self, value: Option<&Value>, rules: &[Rule], failed: &mut Vec<String>) {
        let name = self.name;

        if rules.contains(&Rule::Prohibited) && value.is_some() {
            failed.push(self.message("prohibited", format!("The {name} field is prohibited.")));
        }

        let Some(value) = value.filter(|value| !value.is_null()) else {
            if rules.contains(&Rule::Required) {
                failed.push(self.message("required", format!("The {name} field is required.")));
            }
            return;
        };

        if rules.contains(&Rule::Required) && is_empty(value) {
            failed.push(self.message("required", format!("The {name} field is required.")));
            return;
        }

        let numeric = rules.contains(&Rule::Integer);
        let list = rules.contains(&Rule::Array);

        for rule in rules {
            if let Some((key, message)) = self.failure(rule, value, numeric, list) {
                failed.push(self.message(key, message));
            }
        }

        for rule in rules {
            if let Rule::Each(item_rules) = rule {
                for item in items(value) {
                    self.check(Some(item), item_rules, failed);
                }
            }
        }
    }

    /// The rule name and the message when the value fails the rule.
    fn failure(&self, rule: &Rule, value: &Value, numeric: bool, list: bool) -> Option<(&'static str, String)> {
        let name = self.name;

        match *rule {
            Rule::Required | Rule::Prohibited | Rule::Each(_) => None,
            Rule::Str => (!value.is_string()).then(|| ("string", format!("The {name} field must be a string."))),
            Rule::Integer => integer(value)
                .is_none()
                .then(|| ("integer", format!("The {name} field must be an integer."))),
            Rule::Boolean => boolean(value)
                .is_none()
                .then(|| ("boolean", format!("The {name} field must be true or false."))),
            Rule::Array => (!value.is_array() && !value.is_object())
                .then(|| ("array", format!("The {name} field must be an array."))),
            Rule::Max(limit) => match size(value, numeric, list)? {
                Size::Number(number) if number > limit as f64 => {
                    Some(("max", format!("The {name} field must not be greater than {limit}.")))
                }
                Size::Characters(count) if count > limit => Some((
                    "max",
                    format!("The {name} field must not be greater than {limit} characters."),
                )),
                Size::Items(count) if count > limit => Some((
                    "max",
                    format!("The {name} field must not have more than {limit} items."),
                )),
                _ => None,
            },
            Rule::Min(limit) => match size(value, numeric, list)? {
                Size::Number(number) if number < limit as f64 => {
                    Some(("min", format!("The {name} field must be at least {limit}.")))
                }
                Size::Characters(count) if count < limit => {
                    Some(("min", format!("The {name} field must be at least {limit} characters.")))
                }
                Size::Items(count) if count < limit => {
                    Some(("min", format!("The {name} field must have at least {limit} items.")))
                }
                _ => None,
            },
            Rule::In(values) => (!value.as_str().is_some_and(|text| values.contains(&text))).then(|| {
                (
                    "in",
                    format!("The selected {name} is invalid. Use one of: {}.", values.join(", ")),
                )
            }),
            Rule::Email => (!value.as_str().is_some_and(is_email))
                .then(|| ("email", format!("The {name} field must be a valid email address."))),
            Rule::Prohibits(other) => self.map.get(other).is_some_and(|other| !is_empty(other)).then(|| {
                (
                    "prohibits",
                    format!("The {name} field prohibits {other} from being present."),
                )
            }),
            Rule::Date => value
                .as_str()
                .is_none_or(|text| time(text).is_none())
                .then(|| ("date", format!("The {name} field must be a valid date."))),
            Rule::AfterNow => {
                let after = value
                    .as_str()
                    .and_then(time)
                    .is_some_and(|time| time > laravel::now().timestamp());

                (!after).then(|| ("after", format!("The {name} field must be a date after now.")))
            }
        }
    }
}

/// A time as the `date` rule of PHP reads it.
pub fn time(text: &str) -> Option<Timestamp> {
    parse_time(text.trim())
}

enum Size {
    Number(f64),
    Characters(i64),
    Items(i64),
}

/// The size of the `max` and `min` rules: a number with a numeric rule, the items of a list, else
/// the characters of the text.
fn size(value: &Value, numeric: bool, list: bool) -> Option<Size> {
    match value {
        Value::Array(items) => Some(Size::Items(items.len() as i64)),
        Value::Object(map) if list => Some(Size::Items(map.len() as i64)),
        Value::Number(number) => number.as_f64().map(Size::Number),
        Value::String(text) if numeric => Some(
            text.trim()
                .parse::<f64>()
                .map_or_else(|_| Size::Characters(text.chars().count() as i64), Size::Number),
        ),
        Value::String(text) => Some(Size::Characters(text.chars().count() as i64)),
        _ => None,
    }
}

fn items(value: &Value) -> Vec<&Value> {
    match value {
        Value::Array(items) => items.iter().collect(),
        Value::Object(map) => map.values().collect(),
        _ => Vec::new(),
    }
}

/// Null, blank text and an empty list are empty, as `required` in Laravel reads them.
fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

/// An integer as `FILTER_VALIDATE_INT` reads it: a JSON integer, a float with no fraction, or
/// text of an integer with an optional sign and no leading zero.
pub fn integer(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64().or_else(|| {
            number
                .as_f64()
                .filter(|float| float.fract() == 0.0 && float.abs() < 9.0e15)
                .map(|float| float as i64)
        }),
        Value::String(text) => {
            let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
            let plain = !digits.is_empty()
                && digits.bytes().all(|byte| byte.is_ascii_digit())
                && (digits.len() == 1 || !digits.starts_with('0'));

            if plain { text.parse().ok() } else { None }
        }
        _ => None,
    }
}

/// A boolean as the Laravel `boolean` rule reads it.
pub fn boolean(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(flag) => Some(*flag),
        Value::Number(number) => match number.as_i64() {
            Some(0) => Some(false),
            Some(1) => Some(true),
            _ => None,
        },
        Value::String(text) => match text.as_str() {
            "0" => Some(false),
            "1" => Some(true),
            _ => None,
        },
        _ => None,
    }
}

/// A plain check of an email address: one `@`, a local part, a domain, and no space.
pub fn is_email(text: &str) -> bool {
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };

    !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !text.chars().any(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn run(arguments: Value, rules: &[(&str, &[Rule])]) -> Result<(), String> {
        let map = match arguments {
            Value::Object(map) => map,
            _ => Map::new(),
        };

        Args::new(&map).validate(rules)
    }

    #[test]
    fn the_messages_name_the_argument_as_written() {
        assert_eq!(
            run(json!({}), &[("project", &[Rule::Required, Rule::Str])]),
            Err("The project field is required.".into())
        );
        assert_eq!(
            run(
                json!({ "for_hours": 0 }),
                &[("for_hours", &[Rule::Integer, Rule::Min(1)])]
            ),
            Err("The for_hours field must be at least 1.".into())
        );
        assert_eq!(
            run(
                json!({ "body": "x".repeat(11) }),
                &[("body", &[Rule::Str, Rule::Max(10)])]
            ),
            Err("The body field must not be greater than 10 characters.".into())
        );
        assert_eq!(
            run(
                json!({ "tag": ["a", 1] }),
                &[("tag", &[Rule::Array, Rule::Each(&[Rule::Str])])]
            ),
            Err("The tag field must be a string.".into())
        );
        assert_eq!(
            run(
                json!({ "role": "boss" }),
                &[("role", &[Rule::In(&["member", "admin"])])]
            ),
            Err("The selected role is invalid. Use one of: member, admin.".into())
        );
        assert_eq!(
            run(
                json!({ "limit": 0 }),
                &[("limit", &[Rule::Integer, Rule::Min(1), Rule::Max(500)])]
            ),
            Err("The limit field must be at least 1.".into())
        );
    }

    #[test]
    fn an_integer_and_a_boolean_read_like_php() {
        assert_eq!(integer(&json!("12")), Some(12));
        assert_eq!(integer(&json!(3.0)), Some(3));
        assert_eq!(integer(&json!("1.5")), None);
        assert_eq!(integer(&json!("01")), None);
        assert_eq!(boolean(&json!("1")), Some(true));
        assert_eq!(boolean(&json!("true")), None);
    }

    #[test]
    fn prohibits_needs_both_arguments() {
        let rules: &[(&str, &[Rule])] = &[
            ("in_release", &[Rule::Str, Rule::Prohibits("in_next_release")]),
            ("in_next_release", &[Rule::Boolean, Rule::Prohibits("in_release")]),
        ];

        assert_eq!(
            run(json!({ "in_release": "1.0", "in_next_release": true }), rules),
            Err("The in_release field prohibits in_next_release from being present. The in_next_release field prohibits in_release from being present.".into())
        );
        assert_eq!(run(json!({ "in_release": "1.0" }), rules), Ok(()));
    }
}
